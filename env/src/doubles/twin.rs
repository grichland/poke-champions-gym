//! The hidden-information twin check of the doubles view (`PROJECT.md` DD6). A game is played with
//! random choices; a twin is then built in which the opponent of the checked seat differs only in
//! what that seat has not been shown (also in games with Illusion, Imposter and moves that call or
//! copy other moves): its two PokÃ©mon left at preview (moves, item, ability, nature, stat points),
//! the moves of brought PokÃ©mon that were never chosen nor shown, an item or ability never shown,
//! and the stat points and nature of the brought ones (games i % 4 == 0 change only the two left at
//! preview, 1 also the brought ones' hidden moves, item and ability, 2 and 3 their stat points and
//! nature too). Both games are replayed with the same choices and seed. Until the first step whose
//! rows differ (a changed fact acted and was shown), the checked seat's view, pending decision and
//! mask must be identical in both.
//!
//! Showdown's request itself tells a side's first position the truth about a trap or Imprison: a
//! mask difference there is counted as `explained:`. At the checked seat's decisions the
//! observation arrays (`obs::doubles`) must be identical too.

use super::{DConfig, DCounters, DCtx, DKind, DSlot};
use crate::teams::{mix, Team, TeamMode, TeamPool};
use cg_engine::sim::data::*;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::MAX_ACTIVE;
use cg_engine::sim::log::Fx;
use cg_engine::sim::Row;
use emit::check::Tally;
use obs::doubles::DObs;
use players::doubles::layout::{decode, TurnAction};
use players::doubles::view::{disguised_as, DView, ItemSeen};
use players::Rng;

/// What the twin check found.
#[derive(Clone, Debug, Default)]
pub struct TwinReport {
    /// games played
    pub games: u64,
    /// games whose twin differs in something
    pub changed: u64,
    /// games with Illusion, Imposter or a move that calls or copies other moves on either team
    pub special: u64,
    /// decisions and steps compared while the rows were the same
    pub decisions: u64,
    /// decisions of the checked seat whose observation arrays were compared
    pub observations: u64,
    /// steps compared while the rows were the same
    pub steps: u64,
    /// games whose rows came to differ (a changed fact was shown)
    pub shown: u64,
    /// games whose twin could not take a choice of the original (the changed seat's own options
    /// differed)
    pub twin_illegal: u64,
    /// differences the checked seat was shown while nothing it can see differed, by kind
    pub mismatches: Tally,
}

/// Moves a twin may take in place of a hidden one: plain moves no set of the game holds.
const FRESH_MOVES: [&str; 16] = [
    "tackle", "pound", "scratch", "ember", "watergun", "vinewhip", "thundershock", "gust", "peck", "lick", "rockthrow", "mudslap", "icywind", "absorb", "acid", "confusion",
];
const FRESH_ITEMS: [&str; 12] =
    ["destinyknot", "bindingband", "smoothrock", "heatrock", "damprock", "icyrock", "lightclay", "laggingtail", "shedshell", "everstone", "luckypunch", "metronome"];
const INERT_ABILITIES: [&str; 4] = ["ballfetch", "honeygather", "illuminate", "runaway"];
/// Abilities and moves that show or copy other Pokémon's identity or moves (counted in `special`).
const SPECIAL: [&str; 12] = ["illusion", "imposter", "metronome", "assist", "copycat", "sleeptalk", "mefirst", "mirrormove", "naturepower", "mimic", "transform", "sketch"];

fn ids_of<T>(names: &[&str], f: impl Fn(&str) -> Option<T>) -> Vec<T> {
    names.iter().filter_map(|n| f(n)).collect()
}

fn checked_rng_action(mask: &[bool], rng: &mut Rng) -> u16 {
    let legal: Vec<u16> = (0..mask.len() as u16).filter(|&a| mask[a as usize]).collect();
    legal[rng.below(legal.len())]
}

/// A short description of where two views differ, and the two Pokémon (or sides) that differ.
fn view_diff(a: &DView, b: &DView) -> (String, String) {
    for rel in 0..2 {
        for r in 0..6 {
            let (x, y) = (&a.sides[rel].mons[r], &b.sides[rel].mons[r]);
            if x != y {
                let who = if rel == 0 { "own" } else { "opp" };
                let f = if x.moves != y.moves || x.nmoves != y.nmoves {
                    "moves"
                } else if x.item != y.item {
                    "item"
                } else if x.ability != y.ability {
                    "ability"
                } else if x.hp_pct != y.hp_pct || x.hp != y.hp {
                    "hp"
                } else if x.stats != y.stats {
                    "stats"
                } else if x.form != y.form {
                    "form"
                } else {
                    "other"
                };
                return (format!("view:{}:{}", who, f), format!("{}: {:?} / {:?} | {:?} / {:?} | {:?} / {:?}", x.species.id(), x.ability.map(|a| a.id()), y.ability.map(|a| a.id()), x.item, y.item, x.hp_pct, y.hp_pct));
            }
        }
        if a.sides[rel] != b.sides[rel] {
            return (format!("view:side{}", rel), format!("{:?} / {:?}", a.sides[rel].conds(), b.sides[rel].conds()));
        }
    }
    ("view:field".into(), format!("{:?} {:?} / {:?} {:?}", a.weather, a.terrain, b.weather, b.terrain))
}

fn seat_mon_slot(s: &DSlot, seat: usize, pos: usize) -> Option<usize> {
    let slot = s.state.sides[seat].slot_at(pos)?;
    Some(s.picks[seat]?[slot] as usize)
}

/// The twin's teams: side `o` changed where seat `1 - o` was not shown. Returns None when nothing
/// changed.
fn twin_teams(teams: &[Team; 2], o: usize, picks: [u8; 4], fin: &DView, chosen: &[[bool; 4]; 6], brought_too: bool, stats_too: bool) -> Option<[Team; 2]> {
    let mut tw = *teams;
    let all_moves: Vec<MoveId> = teams.iter().flat_map(|t| t.iter().flat_map(|m| m.moves[..m.nmoves as usize].to_vec())).collect();
    let mut fresh_moves: Vec<MoveId> = ids_of(&FRESH_MOVES, MoveId::from_id).into_iter().filter(|m| !all_moves.contains(m)).collect();
    let held: Vec<ItemId> = teams.iter().flatten().map(|m| m.item).collect();
    let mut fresh_items: Vec<ItemId> = ids_of(&FRESH_ITEMS, ItemId::from_id).into_iter().filter(|i| !held.contains(i)).collect();
    let inert: Vec<AbilityId> = ids_of(&INERT_ABILITIES, AbilityId::from_id);
    let mut changed = false;
    for r in 0..6 {
        let brought = picks.contains(&(r as u8));
        if brought && !brought_too {
            continue;
        }
        let seen = &fin.sides[1].mons[r];
        let m = &mut tw[o][r];
        for k in 0..m.nmoves as usize {
            let hidden = !brought || (!chosen[r][k] && !seen.moves().contains(&m.moves[k]));
            if hidden {
                if let Some(f) = fresh_moves.pop() {
                    m.moves[k] = f;
                    changed = true;
                }
            }
        }
        if (!brought || seen.item == ItemSeen::Unknown) && !m.item.is_none() {
            if let Some(f) = fresh_items.pop() {
                m.item = f;
                changed = true;
            }
        }
        if !brought || seen.ability.is_none() {
            if let Some(&a) = inert.iter().find(|&&a| a != m.ability) {
                m.ability = a;
                changed = true;
            }
        }
        if !brought || stats_too {
            m.nature = (m.nature + 7) % 25;
            m.evs.rotate_left(1);
            changed = true;
        }
    }
    changed.then_some(tw)
}

/// Plays `games` games of the pool with random choices and compares each with its twin.
pub fn twin_check(pool: &TeamPool, games: usize, seed: u64, max_steps: u32) -> TwinReport {
    let mut rep = TwinReport::default();
    let cfg = DConfig { games: 1, seed, max_steps, stop_on_unimplemented: false };
    for i in 0..games {
        rep.games += 1;
        let mut draw = Seeded::new(mix(seed, i as u64));
        let (ids, teams) = pool.draw(&mut draw, TeamMode::AsGiven);
        let special = teams.iter().flatten().any(|m| SPECIAL.contains(&m.ability.id()) || m.moves[..m.nmoves as usize].iter().any(|x| SPECIAL.contains(&x.id())));
        rep.special += special as u64;
        let c = i % 2;
        let o = 1 - c;
        let ep_seed = mix(seed ^ 0x7717, i as u64);
        // the original, its choices recorded
        let mut c0 = DCounters::default();
        let mut a = DSlot::with_teams(i, teams, ids, ep_seed);
        a.keep_end = true;
        let mut acts = Vec::new();
        let mut chosen = [[false; 4]; 6];
        loop {
            let mut rng = Rng::new(mix(mix(seed, i as u64), a.decision));
            let act = checked_rng_action(&a.mask, &mut rng);
            if a.pending.seat as usize == o && a.pending.kind == DKind::Turn {
                if let (Some(TurnAction::Move { slot, .. }), Some(r)) = (decode(act), seat_mon_slot(&a, o, a.pending.pos as usize)) {
                    chosen[r][slot as usize % 4] = true;
                }
            }
            acts.push(act);
            let done = a.act(&mut DCtx { cfg: &cfg, pool, c: &mut c0 }, act);
            if done.is_some() {
                break;
            }
        }
        let fin = a.views[c];
        let Some(picks) = a.picks[o] else { continue };
        let Some(tw) = twin_teams(&teams, o, picks, &fin, &chosen, i % 4 != 0, i % 4 >= 2) else { continue };
        rep.changed += 1;
        // the original again beside its twin, the same choices
        let mut x = DSlot::with_teams(i, teams, ids, ep_seed);
        let mut y = DSlot::with_teams(i, tw, ids, ep_seed);
        x.keep_end = true;
        y.keep_end = true;
        let (mut cx, mut cy) = (DCounters::default(), DCounters::default());
        let ctx = |k: usize, s: &DSlot| format!("seed {} game {} decision {} turn {}", seed, i, k, s.state.turn);
        let (mut ox, mut oy) = (Box::<DObs>::default(), Box::<DObs>::default());
        for (k, &act) in acts.iter().enumerate() {
            if cx.refusals != cy.refusals {
                // the game refused a choice in one twin only: it showed a hidden trap or Imprison
                rep.shown += 1;
                break;
            }
            if x.pending != y.pending {
                rep.mismatches.add("pending", || format!("{}: {:?} / {:?}; last rows {:?}", ctx(k, &x), x.pending, y.pending, x.act_rows));
                break;
            }
            if x.views[c] != y.views[c] {
                let (key, what) = view_diff(&x.views[c], &y.views[c]);
                rep.mismatches.add(&key, || format!("{}: {}; last rows {:?}", ctx(k, &x), what, x.act_rows));
                break;
            }
            if x.pending.seat as usize == c && x.mask != y.mask {
                let hid = |s: &DSlot| {
                    (0..MAX_ACTIVE).any(|p| {
                        s.state.sides[c].slot_at(p).map_or(false, |k| {
                            let m = &s.state.sides[c].mons[k];
                            m.trap_hidden || m.moves.iter().any(|ms| ms.disabled_hidden)
                        })
                    })
                };
                let told = hid(&x) || hid(&y);
                rep.mismatches.add(if told { "explained:mask_told_by_request" } else { "mask" }, || ctx(k, &x));
                break;
            }
            if x.pending.seat as usize == c {
                x.observe_into(ox.out());
                y.observe_into(oy.out());
                if ox != oy {
                    rep.mismatches.add("observation", || ctx(k, &x));
                    break;
                }
                rep.observations += 1;
            }
            rep.decisions += 1;
            if !y.mask[act as usize] {
                rep.twin_illegal += 1;
                break;
            }
            let dx = x.act(&mut DCtx { cfg: &cfg, pool, c: &mut cx }, act);
            let dy = y.act(&mut DCtx { cfg: &cfg, pool, c: &mut cy }, act);
            // what the game shows beyond the rows: the HP a Pokémon comes in with (Regenerator's
            // unseen heal) and whom an Illusion user enters as, the abilities Skill Swap between
            // foes names, and what a Transform copies (the transformed side's request shows its
            // moves and stats)
            let shown_more = |s: &DSlot| -> Vec<u16> {
                let mon = |w: (u8, u8)| &s.state.sides[w.0 as usize].mons[w.1 as usize];
                let mut v = Vec::new();
                for r in &s.act_rows {
                    match *r {
                        Row::Enter { p, .. } => {
                            v.push(mon(p).hp);
                            v.push(disguised_as(&s.state, p.0 as usize, p.1 as usize, &s.act_rows).map_or(99, |t| t as u16));
                        }
                        Row::Transform { p, .. } => {
                            let m = mon(p);
                            v.extend(m.moves.iter().map(|x| x.id.0));
                            v.extend(m.stats.iter().copied());
                            v.push(m.ability.0);
                        }
                        Row::Once { p: Some(u), fx: Fx::Move(mv), of: Some(t) } if mv == moves::SKILLSWAP && u.0 != t.0 => {
                            v.push(mon(u).ability.0);
                            v.push(mon(t).ability.0);
                        }
                        _ => {}
                    }
                }
                v
            };
            if x.act_steps != y.act_steps || x.act_rows != y.act_rows || shown_more(&x) != shown_more(&y) {
                rep.shown += 1;
                break;
            }
            rep.steps += x.act_steps as u64;
            if dx.is_some() || dy.is_some() {
                if dx != dy || x.views[c] != y.views[c] {
                    let (key, what) = view_diff(&x.views[c], &y.views[c]);
                    rep.mismatches.add(&key, || format!("{} (at the end): {}", ctx(k, &x), what));
                }
                break;
            }
        }
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twins_see_the_same() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/doubles/teams.json");
        let pool = TeamPool::from_file(path).unwrap();
        let r = twin_check(&pool, 600, 5, 300);
        println!("{:?}", r);
        assert!(r.changed > 500 && r.decisions > 5000 && r.observations > 2500 && r.special > 50, "{:?}", r);
        assert_eq!(r.mismatches.unexplained(), 0, "{:?}", r.mismatches);
    }

    #[test]
    #[ignore]
    fn twins_long() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/doubles/teams.json");
        let pool = TeamPool::from_file(path).unwrap();
        let seed = std::env::var("TWIN_SEED").ok().and_then(|x| x.parse().ok()).unwrap_or(7);
        let games = std::env::var("TWIN_GAMES").ok().and_then(|x| x.parse().ok()).unwrap_or(600);
        let r = twin_check(&pool, games, seed, 300);
        println!("{:?}", r);
        assert_eq!(r.mismatches.unexplained(), 0, "{:?}", r.mismatches);
    }
}
