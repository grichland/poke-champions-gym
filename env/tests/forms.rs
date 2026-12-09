//! The Battle's form of every Pokémon equals the State's at every request, for both seats (the opposing
//! side's revealed Pokémon; not under Illusion or Transform): forms that end on leaving the field (Stance
//! Change, Forecast, Hunger Switch) end in the Battle too, and permanent ones (Mega, Disguise, Zero to Hero)
//! stay.

mod common;

use battle::Side;
use cg_engine::sim::data::*;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::SINGLES_TEAM as TEAM;
use emit::check::Tally;
use env::teams::{mix, TeamPool};
use env::{BatchEnv, EnvConfig, RequestKind, TeamMode};
use std::sync::Arc;

fn set(species: &str, ability: &str, item: &str, moves: [&str; 4]) -> String {
    format!(
        r#"{{"species":"{}","ability":"{}","item":"{}","moves":["{}","{}","{}","{}"],"nature":"Serious","evs":{{"hp":20,"atk":10,"def":12,"spa":10,"spd":12,"spe":2}},"gender":"M"}}"#,
        species, ability, item, moves[0], moves[1], moves[2], moves[3]
    )
}

/// Teams built around the species whose form changes: Aegislash, Castform with weather setters, Morpeko,
/// and the permanent changes of Mimikyu, Palafin and Megas.
fn form_pool() -> TeamPool {
    let aegislash = set("Aegislash", "Stance Change", "Leftovers", ["Shadow Ball", "King's Shield", "Sacred Sword", "Shadow Sneak"]);
    let castform = set("Castform", "Forecast", "Heat Rock", ["Weather Ball", "Sunny Day", "Rain Dance", "Snowscape"]);
    let morpeko = set("Morpeko", "Hunger Switch", "Sitrus Berry", ["Aura Wheel", "Protect", "Parting Shot", "U-turn"]);
    let teams = [
        [
            aegislash.clone(),
            castform.clone(),
            morpeko.clone(),
            set("Torkoal", "Drought", "Charcoal", ["Eruption", "Rapid Spin", "Yawn", "Stealth Rock"]),
            set("Pelipper", "Drizzle", "Damp Rock", ["Hurricane", "U-turn", "Roar", "Surf"]),
            set("Abomasnow", "Snow Warning", "Abomasite", ["Blizzard", "Wood Hammer", "Ice Shard", "Protect"]),
        ],
        [
            aegislash.clone(),
            castform.clone(),
            morpeko.clone(),
            set("Mimikyu", "Disguise", "Life Orb", ["Play Rough", "Shadow Claw", "Swords Dance", "Baton Pass"]),
            set("Palafin", "Zero to Hero", "Mystic Water", ["Flip Turn", "Jet Punch", "Wave Crash", "Protect"]),
            set("Charizard", "Blaze", "Charizardite Y", ["Heat Wave", "Air Slash", "Solar Beam", "Roar"]),
        ],
        [
            aegislash,
            castform,
            morpeko,
            set("Ninetales-Alola", "Snow Warning", "Light Clay", ["Blizzard", "Whirlwind", "Protect", "Snowscape"]),
            set("Pelipper", "Drizzle", "Leftovers", ["Hurricane", "U-turn", "Dragon Tail", "Surf"]),
            set("Mimikyu", "Disguise", "Focus Sash", ["Play Rough", "Shadow Sneak", "Swords Dance", "Baton Pass"]),
        ],
    ];
    let text = format!("[{}]", teams.iter().map(|t| format!("[{}]", t.join(","))).collect::<Vec<_>>().join(","));
    TeamPool::from_json_strict(&text).expect("form pool")
}

fn pools() -> Vec<(&'static str, Arc<TeamPool>)> {
    let weather = TeamPool::from_file(&format!("{}/../bench/data/pools/pilot_weather.json", env!("CARGO_MANIFEST_DIR"))).expect("pool");
    vec![("forms", Arc::new(form_pool())), ("real", Arc::new(common::pool())), ("pilot_weather", Arc::new(weather))]
}

fn cfg(games: usize, seed: u64, rbr: bool) -> EnvConfig {
    EnvConfig { games, seed, team_mode: TeamMode::AsGiven, max_steps: 300, checks: false, keep_records: false, auto_locked: true, replace_before_rows: rbr, pickers: [env::Picker::Manual; 2] }
}

/// A form that is not the base species, or one shown changing on the field.
fn changing(f: SpeciesId) -> bool {
    f.data().base_species != f || ["aegislash", "castform", "morpeko"].contains(&f.id())
}

#[test]
fn battle_form_is_the_state_form() {
    let mut t = Tally::default();
    let (mut compared, mut changed, mut fainted) = (0u64, 0u64, 0u64);
    for (k, (name, pool)) in pools().into_iter().enumerate() {
        for rbr in [true, false] {
            let mut env = BatchEnv::new(pool.clone(), cfg(64, 7300 + k as u64 * 10 + rbr as u64, rbr));
            let mut legal = Vec::new();
            let mut acts = Vec::new();
            for call in 0..400u64 {
                for g in 0..env.len() {
                    let s = env.slot(g);
                    if s.pending.kind == RequestKind::Preview {
                        continue;
                    }
                    let st = &s.game.state;
                    for seat in 0..2 {
                        if s.seats.held_events[seat] > 0 {
                            continue;
                        }
                        let b = env.battle(g, seat);
                        for (bs, side) in [(Side::Own, seat), (Side::Opp, 1 - seat)] {
                            let Some(picks) = s.picks[side] else { continue };
                            let illusion = picks.iter().any(|&i| s.rosters[side][i as usize].ability == abilities::ILLUSION);
                            if bs == Side::Opp && illusion {
                                continue;
                            }
                            for i in 0..TEAM {
                                let m = &st.sides[side].mons[i];
                                let bm = &b.side(bs).team[picks[i] as usize];
                                if m.transformed || bm.entries == 0 || (bs == Side::Opp && !bm.seen) {
                                    continue;
                                }
                                let bf = bm.form.or(bm.species);
                                compared += 1;
                                changed += changing(m.species) as u64;
                                fainted += (m.hp == 0) as u64;
                                if bf != Some(m.species) {
                                    let key = format!("{} {} battle {} state {}", if bs == Side::Own { "own" } else { "opp" }, if m.hp == 0 { "fainted" } else if st.sides[side].single_slot() as usize == i && st.sides[side].single_occupied() { "active" } else { "bench" }, bf.map_or("?", |x| x.id()), m.species.id());
                                    t.add(&key, || format!("{} game {} turn {} seat {}", name, g, st.turn, seat));
                                }
                            }
                        }
                    }
                }
                acts.clear();
                for g in 0..env.len() {
                    env.legal_actions(g, &mut legal);
                    let mut r = Seeded::new(mix(mix(7300 + k as u64, call), g as u64));
                    acts.push(legal[r.below(legal.len() as u32) as usize]);
                }
                env.act(&acts).unwrap();
            }
        }
    }
    eprintln!("battle forms: {} compared ({} in a changing species or form, {} fainted); differences {:?}", compared, changed, fainted, t);
    assert!(compared > 500_000 && changed > 50_000 && fainted > 20_000, "too few compared: {} {} {}", compared, changed, fainted);
    assert!(t.total() == 0, "the Battle's form differs from the State's: {:?}", t);
}

/// A form the build table has no builds of draws its base species' builds when the form differs in nothing a
/// build reads (fix18, 9 Dec 2026; before, Vivillon-Pokeball fell to the fill while pcsa's builds were under
/// "Vivillon"): the same stats, types and abilities. A form that differs (Rotom-Wash) does not, nor a Mega,
/// and a form with builds of its own keeps them.
#[test]
fn build_table_form_falls_back_to_its_base() {
    let sp = |x: &str| SpeciesId::from_id(x).unwrap();
    assert_eq!(env::sets::same_as_base(sp("vivillonpokeball")), Some(sp("vivillon")));
    assert_eq!(env::sets::same_as_base(sp("alcremierubyswirl")), Some(sp("alcremie")));
    assert_eq!(env::sets::same_as_base(sp("vivillon")), None);
    assert_eq!(env::sets::same_as_base(sp("rotomwash")), None, "other types and stats");
    assert_eq!(env::sets::same_as_base(sp("charizardmegay")), None);
    let t = env::sets::BuildTable::from_json(
        r#"{"Vivillon":[{"count":3,"item":"Focus Sash","ability":"Compound Eyes","moves":["Sleep Powder","Hurricane","Bug Buzz","Quiver Dance"],"nature":"Timid","evs":{"hp":2,"spa":32,"spe":32}}],
            "Rotom":[{"count":2,"item":"Choice Scarf","ability":"Levitate","moves":["Thunderbolt","Shadow Ball","Volt Switch","Trick"],"nature":"Timid","evs":{"hp":2,"spa":32,"spe":32}}],
            "Alcremie-Ruby-Swirl":[{"count":1,"item":"Leftovers","ability":"Aroma Veil","moves":["Dazzling Gleam","Recover","Calm Mind","Mystical Fire"],"nature":"Bold","evs":{"hp":32,"def":32,"spd":2}}]}"#,
    )
    .unwrap();
    assert_eq!(t.get(sp("vivillonpokeball")).len(), 1);
    assert_eq!(t.get(sp("vivillonpokeball"))[0].spec.item, items::FOCUSSASH);
    assert!(t.get(sp("rotomwash")).is_empty());
    assert_eq!(t.get(sp("alcremierubyswirl")).len(), 1, "its own builds");
    assert!(t.get(sp("alcremie")).is_empty(), "no fallback from a base to a form");
}
