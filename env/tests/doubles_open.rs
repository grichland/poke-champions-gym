//! The open (perfect-information) observation per seat (`DoublesEnv::observe_open`, interface D2 section 3):
//! its layout against the per-position contract's tables; every observation of both seats valid
//! (`obs::doubles::open::check`) and true against the State over random games; the same whatever the other
//! seat chose; the same for any thread count and seat argument; carried by snapshot, fork and restore;
//! Illusion shown as itself; first-turn, protect-run and context facts on set positions; the positions with
//! nothing to decide; restarts, stuck and ended slots; nothing changed by a call.

use battle::Side;
use cg_engine::sim::data::*;
use cg_engine::sim::doubles::{chooses_target, DSideOptions};
use cg_engine::sim::log::{Fx, Row};
use cg_engine::sim::state::{ActionKind, State};
use cg_engine::sim::Kind;
use env::doubles::open::DOpenBufs;
use env::doubles::{layout, pair, unpair, DConfig, DCounters, DCtx, DKind, DResult, DSlot, DoublesEnv, N_PAIRS, N_TURN};
use env::ruleset::{Ruleset, DEFAULT_DOUBLES, EMBEDDED};
use env::teams::{mix, read_file, TeamPool};
use obs::doubles::layout as old;
use obs::doubles::open::{self as op, check, DOpen, OpenEntries, OpenKind};
use obs::doubles::{observe_doubles_into, DObs};
use obs::vocab;
use players::doubles::max_damage::fighter;
use players::doubles::view::{DView, ItemSeen, ROSTER};
use players::doubles::Decision;
use players::view::{speed, FieldView};
use players::Rng;
use std::sync::Arc;

// ---------------------------------------------------------------------------------------------- pools

fn repo(path: &str) -> String {
    format!("{}/../{}", env!("CARGO_MANIFEST_DIR"), path)
}

/// A teams file read under the built-in doubles ruleset, as `DoublesEnv` in Python reads it.
fn file_pool(path: &str) -> Arc<TeamPool> {
    let rs = Ruleset::load(DEFAULT_DOUBLES).expect("the doubles ruleset");
    let text = read_file(&repo(path)).expect("teams file");
    Arc::new(TeamPool::read_under(&text, Some(Arc::new(rs))).expect("teams").at_least_two().expect("two teams"))
}

fn shipped() -> Arc<TeamPool> {
    file_pool("python/champions_gym/data/teams_doubles.json")
}

fn coverage() -> Arc<TeamPool> {
    file_pool("tools/rig/data/doubles/coverage_teams.json")
}

/// One set; an empty item is left out.
fn set(sp: &str, item: &str, ab: &str, mv: &[&str]) -> String {
    let moves: Vec<String> = mv.iter().map(|m| format!("{:?}", m)).collect();
    let item = if item.is_empty() { String::new() } else { format!(r#""item":"{}","#, item) };
    format!(r#"{{"species":"{}",{}"ability":"{}","moves":[{}],"nature":"Serious","gender":"M","level":50}}"#, sp, item, ab, moves.join(","))
}

/// Teams of six sets each, read without a ruleset (no legality checks), battles under `rs`'s overrides.
fn built_pool(teams: &[Vec<String>], rs: Option<Ruleset>) -> Arc<TeamPool> {
    let text = format!("[{}]", teams.iter().map(|t| format!("[{}]", t.join(","))).collect::<Vec<_>>().join(","));
    let mut p = TeamPool::read(&text).expect("teams");
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    p.ruleset = rs.map(Arc::new);
    Arc::new(p)
}

fn six(f: impl Fn(usize) -> String) -> Vec<String> {
    (0..6).map(f).collect()
}

/// Bulky foes that hit back.
fn foes() -> Vec<String> {
    vec![
        set("Snorlax", "", "Thick Fat", &["Body Slam", "Protect", "Earthquake", "Iron Defense"]),
        set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
        set("Corviknight", "", "Pressure", &["Brave Bird", "Protect", "Iron Defense", "Body Press"]),
        set("Clefable", "", "Magic Guard", &["Moonblast", "Protect", "Calm Mind", "Flamethrower"]),
        set("Hippowdon", "", "Sand Stream", &["Earthquake", "Protect", "Rock Slide", "Iron Defense"]),
        set("Garchomp", "", "Rough Skin", &["Earthquake", "Dragon Claw", "Rock Slide", "Protect"]),
    ]
}

/// Locked moves (Outrage, Thrash, Fly, Dig) and recharge (Hyper Beam, Giga Impact).
fn lock_pool() -> Arc<TeamPool> {
    let lock = vec![
        set("Dragonite", "", "Inner Focus", &["Outrage", "Hyper Beam", "Fly", "Protect"]),
        set("Salamence", "", "Moxie", &["Outrage", "Hyper Beam", "Fly", "Dragon Claw"]),
        set("Hydreigon", "", "Pressure", &["Outrage", "Giga Impact", "Dig", "Protect"]),
        set("Tauros", "", "Intimidate", &["Thrash", "Hyper Beam", "Earthquake", "Protect"]),
        set("Garchomp", "", "Rough Skin", &["Outrage", "Dig", "Giga Impact", "Protect"]),
        set("Snorlax", "", "Thick Fat", &["Giga Impact", "Hyper Beam", "Body Slam", "Protect"]),
    ];
    built_pool(&[lock.clone(), foes(), lock], None)
}

/// The built-in doubles ruleset with Iron Defense's maximum PP set to 1.
fn one_pp_ruleset() -> Ruleset {
    let mv = MoveId::from_id("irondefense").unwrap();
    let text = EMBEDDED.iter().find(|x| x.0 == DEFAULT_DOUBLES).unwrap().1;
    let ov = format!(r#""overrides": [{{"table": "moves", "id": {}, "key": "{}", "field": "max_pp", "base": {}, "value": 1}}],"#, mv.0, mv.id(), mv.data().max_pp);
    Ruleset::from_json(&text.replace("\"overrides\": [],", &ov)).expect("the PP ruleset")
}

/// Iron Defense with one PP: Struggle from the second turn on, with switches, and trapped by Shadow Tag.
fn struggle_pool() -> Arc<TeamPool> {
    let sp = ["Snorlax", "Toxapex", "Corviknight", "Clefable", "Hippowdon", "Audino"];
    let a = six(|i| set(sp[i], "", "Pressure", &["Iron Defense"]));
    let b = six(|i| set(sp[5 - i], "", "Pressure", &["Iron Defense", "Body Slam"]));
    let tag = six(|_| set("Gengar-Mega", "", "Shadow Tag", &["Iron Defense", "Protect"]));
    built_pool(&[a, b, tag], Some(one_pp_ruleset()))
}

/// Dondozo with each Tatsugiri form.
fn commander_pool() -> Arc<TeamPool> {
    let tatsu = |form: &str, item: &str| set(form, item, "Commander", &["Draco Meteor", "Muddy Water", "Icy Wind", "Protect"]);
    let dozo = |item: &str| set("Dondozo", item, "Unaware", &["Order Up", "Wave Crash", "Earthquake", "Protect"]);
    let f = foes();
    built_pool(
        &[
            vec![tatsu("Tatsugiri", "Choice Scarf"), dozo("Leftovers"), f[0].clone(), f[1].clone(), f[2].clone(), f[3].clone()],
            vec![dozo("Sitrus Berry"), tatsu("Tatsugiri-Droopy", "Focus Sash"), f[4].clone(), dozo("Leftovers"), f[5].clone(), f[0].clone()],
            vec![tatsu("Tatsugiri-Stretchy", "Leftovers"), f[2].clone(), dozo("Leftovers"), tatsu("Tatsugiri", "Focus Sash"), f[1].clone(), f[3].clone()],
        ],
        None,
    )
}

/// Pivots into Eject Button holders and Emergency Exit: replaces in the middle of a turn, for one seat and
/// for both.
fn pivot_pool() -> Arc<TeamPool> {
    let sp = ["Scizor", "Rotom", "Pawmot", "Raichu", "Jolteon", "Scizor"];
    let pivots = six(|i| set(sp[i], "", "Pressure", &["U-turn", "Volt Switch", "Protect", "Body Slam"]));
    let eject = six(|i| set(["Snorlax", "Toxapex", "Corviknight", "Clefable", "Hippowdon", "Audino"][i], "Eject Button", "Pressure", &["Iron Defense", "Protect", "Body Slam", "Earthquake"]));
    let exit = six(|_| set("Golisopod", "", "Emergency Exit", &["Iron Defense", "Protect", "Liquidation", "First Impression"]));
    built_pool(&[pivots, eject, exit], None)
}

// ---------------------------------------------------------------------------------------------- helpers

fn cfg(games: usize, seed: u64) -> DConfig {
    DConfig { games, seed, max_steps: 300, stop_on_unimplemented: true }
}

fn seat_env(pool: Arc<TeamPool>, games: usize, seed: u64, threads: usize) -> DoublesEnv {
    let mut e = DoublesEnv::new_per_seat(pool, cfg(games, seed), ["random", "random"]).expect("a per-seat env");
    e.set_threads(threads);
    e
}

fn legal(m: &[bool; N_PAIRS]) -> Vec<u16> {
    (0..N_PAIRS as u16).filter(|&p| m[p as usize]).collect()
}

fn random_pairs(env: &DoublesEnv, seed: u64, call: u64) -> Vec<u16> {
    (0..env.len())
        .map(|g| {
            let l = legal(&env.pair_mask(g));
            l[Rng::new(mix(mix(seed, call), g as u64)).below(l.len())]
        })
        .collect()
}

/// Both seats' observations of every game.
fn both(env: &DoublesEnv, threads: Option<usize>) -> [DOpenBufs; 2] {
    let n = env.len();
    let mut out = [DOpenBufs::new(n), DOpenBufs::new(n)];
    for seat in 0..2 {
        env.observe_open(Some(seat as u8), out[seat].batch(), threads).unwrap();
    }
    out
}

/// The single actions of position `pos` that appear in a legal pair.
fn singles(m: &[bool; N_PAIRS], pos: usize) -> Vec<u16> {
    let mut v: Vec<u16> = legal(m).into_iter().map(|p| if pos == 0 { unpair(p).0 } else { unpair(p).1 }).collect();
    v.sort();
    v.dedup();
    v
}

fn pm_of(o: &DOpen) -> [bool; N_PAIRS] {
    std::array::from_fn(|i| o.pair_mask[i / 45][i % 45] == 1)
}

/// The engine side and brought slot of row `r` of `seat`'s observation (None: not brought).
fn engine_of(s: &DSlot, seat: usize, r: usize) -> (usize, Option<usize>) {
    let es = if r < ROSTER { seat } else { 1 - seat };
    let picks = s.picks[es].unwrap();
    (es, picks.iter().position(|&x| x as usize == r % ROSTER))
}

fn residual_queued(st: &State) -> bool {
    st.queue.as_slice().iter().any(|a| a.kind == ActionKind::Residual)
}

fn hp_frac(hp: u16, maxhp: u16, fainted: bool) -> f32 {
    if fainted {
        return 0.0;
    }
    let pct = if maxhp == 0 { 0.0 } else { hp as f32 * 100.0 / maxhp as f32 };
    (pct / 100.0).clamp(0.0, 1.0)
}

/// The run of protecting moves from the engine's counter, by division.
fn run_of(counter: i16) -> u8 {
    let (mut c, mut run) = (counter, 0u8);
    while c >= 3 && run < 3 {
        c /= 3;
        run += 1;
    }
    run.max(1)
}

/// The field as the estimate reads it, from the State, for `seat`.
fn field_of(st: &State, seat: usize) -> FieldView {
    let mut f = FieldView::default();
    let mut suppressed = false;
    for side in 0..2 {
        for p in 0..2 {
            if let Some(slot) = st.sides[side].slot_at(p) {
                let m = &st.sides[side].mons[slot];
                if !m.fainted && m.ability.data().suppress_weather {
                    suppressed = true;
                }
            }
        }
    }
    if !suppressed && !st.field.weather.id.is_none() {
        f.weather = Some(st.field.weather.id);
    }
    if !st.field.terrain.id.is_none() {
        f.terrain = Some(st.field.terrain.id);
    }
    let rooms = &st.field.pseudo[..st.field.npseudo as usize];
    f.trick_room = rooms.iter().any(|x| x.id == conds::TRICKROOM);
    f.wonder_room = rooms.iter().any(|x| x.id == conds::WONDERROOM);
    f.gravity = rooms.iter().any(|x| x.id == conds::GRAVITY);
    for rel in 0..2 {
        let es = if rel == 0 { seat } else { 1 - seat };
        f.screens[rel][3] = st.sides[es].conds().iter().any(|c| c.id == conds::TAILWIND);
    }
    f
}

/// One observation against the State; problems as text. `mega` counts the positions choosing a move at a
/// turn without and with a legal Mega pair.
fn truth(s: &DSlot, seat: usize, o: &DOpen, e: &OpenEntries, mega: &mut [u64; 2]) -> Vec<String> {
    let mut bad = Vec::new();
    let st = &s.state;
    let ov = &s.open_views.as_ref().unwrap()[seat];
    // the preview fill of the other side, for the members not seen
    let fill = {
        let pv = DView::preview_open(seat as u8, &s.rosters[seat], &s.rosters[1 - seat]);
        let mut x = DOpen::default();
        op::observe_open(&pv, &s.truth[seat], OpenKind::Turn, &mut x);
        x
    };
    let magic_room = st.field.pseudo[..st.field.npseudo as usize].iter().any(|x| x.id == conds::MAGICROOM);
    for r in 0..12 {
        let (es, slot) = engine_of(s, seat, r);
        let (row, ids) = (&o.rows[r], &o.row_ids[r]);
        if ids[2] == vocab::ITEM_UNKNOWN || row[old::R_KNOWN] != 1.0 || row[old::R_KNOWN + 2] != 1.0 {
            bad.push(format!("row {} item or ability unknown", r));
        }
        let seen = if r < ROSTER { slot.is_some() } else { row[old::R_BROUGHT] == 1.0 };
        if seen {
            let Some(slot) = slot else {
                bad.push(format!("row {} seen but not brought", r));
                continue;
            };
            let m = &st.sides[es].mons[slot];
            if row[old::R_HP] != hp_frac(m.hp, m.maxhp, m.fainted) {
                bad.push(format!("row {} hp {} vs {}/{}", r, row[old::R_HP], m.hp, m.maxhp));
            }
            let item = if m.item.is_none() { vocab::ITEM_NONE } else { m.item.0 as i32 + 1 };
            if ids[2] != item || ids[3] != m.ability.0 as i32 || ids[8] != m.ability.0 as i32 || ids[9] != 0 || ids[10] != 0 {
                bad.push(format!("row {} item/ability ids {:?} vs {:?} {:?}", r, ids, m.item, m.ability));
            }
            for k in 0..4 {
                let id = if k < m.nmoves as usize { m.moves[k].id } else { MoveId::NONE };
                if ids[4 + k] != id.0 as i32 {
                    bad.push(format!("row {} move {} id {} vs {}", r, k, ids[4 + k], id.0));
                }
                if !id.is_none() {
                    let ms = &m.moves[k];
                    let pp = if ms.max_pp > 0 { (ms.pp as f32 / ms.max_pp as f32).clamp(0.0, 1.0) } else { 0.0 };
                    if row[old::R_MOVES + old::SLOT_W * k + old::S_PP] != pp {
                        bad.push(format!("row {} move {} pp {} vs {}/{}", r, k, row[old::R_MOVES + old::SLOT_W * k + old::S_PP], ms.pp, ms.max_pp));
                    }
                }
            }
            let stats = [m.maxhp, m.stats[0], m.stats[1], m.stats[2], m.stats[3], m.stats[4]];
            for i in 0..6 {
                if row[old::R_STATS + i] != (stats[i] as f32 / 400.0).clamp(0.0, 2.0) {
                    bad.push(format!("row {} stat {} {} vs {}", r, i, row[old::R_STATS + i], stats[i]));
                }
            }
        } else if r >= ROSTER {
            // not seen: its preview fill (brought and Mega Evolution possible follow the game)
            for c in 0..op::ROW {
                let skip = (old::R_BROUGHT..old::R_BROUGHT + 3).contains(&c) || c == old::R_MEGA + 1;
                if !skip && row[c] != fill.rows[r][c] {
                    bad.push(format!("row {} (not seen) column {} {} vs its fill {}", r, c, row[c], fill.rows[r][c]));
                }
            }
            if ids != &fill.row_ids[r] {
                bad.push(format!("row {} (not seen) ids {:?} vs its fill {:?}", r, ids, fill.row_ids[r]));
            }
            let mega = fill.rows[r][old::R_MEGA + 1] * (1.0 - o.field[old::F_MEGA + 1]);
            if row[old::R_MEGA + 1] != mega {
                bad.push(format!("row {} (not seen) mega possible {}", r, row[old::R_MEGA + 1]));
            }
        }
        // first_turn, protect_run from the State
        let at = slot.and_then(|k| st.sides[es].pos_of_slot(k).map(|p| (k, p)));
        let (ft, pr) = match at {
            Some((k, p)) if !st.sides[es].mons[k].fainted => {
                let m = &st.sides[es].mons[k];
                let run = st.sides[es].pos[p].vol(conds::STALL).map_or(0, |v| run_of(v.counter));
                ((m.active_move_actions == 0) as u8 as f32, (run as f32 / 3.0).min(1.0))
            }
            _ => (0.0, 0.0),
        };
        if row[op::R_FIRST_TURN] != ft || row[op::R_PROTECT_RUN] != pr {
            bad.push(format!("row {} first_turn {} vs {}, protect_run {} vs {}", r, row[op::R_FIRST_TURN], ft, row[op::R_PROTECT_RUN], pr));
        }
    }
    // speeds: the estimate's speed over the true inputs
    let fv = field_of(st, seat);
    for p in 0..4 {
        let r = o.pos_rows[p];
        if r < 0 || o.positions[p][old::P_OCC] != 1.0 {
            continue;
        }
        let r = r as usize;
        let (es, slot) = engine_of(s, seat, r);
        let m = &st.sides[es].mons[slot.unwrap()];
        let mut f = fighter(ov, r / ROSTER, r % ROSTER, false);
        f.side = if r < ROSTER { Side::Own } else { Side::Opp };
        f.stats = [m.maxhp, m.stats[0], m.stats[1], m.stats[2], m.stats[3], m.stats[4]];
        f.boosts = m.boosts;
        f.ability = Some(m.ability);
        f.item = if m.item.is_none() || magic_room || m.ability.id() == "klutz" { None } else { Some(m.item) };
        f.status = m.status;
        let want = (speed(&f, &fv) as f32 / 500.0).clamp(0.0, 4.0);
        if o.positions[p][old::P_SPEED] != want || o.positions[p][old::P_SPEED + 1] != want {
            bad.push(format!("position {} speed {:?} vs {}", p, &o.positions[p][old::P_SPEED..old::P_SPEED + 2], want));
        }
    }
    // pair mask, Mega
    let pm = players::doubles::layout::pair_mask(&s.truth[seat]);
    if pm_of(o) != pm {
        bad.push("pair_mask is not the seat's true one".into());
    }
    for p in 0..2 {
        if singles(&pm, p).iter().any(|&a| (20..40).contains(&a)) {
            let r = o.pos_rows[p];
            if r < 0 || o.rows[r as usize][old::R_MEGA + 1] != 1.0 {
                bad.push(format!("position {} offers Mega Evolution, row {} says {}", p, r, if r >= 0 { o.rows[r as usize][old::R_MEGA + 1] } else { -1.0 }));
            }
        }
    }
    // the can-Mega column is 1 exactly where a Mega pair is legal, for a Pokémon choosing its move at a turn
    if s.truth[seat].kind == Kind::Turn {
        for p in 0..2 {
            let (r, Some(slot)) = (o.pos_rows[p], st.sides[seat].slot_at(p)) else { continue };
            let po = &s.truth[seat].pos[p];
            if r < 0 || st.sides[seat].mons[slot].fainted || st.locked_move((seat, slot)).is_some() || !po.moves.iter().any(|x| *x) {
                continue;
            }
            let offered = singles(&pm, p).iter().any(|&a| (20..40).contains(&a));
            mega[offered as usize] += 1;
            if offered != (o.rows[r as usize][old::R_MEGA + 1] == 1.0) {
                bad.push(format!("position {}: a Mega pair legal {}, row {} can Mega Evolve {}", p, offered, r, o.rows[r as usize][old::R_MEGA + 1]));
            }
        }
    }
    // context
    let col = match s.pending.kind {
        DKind::Replace if residual_queued(st) => 2,
        DKind::Replace => 1,
        _ => 0,
    };
    if o.context[col] != 1.0 {
        bad.push(format!("context {:?}, want column {}", o.context, col));
    }
    if e.kind != s.pending.kind.code() || e.decision != s.decision as i64 || e.episode != s.episode || e.slot != s.index as i32 {
        bad.push(format!("entries {:?}", e));
    }
    bad
}

/// Each filled actions row against a per-position run of the old writer for that action alone.
fn per_action(s: &DSlot, seat: usize, o: &DOpen) -> Vec<String> {
    let mut bad = Vec::new();
    let ov = &s.open_views.as_ref().unwrap()[seat];
    let pm = pm_of(o);
    let t: &DSideOptions = &s.truth[seat];
    let kind = if s.pending.kind == DKind::Replace { DKind::Replace } else { DKind::Turn };
    let mut x = DObs::default();
    for p in 0..2 {
        let po = &t.pos[p];
        for a in singles(&pm, p) {
            let mut mask = [false; layout::N_ACTIONS];
            mask[a as usize] = true;
            let d = Decision { kind, pos: p as u8, mask: &mask, partner: None, forced: po.struggle || po.forced.is_some() };
            observe_doubles_into(ov, &d, None, x.out());
            if x.actions[a as usize] != o.actions[p][a as usize] || x.action_ids[a as usize] != o.action_ids[p][a as usize] {
                bad.push(format!("position {} action {}: {:?} vs per-position {:?}", p, a, &o.actions[p][a as usize][..12], &x.actions[a as usize][..12]));
            }
        }
    }
    bad
}

/// Theirs brought once stood on the field, not brought once four of theirs have, unknown until then;
/// ours the truth; `own` and `brought_slot` by the rules.
fn brought_rules(s: &DSlot, seat: usize, o: &DOpen, stood: &[[bool; 4]; 2]) -> Vec<String> {
    let mut bad = Vec::new();
    let other = 1 - seat;
    let n_stood = stood[other].iter().filter(|x| **x).count();
    for r in 0..12 {
        let (es, slot) = engine_of(s, seat, r);
        let row = &o.rows[r];
        let want = if r < ROSTER {
            if slot.is_some() {
                0
            } else {
                1
            }
        } else if slot.map_or(false, |k| stood[es][k]) {
            0
        } else if n_stood >= 4 {
            1
        } else {
            2
        };
        let got = (0..3).find(|&k| row[old::R_BROUGHT + k] == 1.0);
        if got != Some(want) {
            bad.push(format!("row {} brought {:?}, want {}", r, &row[old::R_BROUGHT..old::R_BROUGHT + 3], want));
        }
        if row[old::R_OWN] != (r < ROSTER) as u8 as f32 {
            bad.push(format!("row {} own", r));
        }
        let bs = &row[old::R_SLOT..old::R_SLOT + 4];
        let want_slot: [f32; 4] = std::array::from_fn(|k| (r < ROSTER && slot == Some(k)) as u8 as f32);
        if bs != want_slot {
            bad.push(format!("row {} brought_slot {:?}", r, bs));
        }
    }
    bad
}

/// Who has stood on the field, per game, from the rows of each act and the positions now.
struct Stood(Vec<[[bool; 4]; 2]>);

impl Stood {
    fn new(env: &DoublesEnv) -> Stood {
        let mut s = Stood(vec![[[false; 4]; 2]; env.len()]);
        for g in 0..env.len() {
            s.now(env, g);
        }
        s
    }
    fn now(&mut self, env: &DoublesEnv, g: usize) {
        let st = &env.slot(g).state;
        for side in 0..2 {
            for p in 0..2 {
                if let Some(k) = st.sides[side].slot_at(p) {
                    self.0[g][side][k] = true;
                }
            }
        }
    }
    fn after_act(&mut self, env: &DoublesEnv) {
        for g in 0..env.len() {
            if env.results()[g].done {
                self.0[g] = [[false; 4]; 2];
            } else {
                for r in &env.slot(g).act_rows {
                    if let Row::Enter { p, .. } = *r {
                        self.0[g][p.0 as usize][p.1 as usize % 4] = true;
                    }
                }
            }
            self.now(env, g);
        }
    }
}

// ---------------------------------------------------------------------------------------------- layout

#[test]
fn layout_follows_the_interface_and_the_old_tables() {
    let shapes: Vec<(&str, Vec<usize>, &str)> = op::ARRAYS.iter().map(|a| (a.name, a.shape.to_vec(), a.dtype)).collect();
    let want: Vec<(&str, Vec<usize>, &str)> = vec![
        ("rows", vec![12, 219], "float32"),
        ("row_ids", vec![12, 11], "int32"),
        ("field", vec![59], "float32"),
        ("positions", vec![4, 19], "float32"),
        ("pos_rows", vec![4], "int32"),
        ("last", vec![12, 8], "float32"),
        ("last_ids", vec![12, 2], "int32"),
        ("context", vec![3], "float32"),
        ("actions", vec![2, 45, 46], "float32"),
        ("action_ids", vec![2, 45], "int32"),
        ("pair_mask", vec![45, 45], "uint8"),
    ];
    assert_eq!(shapes, want);
    let entries: Vec<(&str, &str)> = op::ENTRIES.iter().map(|a| (a.name, a.dtype)).collect();
    assert_eq!(entries, vec![("seat", "uint8"), ("kind", "uint8"), ("slot", "int32"), ("episode", "uint64"), ("decision", "int64"), ("turn", "uint16"), ("pending", "uint8"), ("has_decision", "uint8")]);
    let key = |c: &old::Col| (c.name, c.offset, c.size, c.lo, c.hi);
    let same = |a: &[old::Col], b: &[old::Col]| a.iter().map(key).collect::<Vec<_>>() == b.iter().map(key).collect::<Vec<_>>();
    assert!(same(&op::ROW_COLS[..op::ROW_COLS.len() - 2], old::ROW_COLS), "rows: the old columns");
    let extra: Vec<_> = op::ROW_COLS[op::ROW_COLS.len() - 2..].iter().map(key).collect();
    assert_eq!(extra, vec![("first_turn", 217, 1, 0.0, 1.0), ("protect_run", 218, 1, 0.0, 1.0)]);
    assert!(same(op::FIELD_COLS, old::FIELD_COLS));
    assert!(same(op::POS_COLS, old::POS_COLS));
    assert!(same(op::LAST_COLS, old::LAST_COLS));
    assert!(same(op::ACTION_COLS, old::ACTION_COLS));
    assert_eq!(op::CONTEXT_COLS.iter().map(|c| c.size).sum::<usize>(), 3);
    for (name, t) in op::all_tables() {
        let mut at = 0;
        for c in t {
            assert_eq!(c.offset, at, "{} {}", name, c.name);
            at += c.size;
        }
        let a = op::ARRAYS.iter().find(|a| a.name == name).unwrap();
        assert_eq!(*a.shape.last().unwrap(), at, "{}", name);
    }
    for (a, &len) in op::ARRAYS.iter().zip(op::LENS.iter()) {
        assert_eq!(a.shape.iter().product::<usize>(), len, "{}", a.name);
    }
    // the id columns of row_ids and last_ids keep their places and vocabularies
    let old_ids: Vec<_> = old::ID_COLS.iter().filter(|x| x.0 != "context_ids").map(|x| (x.0, x.1, x.2)).collect();
    let new_ids: Vec<_> = op::ID_COLS.iter().map(|x| (x.0, x.1, x.2)).collect();
    assert_eq!(old_ids, new_ids);
}

// ---------------------------------------------------------------------------------------------- random games against the State

/// What a survey saw.
#[derive(Debug, Default)]
struct Seen {
    observations: u64,
    games: u64,
    turn0: u64,
    /// positions choosing a move at a turn: without, with a legal Mega pair
    mega: [u64; 2],
}

/// Random legal pairs over `min_games` finished games: every observation of both seats at every asked
/// decision passes `check`, agrees with the State, its actions rows with per-position runs (every
/// fourth call) and the brought rules.
fn survey(pool: Arc<TeamPool>, seed: u64, min_games: u64) -> Seen {
    let games = 64;
    let mut env = seat_env(pool, games, seed, 8);
    let mut stood = Stood::new(&env);
    let mut k = Seen::default();
    let mut bad: Vec<String> = Vec::new();
    for call in 0..4000u64 {
        if env.counters.games >= min_games {
            break;
        }
        let obs = both(&env, None);
        for g in 0..games {
            let s = env.slot(g);
            for seat in 0..2 {
                let (o, e) = obs[seat].get(g);
                k.observations += 1;
                k.turn0 += (e.turn == 0) as u64;
                if let Err(x) = check(o.view(), &e) {
                    bad.push(format!("game {} seat {} call {}: check: {}", g, seat, call, x));
                }
                for x in truth(s, seat, &o, &e, &mut k.mega) {
                    bad.push(format!("game {} seat {} call {}: truth: {}", g, seat, call, x));
                }
                for x in brought_rules(s, seat, &o, &stood.0[g]) {
                    bad.push(format!("game {} seat {} call {}: brought: {}", g, seat, call, x));
                }
                if call % 4 == 0 {
                    for x in per_action(s, seat, &o) {
                        bad.push(format!("game {} seat {} call {}: actions: {}", g, seat, call, x));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} problems, first: {:#?}", bad.len(), &bad[..bad.len().min(12)]);
        let acts = random_pairs(&env, seed, call);
        env.act(&acts).unwrap();
        stood.after_act(&env);
    }
    assert!(env.counters.games >= min_games, "{} games", env.counters.games);
    k.games = env.counters.games;
    k
}

#[test]
fn true_and_valid_on_the_shipped_pool() {
    let k = survey(shipped(), 21, 300);
    eprintln!("shipped: {:?}", k);
    assert_eq!(k.turn0, 0, "no replace before turn 1");
    assert!(k.mega[0] > 0 && k.mega[1] > 0, "positions with and without a Mega pair: {:?}", k);
}

#[test]
fn true_and_valid_on_the_coverage_teams() {
    let k = survey(coverage(), 22, 300);
    eprintln!("coverage: {:?}", k);
    assert_eq!(k.turn0, 0, "no replace before turn 1");
}

#[test]
fn true_and_valid_on_built_pools() {
    for (n, pool) in [lock_pool(), struggle_pool(), commander_pool(), pivot_pool()].into_iter().enumerate() {
        let k = survey(pool, 30 + n as u64, 80);
        eprintln!("built pool {}: {:?}", n, k);
    }
}

// ---------------------------------------------------------------------------------------------- the other seat's choice

/// The kind of a pending decision as `context` gives it.
fn kind_of(s: &DSlot) -> OpenKind {
    s.open_kind()
}

/// A game where seat 0 is pending and seat 1 will be asked too: two different answers of seat 0 give
/// seat 1 the same observation, and seat 0's observation while seat 1 is pending is the one it had, but for
/// `pending` and `decision`.
fn other_seat_choice(env: &DoublesEnv, g: usize) -> bool {
    let s = env.slot(g);
    if s.pending.seat != 0 {
        return false;
    }
    let pm0 = layout::pair_mask(&s.truth[0]);
    let pm1 = layout::pair_mask(&s.truth[1]);
    if legal(&pm1).len() < 2 || !matches!(s.truth[1].kind, Kind::Turn | Kind::Replace) {
        return false;
    }
    let l = legal(&pm0);
    let (pa, pb) = (l[0], l[l.len() - 1]);
    let mut c = DCounters::default();
    let mut before = DOpen::default();
    let e_before = s.observe_open(0, &mut before);
    let mut outs = Vec::new();
    for p in [pa, pb] {
        let mut x = s.clone();
        let mut cx = DCtx { cfg: env.config(), pool: env.pool(), c: &mut c };
        assert!(x.act_pair(&mut cx, p).is_none());
        assert_eq!((x.pending.seat, x.act_steps), (1, 0), "seat 1 asked in the same step");
        let (mut o1, mut o0) = (DOpen::default(), DOpen::default());
        let e1 = x.observe_open(1, &mut o1);
        let e0 = x.observe_open(0, &mut o0);
        assert_eq!(check(o1.view(), &e1), Ok(()));
        assert_eq!(check(o0.view(), &e0), Ok(()));
        assert!(o0 == before, "seat 0's arrays changed by its own answer");
        assert_eq!(e0, OpenEntries { pending: 0, decision: e_before.decision + 1, ..e_before });
        outs.push((o1, e1));
    }
    assert!(outs[0].0 == outs[1].0 && outs[0].1 == outs[1].1, "seat 1 sees seat 0's choice");
    true
}

#[test]
fn the_other_seats_choice_is_not_seen() {
    let mut done = [0u32; 3];
    let mut mid_both = 0u32;
    for (k, pool) in [shipped(), pivot_pool(), coverage()].into_iter().enumerate() {
        let games = 64;
        let mut env = seat_env(pool, games, 40 + k as u64, 8);
        for call in 0..1500u64 {
            for g in 0..games {
                let kind = kind_of(env.slot(g));
                let i = match kind {
                    OpenKind::Turn => 0,
                    OpenKind::ReplaceEnd => 1,
                    OpenKind::ReplaceMid => 2,
                };
                if done[i] < 300 && other_seat_choice(&env, g) {
                    done[i] += 1;
                    if kind == OpenKind::ReplaceMid {
                        // both seats replacing in the middle of a turn
                        mid_both += 1;
                        let obs = both(&env, Some(1));
                        for seat in 0..2 {
                            let (o, e) = obs[seat].get(g);
                            assert_eq!(o.context, [0.0, 0.0, 1.0]);
                            assert_eq!((e.kind, e.has_decision), (2, 1));
                        }
                    }
                }
            }
            if done.iter().all(|&d| d >= 300) {
                break;
            }
            let acts = random_pairs(&env, 40 + k as u64, call);
            env.act(&acts).unwrap();
        }
    }
    eprintln!("other-seat comparisons: turn {}, replace at the end {}, replace in the middle {} (both seats replacing mid-turn {})", done[0], done[1], done[2], mid_both);
    assert!(done[0] > 0 && done[1] > 0 && done[2] > 0, "{:?}", done);
}

// ---------------------------------------------------------------------------------------------- threads and seats

#[test]
fn threads_and_seats_agree() {
    let games = 96;
    let run = |threads: usize| {
        let mut env = seat_env(shipped(), games, 50, threads);
        let mut hs = Vec::new();
        for call in 0..120u64 {
            let mut none = DOpenBufs::new(games);
            env.observe_open(None, none.batch(), None).unwrap();
            let [s0, s1] = both(&env, None);
            let mut one = DOpenBufs::new(games);
            env.observe_open(None, one.batch(), Some(1)).unwrap();
            assert_eq!(none, one, "one thread against the pool");
            for g in 0..games {
                let p = env.slot(g).pending.seat as usize;
                let from = if p == 0 { &s0 } else { &s1 };
                assert!(none.get(g) == from.get(g), "seat None is the pending seat's");
                assert_eq!(none.get(g).1.pending, 1);
                assert_eq!(if p == 0 { &s1 } else { &s0 }.get(g).1.pending, 0);
            }
            hs.push((none.hash(), s0.hash(), s1.hash()));
            let acts = random_pairs(&env, 50, call);
            env.act(&acts).unwrap();
        }
        hs
    };
    assert_eq!(run(1), run(8));
}

// ---------------------------------------------------------------------------------------------- snapshot, fork, restore

/// Arrays and entries but `slot` and `episode`.
fn same_but_slot(a: &(DOpen, OpenEntries), b: &(DOpen, OpenEntries)) -> bool {
    a.0 == b.0 && OpenEntries { slot: 0, episode: 0, ..a.1 } == OpenEntries { slot: 0, episode: 0, ..b.1 }
}

#[test]
fn snapshot_fork_restore() {
    let games = 32;
    let pool = shipped();
    let mut env = seat_env(pool.clone(), games, 60, 4);
    for call in 0..6u64 {
        let acts = random_pairs(&env, 60, call);
        env.act(&acts).unwrap();
    }
    // saves at seat 0 and saves with seat 1 pending (seat 0's choice stored), each into a fresh one-game
    // environment, restored and forked
    let mut chosen_saves = 0;
    for g in 0..games {
        let orig = env.slot(g).clone();
        if orig.pending.seat == 1 && orig.chosen[0].iter().any(|c| c.is_some()) {
            chosen_saves += 1;
        }
        let save = env.save(g);
        let mut holder = seat_env(pool.clone(), 1, 61, 1);
        let mut target = seat_env(pool.clone(), 1, 62, 1);
        holder.restore(0, &save, None).unwrap();
        target.restore(0, &save.fork(9), None).unwrap();
        let fork_target = target;
        for seat in 0..2 {
            let mut a = DOpen::default();
            let ea = orig.observe_open(seat, &mut a);
            let mut b = DOpen::default();
            let eb = holder.slot(0).observe_open(seat, &mut b);
            assert!(same_but_slot(&(a.clone(), ea), &(b, eb)), "game {} seat {}: restored", g, seat);
            let mut f = DOpen::default();
            let ef = fork_target.slot(0).observe_open(seat, &mut f);
            assert!(same_but_slot(&(a, ea), &(f, ef)), "game {} seat {}: forked", g, seat);
        }
        assert_eq!(holder.slot(0).pending, orig.pending);
        assert_eq!(holder.slot(0).chosen, orig.chosen);
    }
    assert!(chosen_saves > 0, "no save with seat 1 pending");
    // restored games play on as the originals: saves (one with seat 1 pending) restored into fresh one-game
    // environments, and the original environment advanced with the same answers, compared at every decision
    let mut targets = vec![3usize];
    if let Some(g) = (0..games).find(|&g| g != 3 && env.slot(g).pending.seat == 1 && env.slot(g).chosen[0].iter().any(|c| c.is_some())) {
        targets.push(g);
    }
    let mut restored: Vec<DoublesEnv> = targets
        .iter()
        .map(|&g| {
            let mut a = seat_env(pool.clone(), 1, 63 + g as u64, 1);
            a.restore(0, &env.save(g), None).unwrap();
            a
        })
        .collect();
    let mut live = vec![true; targets.len()];
    let (mut compared, mut ended) = (0u32, 0u32);
    for call in 0..120u64 {
        let orig = both(&env, None);
        let acts = random_pairs(&env, 65, call);
        for (k, &g) in targets.iter().enumerate() {
            if !live[k] {
                continue;
            }
            let [r0, r1] = both(&restored[k], None);
            for (seat, r) in [(0, &r0), (1, &r1)] {
                assert!(same_but_slot(&orig[seat].get(g), &r.get(0)), "game {} seat {} call {}: the restored game differs from the original", g, seat, call);
            }
            compared += 1;
            restored[k].act(&[acts[g]]).unwrap();
        }
        env.act(&acts).unwrap();
        for (k, &g) in targets.iter().enumerate() {
            if !live[k] {
                continue;
            }
            let (x, y) = (env.results()[g], restored[k].results()[0]);
            assert_eq!(x.done, y.done, "game {} call {}: one of the two ended", g, call);
            if x.done {
                assert_eq!((x.winner, x.turns, x.truncated), (y.winner, y.turns, y.truncated), "game {}", g);
                live[k] = false;
                ended += 1;
            }
        }
        if !live.iter().any(|x| *x) {
            break;
        }
    }
    assert_eq!(targets.len(), 2, "a save with seat 1 pending played on");
    assert!(ended == 2 && compared > 10, "compared {} decisions, {} games ended", compared, ended);
    // a per-position save round trip is unchanged and carries no open views
    let mut pp = DoublesEnv::new(pool.clone(), cfg(4, 66));
    let mut out = vec![0u16; 4];
    for i in 0..5 {
        pp.builtin_actions("random", i, &mut out).unwrap();
        pp.act(&out).unwrap();
    }
    let save = pp.save(1);
    assert!(save.open_view(0).is_none());
    let mut q = DoublesEnv::new(pool, cfg(4, 66));
    q.restore(1, &save, None).unwrap();
    let (x, y) = (pp.slot(1), q.slot(1));
    assert!(x.open_views.is_none() && y.open_views.is_none());
    assert_eq!(format!("{:?}", (x.state, x.views, x.pending, x.chosen, x.decision, x.mask)), format!("{:?}", (y.state, y.views, y.pending, y.chosen, y.decision, y.mask)));
}

// ---------------------------------------------------------------------------------------------- scripted games

/// A per-seat game from given teams and picks, answered pair by pair.
struct Game {
    s: DSlot,
    pool: Arc<TeamPool>,
    cfg: DConfig,
    c: DCounters,
}

const PASS: u16 = 44;

fn mv(slot: u8, loc: i8) -> u16 {
    layout::move_action(slot, loc, false)
}

fn sw(slot: u16) -> u16 {
    40 + slot
}

impl Game {
    fn new(pool: Arc<TeamPool>, picks: [[u8; 4]; 2], seed: u64) -> Game {
        let cfg = cfg(1, seed);
        let mut c = DCounters::default();
        let teams = [pool.teams[0], pool.teams[1]];
        let s = {
            let mut cx = DCtx { cfg: &cfg, pool: &pool, c: &mut c };
            DSlot::seat_with(&mut cx, 0, teams, [0, 1], picks, seed, ["random", "random"]).unwrap()
        };
        Game { s, pool, cfg, c }
    }

    fn act(&mut self, p: u16) -> Option<DResult> {
        let seat = self.s.pending.seat as usize;
        let (l, r) = unpair(p);
        assert!(layout::pair_legal(&self.s.truth[seat], p), "seat {} pair {} / {} not legal: {:?}", seat, layout::describe(self.s.pending.kind, l), layout::describe(self.s.pending.kind, r), singles(&layout::pair_mask(&self.s.truth[seat]), 0));
        let mut cx = DCtx { cfg: &self.cfg, pool: &self.pool, c: &mut self.c };
        self.s.act_pair(&mut cx, p)
    }

    /// Answers the seats asked in this step (seat 0 with `a`, seat 1 with `b`); returns the step's rows.
    fn step(&mut self, a: (u16, u16), b: (u16, u16)) -> Vec<Row> {
        let mut todo = [Some(pair(a.0, a.1)), Some(pair(b.0, b.1))];
        loop {
            let seat = self.s.pending.seat as usize;
            let Some(p) = todo[seat].take() else { break };
            assert!(self.act(p).is_none(), "the game ended");
            if self.s.act_steps > 0 {
                break;
            }
        }
        self.s.act_rows.clone()
    }

    fn obs(&self, seat: usize) -> (DOpen, OpenEntries) {
        let mut o = DOpen::default();
        let e = self.s.observe_open(seat, &mut o);
        assert_eq!(check(o.view(), &e), Ok(()), "seat {}", seat);
        (o, e)
    }

    /// `first_turn` of roster index `i` of engine side `side`, from both seats' observations (they agree).
    fn first_turn(&self, side: usize, i: usize) -> f32 {
        let a = self.obs(side).0.rows[i][op::R_FIRST_TURN];
        let b = self.obs(1 - side).0.rows[6 + i][op::R_FIRST_TURN];
        assert_eq!(a, b, "the two seats differ on first_turn");
        a
    }

    fn protect_run(&self, side: usize, i: usize) -> f32 {
        let a = self.obs(side).0.rows[i][op::R_PROTECT_RUN];
        assert_eq!(a, self.obs(1 - side).0.rows[6 + i][op::R_PROTECT_RUN]);
        a
    }

    /// The engine slot of roster index `i` of `side`.
    fn slot_of(&self, side: usize, i: usize) -> usize {
        self.s.picks[side].unwrap().iter().position(|&x| x as usize == i).unwrap()
    }
}

fn cant(rows: &[Row], side: usize, slot: usize) -> Option<Fx> {
    rows.iter().find_map(|r| match *r {
        Row::Cant { p, why, .. } if p == (side as u8, slot as u8) => Some(why),
        _ => None,
    })
}

// ---------------------------------------------------------------------------------------------- Illusion

#[test]
fn illusion_is_its_own_row() {
    let b = vec![
        set("Zoroark", "", "Illusion", &["Night Daze", "Protect", "Flamethrower", "Sludge Bomb"]),
        set("Snorlax", "", "Thick Fat", &["Body Slam", "Protect", "Iron Defense", "Rest"]),
        set("Clefable", "", "Magic Guard", &["Moonblast", "Protect", "Calm Mind", "Flamethrower"]),
        set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
        set("Audino", "", "Healer", &["Body Slam", "Protect", "Iron Defense", "Calm Mind"]),
        set("Hippowdon", "", "Sand Stream", &["Earthquake", "Protect", "Rock Slide", "Iron Defense"]),
    ];
    let a = foes();
    let pool = built_pool(&[a, b], None);
    let mut g = Game::new(pool, [[0, 3, 1, 4], [0, 1, 2, 3]], 7);
    // seat 0 sees Zoroark (seat 1's roster 0) at their left; the normal view shows Toxapex (roster 3)
    let (o, _) = g.obs(0);
    assert_eq!(o.pos_rows[2], 6, "the open observation names the Illusion user");
    assert_eq!(o.rows[6][old::R_BROUGHT], 1.0, "brought from its entry");
    assert_eq!(o.rows[9][old::R_BROUGHT + 2], 1.0, "the one it imitates is not seen");
    let v = &g.s.views[0];
    assert_eq!(v.sides[1].mons[3].position, 0, "the normal view shows the disguise");
    assert_eq!(v.sides[1].mons[0].position, -1);
    let pm = layout::pair_mask(&g.s.truth[0]);
    let mut mask = [false; layout::N_ACTIONS];
    for a in singles(&pm, 0) {
        mask[a as usize] = true;
    }
    let per_pos = |s: &DSlot| {
        let mut x = DObs::default();
        observe_doubles_into(&s.views[0], &Decision { kind: DKind::Turn, pos: 0, mask: &mask, partner: None, forced: false }, None, x.out());
        x
    };
    assert_eq!(per_pos(&g.s).pos_rows[2], 9, "the per-position observation shows the disguise");
    // Zoroark moves: `last` names it in the open observation, the imitated row in the normal one
    let rows = g.step((mv(0, 1), mv(0, 1)), (mv(1, 0), mv(1, 0)));
    assert!(rows.iter().any(|r| matches!(*r, Row::Move { p, .. } if p == (1, 0))), "Zoroark moved");
    if g.s.state.sides[1].mons[0].illusion {
        let (o, _) = g.obs(0);
        assert_eq!(o.last[6][old::L_DID + 1], 1.0, "open: Zoroark's own row did a move");
        assert_eq!(o.last[9][old::L_DID], 1.0);
        let x = per_pos(&g.s);
        assert_eq!(x.last[9][old::L_DID + 1], 1.0, "normal: the imitated row did a move");
        assert_eq!(x.pos_rows[2], 9);
    } else {
        panic!("the disguise broke in the first turn");
    }
}

// ---------------------------------------------------------------------------------------------- first turn, protect run, context

fn passive() -> Vec<String> {
    vec![
        set("Corviknight", "", "Pressure", &["Iron Defense", "Protect", "Roost", "Brave Bird"]),
        set("Hippowdon", "", "Sand Force", &["Iron Defense", "Whirlwind", "Protect", "Earthquake"]),
        set("Kangaskhan", "", "Dancer", &["Iron Defense", "Protect", "Body Slam", "Swords Dance"]),
        set("Audino", "", "Healer", &["Iron Defense", "Protect", "Body Slam", "Calm Mind"]),
        set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
        set("Clefable", "", "Magic Guard", &["Moonblast", "Protect", "Calm Mind", "Flamethrower"]),
    ]
}

fn mine() -> Vec<String> {
    vec![
        set("Snorlax", "", "Thick Fat", &["Body Slam", "Protect", "Wide Guard", "Swords Dance"]),
        set("Clefable", "", "Magic Guard", &["Moonblast", "Protect", "Calm Mind", "Ally Switch"]),
        set("Audino", "", "Healer", &["Body Slam", "Protect", "Iron Defense", "Calm Mind"]),
        set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
        set("Hippowdon", "", "Sand Stream", &["Earthquake", "Protect", "Rock Slide", "Iron Defense"]),
        set("Corviknight", "", "Pressure", &["Brave Bird", "Protect", "Iron Defense", "Body Press"]),
    ]
}

#[test]
fn first_turn_fake_out_flinch_and_sleep() {
    let b = vec![
        set("Weavile", "", "Pressure", &["Fake Out", "Protect", "Ice Shard", "Swords Dance"]),
        set("Whimsicott", "", "Infiltrator", &["Spore", "Protect", "Moonblast", "Tailwind"]),
        set("Corviknight", "", "Pressure", &["Iron Defense", "Protect", "Roost", "Brave Bird"]),
        set("Audino", "", "Healer", &["Iron Defense", "Protect", "Body Slam", "Calm Mind"]),
        set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
        set("Hippowdon", "", "Sand Stream", &["Earthquake", "Protect", "Rock Slide", "Iron Defense"]),
    ];
    let pool = built_pool(&[mine(), b], None);
    let mut g = Game::new(pool, [[0, 1, 2, 3], [0, 1, 2, 3]], 11);
    for (side, i) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        assert_eq!(g.first_turn(side, i), 1.0, "turn 1: side {} roster {}", side, i);
    }
    // Fake Out flinches Snorlax, Spore puts Clefable to sleep before either moves
    let rows = g.step((mv(0, 1), mv(0, 1)), (mv(0, 1), mv(0, 2)));
    let flinch = cant(&rows, 0, 0).expect("Snorlax could not move");
    let sleep = cant(&rows, 0, 1).expect("Clefable could not move");
    eprintln!("stopped by {:?} and {:?}", flinch, sleep);
    assert_eq!(g.first_turn(0, 0), 0.0, "a try stopped by flinch counts");
    assert_eq!(g.first_turn(0, 1), 0.0, "a try stopped by sleep counts");
    assert_eq!(g.first_turn(1, 0), 0.0, "Fake Out used");
}

/// Armor Tail, Queenly Majesty and Dazzling protect the holder's partner from a foe's priority move: the
/// damage columns and `best_hit` are 0 there, from both seats, as the engine plays it.
#[test]
fn a_priority_move_at_the_partner_of_armor_tail_deals_nothing() {
    for (holder, ab) in [("Farigiraf", "Armor Tail"), ("Tsareena", "Queenly Majesty"), ("Audino", "Dazzling")] {
        let a = vec![
            set("Basculegion", "", "Adaptability", &["Aqua Jet", "Protect", "Swords Dance", "Rest"]),
            set("Excadrill", "", "Mold Breaker", &["First Impression", "Protect", "Swords Dance", "Rest"]),
            set("Scizor", "", "Technician", &["Bullet Punch", "Protect", "Swords Dance", "Roost"]),
            set("Audino", "", "Healer", &["Body Slam", "Protect", "Iron Defense", "Calm Mind"]),
            set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
            set("Corviknight", "", "Pressure", &["Brave Bird", "Protect", "Iron Defense", "Body Press"]),
        ];
        let b = vec![
            set(holder, "", ab, &["Iron Defense", "Protect", "Rest", "Calm Mind"]),
            set("Camerupt", "", "Solid Rock", &["Iron Defense", "Protect", "Rest", "Earthquake"]),
            set("Snorlax", "", "Thick Fat", &["Iron Defense", "Protect", "Rest", "Body Slam"]),
            set("Clefable", "", "Magic Guard", &["Moonblast", "Protect", "Calm Mind", "Flamethrower"]),
            set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
            set("Hippowdon", "", "Sand Force", &["Earthquake", "Protect", "Rock Slide", "Iron Defense"]),
        ];
        let mut g = Game::new(built_pool(&[a, b], None), [[0, 1, 2, 3], [0, 1, 2, 3]], 21);
        let dmg = |o: &DOpen, pos: usize, act: u16, foe: usize| (o.actions[pos][act as usize][old::A_DMG + foe], o.actions[pos][act as usize][old::A_DMG_MAX + foe]);
        let (o, _) = g.obs(0);
        assert_eq!(dmg(&o, 0, mv(0, 1), 0), (0.0, 0.0), "{}: Aqua Jet into the holder", ab);
        assert_eq!(dmg(&o, 0, mv(0, 2), 1), (0.0, 0.0), "{}: Aqua Jet into its partner", ab);
        assert!(dmg(&o, 1, mv(0, 2), 1).0 > 0.0, "{}: a Mold Breaker's priority move lands", ab);
        assert_eq!(o.positions[0][old::P_BEST..old::P_BEST + 4], [0.0; 4], "{}: best_hit", ab);
        assert!(o.positions[1][old::P_BEST + 1] > 0.0);
        // Bullet Punch from the bench
        assert_eq!(o.actions[0][sw(2) as usize][old::A_SW_OUT + 1], 0.0, "{}: the switch columns", ab);
        // the other seat: the same hits, and Snorlax coming in beside the holder or in its place
        let (o, _) = g.obs(1);
        assert_eq!(o.positions[2][old::P_BEST..old::P_BEST + 4], [0.0; 4], "{}: best_hit of the foe", ab);
        assert_eq!(o.actions[1][sw(2) as usize][old::A_SW_IN], 0.0, "{}: Snorlax beside the holder", ab);
        assert!(o.actions[0][sw(2) as usize][old::A_SW_IN] > 0.0, "{}: Snorlax in the holder's place", ab);
        // the engine: Aqua Jet into the partner is stopped, the Mold Breaker's move is not
        let rows = g.step((mv(0, 2), mv(0, 2)), (mv(0, 0), mv(0, 0)));
        assert!(rows.iter().any(|r| matches!(*r, Row::Cant { why: Fx::Ability(x), .. } if x.data().name == ab)), "{}: {:?}", ab, rows);
        assert!(g.s.state.sides[1].mons[1].hp < g.s.state.sides[1].mons[1].maxhp, "{}: First Impression landed", ab);
        // the holder leaves: the same move now counts, and lands
        g.step((mv(2, 0), mv(2, 0)), (sw(2), mv(0, 0)));
        let (o, _) = g.obs(0);
        assert!(dmg(&o, 0, mv(0, 2), 1).0 > 0.0, "{}: the holder gone", ab);
        assert!(o.positions[0][old::P_BEST + 1] > 0.0);
        assert!(o.actions[0][sw(2) as usize][old::A_SW_OUT + 1] > 0.0);
        let before = g.s.state.sides[1].mons[1].hp;
        g.step((mv(0, 2), mv(2, 0)), (mv(0, 0), mv(0, 0)));
        assert!(g.s.state.sides[1].mons[1].hp < before, "{}: Aqua Jet landed", ab);
    }
}

#[test]
fn first_turn_switches_drag_ally_switch_dancer() {
    let pool = built_pool(&[mine(), passive()], None);
    let mut g = Game::new(pool.clone(), [[0, 1, 2, 3], [0, 1, 2, 3]], 12);
    let idle = (mv(0, 0), mv(0, 0));
    g.step((mv(0, 1), mv(2, 0)), idle);
    assert_eq!(g.first_turn(0, 0), 0.0);
    g.step((sw(2), mv(2, 0)), idle);
    assert_eq!(g.first_turn(0, 0), 0.0, "off the field");
    assert_eq!(g.first_turn(0, 2), 1.0, "switched in");
    g.step((mv(0, 1), mv(2, 0)), idle);
    assert_eq!(g.first_turn(0, 2), 0.0);
    g.step((sw(0), mv(2, 0)), idle);
    assert_eq!(g.first_turn(0, 0), 1.0, "after a switch out and in");
    // Whirlwind on Clefable drags in Audino (who has moved before) or Toxapex
    let rows = g.step((mv(0, 1), mv(2, 0)), (mv(0, 0), mv(1, 2)));
    assert!(rows.iter().any(|r| matches!(*r, Row::Enter { p, forced: true } if p.0 == 0)), "a Pokémon dragged in");
    let at = g.s.state.sides[0].slot_at(1).unwrap();
    let i = g.s.picks[0].unwrap()[at] as usize;
    assert!(i == 2 || i == 3);
    assert_eq!(g.first_turn(0, i), 1.0, "after a drag in");

    // Ally Switch: the partner that came in this turn keeps first_turn
    let mut g = Game::new(pool.clone(), [[0, 1, 2, 3], [0, 1, 2, 3]], 13);
    g.step((sw(3), mv(3, 0)), idle);
    // the switch goes first, then Ally Switch moves the newcomer to the right
    assert!(g.s.state.sides[0].slot_at(1) == Some(g.slot_of(0, 3)), "Toxapex at the right after Ally Switch");
    assert_eq!(g.first_turn(0, 3), 1.0, "Ally Switch does not change it");
    assert_eq!(g.first_turn(0, 1), 0.0, "Ally Switch tried");

    // Dancer: a Pokémon that came in and copies a dance has tried a move
    let mut g = Game::new(pool, [[0, 1, 2, 3], [0, 1, 2, 3]], 14);
    let rows = g.step((mv(3, 0), mv(2, 0)), (mv(0, 0), sw(2)));
    let k = g.slot_of(1, 2) as u8;
    let copied = rows.iter().any(|r| matches!(*r, Row::Move { p, mv, .. } if p == (1, k) && mv == moves::SWORDSDANCE));
    assert!(copied, "Kangaskhan danced: {:?}", rows);
    assert_eq!(g.first_turn(1, 2), 0.0, "a Dancer copy counts as a try");
}

#[test]
fn protect_run() {
    let pool = built_pool(&[mine(), passive()], None);
    let idle = (mv(0, 0), mv(0, 0));
    let mut outcomes = [0u32; 2];
    for seed in 0..64u64 {
        let mut g = Game::new(pool.clone(), [[0, 1, 2, 3], [0, 1, 2, 3]], 100 + seed);
        // Protect used and not failed
        let protected = |rows: &[Row]| {
            rows.iter().any(|r| matches!(*r, Row::Move { p, mv, .. } if p == (0, 0) && mv == moves::PROTECT))
                && !rows.iter().any(|r| matches!(*r, Row::Fail { p: Some(p), .. } if p == (0, 0)))
        };
        let rows = g.step((mv(1, 0), mv(2, 0)), idle);
        assert!(protected(&rows), "{:?}", rows);
        assert_eq!(g.protect_run(0, 0), 1.0 / 3.0, "Protect once");
        let rows = g.step((mv(1, 0), mv(2, 0)), idle);
        if protected(&rows) {
            assert_eq!(g.protect_run(0, 0), 2.0 / 3.0, "Protect twice");
            outcomes[0] += 1;
        } else {
            assert_eq!(g.protect_run(0, 0), 0.0, "a failed Protect");
            outcomes[1] += 1;
        }
        g.step((mv(3, 0), mv(2, 0)), idle);
        assert_eq!(g.protect_run(0, 0), 0.0, "a turn without it");
        let rows = g.step((mv(2, 0), mv(2, 0)), idle);
        let used = rows.iter().any(|r| matches!(*r, Row::Move { p, mv, .. } if p == (0, 0) && mv == moves::WIDEGUARD));
        assert!(used && !rows.iter().any(|r| matches!(*r, Row::Fail { p: Some(p), .. } if p == (0, 0))), "Wide Guard: {:?}", rows);
        assert_eq!(g.protect_run(0, 0), 1.0 / 3.0, "Wide Guard counts");
        if outcomes.iter().all(|&x| x > 0) {
            break;
        }
    }
    assert!(outcomes.iter().all(|&x| x > 0), "{:?}", outcomes);
}

fn context(g: &Game) -> [f32; 3] {
    let (o, e) = g.obs(g.s.pending.seat as usize);
    assert_eq!(e.pending, 1);
    o.context
}

#[test]
fn context_of_replaces() {
    let pivots = vec![
        set("Scizor", "", "Technician", &["U-turn", "Protect", "Bullet Punch", "Swords Dance"]),
        set("Snorlax", "", "Thick Fat", &["U-turn", "Protect", "Body Slam", "Memento"]),
        set("Audino", "", "Healer", &["Body Slam", "Protect", "Iron Defense", "Calm Mind"]),
        set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
        set("Clefable", "Eject Button", "Magic Guard", &["Moonblast", "Protect", "Calm Mind", "Memento"]),
        set("Corviknight", "", "Pressure", &["Brave Bird", "Protect", "Iron Defense", "Body Press"]),
    ];
    let pool = built_pool(&[pivots, passive()], None);
    let idle = (mv(0, 0), mv(0, 0));
    // a pivot early in the turn: the rest of the turn is still to be played
    let mut g = Game::new(pool.clone(), [[0, 1, 2, 3], [0, 1, 2, 3]], 21);
    g.step((mv(0, 2), mv(2, 1)), idle);
    assert_eq!((g.s.pending.seat, g.s.pending.kind), (0, DKind::Replace));
    assert_eq!(context(&g), [0.0, 0.0, 1.0], "U-turn by the fastest");
    // a pivot as the last action of the turn: the turn's end is still queued, so in the middle
    let mut g = Game::new(pool.clone(), [[1, 0, 2, 3], [0, 1, 2, 3]], 22);
    g.step((mv(0, 2), mv(2, 1)), idle);
    assert_eq!((g.s.pending.seat, g.s.pending.kind), (0, DKind::Replace));
    assert!(residual_queued(&g.s.state));
    assert_eq!(context(&g), [0.0, 0.0, 1.0], "U-turn by the slowest");
    // Eject Button
    let mut g = Game::new(pool.clone(), [[0, 4, 2, 3], [0, 1, 2, 3]], 23);
    g.step((mv(3, 0), mv(2, 0)), (mv(3, 2), mv(0, 0)));
    assert_eq!((g.s.pending.seat, g.s.pending.kind), (0, DKind::Replace), "Eject Button");
    assert_eq!(context(&g), [0.0, 0.0, 1.0], "Eject Button");
    // a faint (Memento) is replaced at the end of the turn
    let mut g = Game::new(pool, [[0, 1, 2, 3], [0, 1, 2, 3]], 24);
    g.step((mv(3, 0), mv(3, 1)), idle);
    assert_eq!((g.s.pending.seat, g.s.pending.kind), (0, DKind::Replace), "the Memento user replaced");
    assert!(!residual_queued(&g.s.state));
    assert_eq!(context(&g), [0.0, 1.0, 0.0], "a faint, replaced at the end of the turn");
}

#[test]
fn a_replace_forced_by_an_end_of_turn_entry_is_filled() {
    // Memento faints Snorlax; its end-of-turn replacement, Charizard at 1 HP, faints on Stealth Rock. With four
    // brought only Toxapex is left, so the second replace has one choice: it is filled, never asked.
    let a = vec![
        set("Snorlax", "", "Thick Fat", &["Memento", "Protect", "Body Slam", "Iron Defense"]),
        set("Audino", "", "Healer", &["Iron Defense", "Protect", "Body Slam", "Calm Mind"]),
        set("Charizard", "", "Blaze", &["Flamethrower", "Protect", "Air Slash", "Dragon Pulse"]),
        set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
        set("Corviknight", "", "Pressure", &["Brave Bird", "Protect", "Iron Defense", "Body Press"]),
        set("Clefable", "", "Magic Guard", &["Moonblast", "Protect", "Calm Mind", "Flamethrower"]),
    ];
    let b = vec![
        set("Hippowdon", "", "Sand Force", &["Stealth Rock", "Protect", "Iron Defense", "Earthquake"]),
        set("Corviknight", "", "Pressure", &["Iron Defense", "Protect", "Roost", "Brave Bird"]),
        set("Audino", "", "Healer", &["Iron Defense", "Protect", "Body Slam", "Calm Mind"]),
        set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
        set("Clefable", "", "Magic Guard", &["Moonblast", "Protect", "Calm Mind", "Flamethrower"]),
        set("Snorlax", "", "Thick Fat", &["Body Slam", "Protect", "Iron Defense", "Rest"]),
    ];
    let pool = built_pool(&[a, b], None);
    let mut g = Game::new(pool, [[0, 1, 2, 3], [0, 1, 2, 3]], 25);
    g.step((mv(0, 1), mv(0, 0)), (mv(0, 0), mv(0, 0)));
    assert_eq!((g.s.pending.seat, g.s.pending.kind), (0, DKind::Replace), "the Memento user replaced");
    assert!(!residual_queued(&g.s.state));
    assert_eq!(context(&g), [0.0, 1.0, 0.0], "a faint, replaced at the end of the turn");
    let turn = g.s.state.turn;
    let charizard = g.slot_of(0, 2) as u8;
    g.s.state.sides[0].mons[charizard as usize].hp = 1;
    let rows = g.step((sw(2), PASS), (PASS, PASS));
    assert!(rows.iter().any(|r| matches!(*r, Row::Enter { p, .. } if p == (0, charizard))), "Charizard came in: {:?}", rows);
    assert!(g.s.state.sides[0].mons[charizard as usize].fainted, "Charizard fainted on entry: {:?}", rows);
    let toxapex = g.slot_of(0, 3) as u8;
    assert!(rows.iter().any(|r| matches!(*r, Row::Enter { p, .. } if p == (0, toxapex))), "the last member filled in: {:?}", rows);
    assert_eq!(g.s.state.turn, turn + 1, "{:?}", rows);
    assert_eq!((g.s.pending.seat, g.s.pending.kind), (0, DKind::Turn), "the next decision is the next turn");
    assert_eq!(context(&g), [1.0, 0.0, 0.0]);
}

#[test]
fn a_replace_forced_by_an_end_of_turn_entry_is_asked() {
    // Sand takes Golisopod below half at the end of the turn: Emergency Exit, with two on the bench. The other
    // Golisopod comes in, Stealth Rock takes it below half: Emergency Exit again, with two to choose from.
    let a = vec![
        set("Golisopod", "", "Emergency Exit", &["Liquidation", "Protect", "First Impression", "Leech Life"]),
        set("Snorlax", "", "Thick Fat", &["Iron Defense", "Protect", "Body Slam", "Rest"]),
        set("Golisopod", "", "Emergency Exit", &["Liquidation", "Protect", "First Impression", "Leech Life"]),
        set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
        set("Corviknight", "", "Pressure", &["Brave Bird", "Protect", "Iron Defense", "Body Press"]),
        set("Clefable", "", "Magic Guard", &["Moonblast", "Protect", "Calm Mind", "Flamethrower"]),
    ];
    let b = vec![
        set("Hippowdon", "", "Sand Stream", &["Stealth Rock", "Protect", "Iron Defense", "Earthquake"]),
        set("Corviknight", "", "Pressure", &["Iron Defense", "Protect", "Roost", "Brave Bird"]),
        set("Audino", "", "Healer", &["Iron Defense", "Protect", "Body Slam", "Calm Mind"]),
        set("Toxapex", "", "Regenerator", &["Protect", "Sludge Bomb", "Iron Defense", "Surf"]),
        set("Clefable", "", "Magic Guard", &["Moonblast", "Protect", "Calm Mind", "Flamethrower"]),
        set("Snorlax", "", "Thick Fat", &["Body Slam", "Protect", "Iron Defense", "Rest"]),
    ];
    let pool = built_pool(&[a, b], None);
    let mut g = Game::new(pool, [[0, 1, 2, 3], [0, 1, 2, 3]], 27);
    let (first, second) = (g.slot_of(0, 0), g.slot_of(0, 2));
    for k in [first, second] {
        let m = &mut g.s.state.sides[0].mons[k];
        m.hp = m.maxhp / 2 + 1;
    }
    let turn = g.s.state.turn;
    let rows = g.step((mv(1, 0), mv(0, 0)), (mv(0, 0), mv(0, 0)));
    assert!(g.s.state.sides[0].conds().iter().any(|c| c.id == conds::STEALTHROCK), "Stealth Rock set: {:?}", rows);
    assert_eq!(g.s.state.turn, turn, "the turn's end: {:?}", rows);
    assert_eq!((g.s.pending.seat, g.s.pending.kind), (0, DKind::Replace), "Emergency Exit at the end of the turn: {:?}", rows);
    assert!(!residual_queued(&g.s.state));
    assert_eq!(context(&g), [0.0, 1.0, 0.0], "the turn is over");
    assert_eq!(singles(&layout::pair_mask(&g.s.truth[0]), 0), vec![sw(2), sw(3)]);
    let rows = g.step((sw(2), PASS), (PASS, PASS));
    assert!(rows.iter().any(|r| matches!(*r, Row::Enter { p, .. } if p == (0, second as u8))), "Golisopod came in: {:?}", rows);
    assert_eq!(g.s.state.turn, turn, "still the same turn's end: {:?}", rows);
    assert_eq!((g.s.pending.seat, g.s.pending.kind), (0, DKind::Replace), "a second replace, asked: {:?}", rows);
    assert!(!residual_queued(&g.s.state));
    assert_eq!(context(&g), [0.0, 1.0, 0.0], "the turn is over");
    assert_eq!(singles(&layout::pair_mask(&g.s.truth[0]), 0), vec![sw(0), sw(3)], "two to choose from");
    let (o, e) = g.obs(0);
    let bad = truth(&g.s, 0, &o, &e, &mut [0; 2]);
    assert!(bad.is_empty(), "{:?}", bad);
    g.step((sw(3), PASS), (PASS, PASS));
    assert_eq!((g.s.pending.kind, context(&g)), (DKind::Turn, [1.0, 0.0, 0.0]), "the next turn");
}

#[test]
fn no_replace_before_turn_one() {
    // leads built to provoke a switch at the start: Intimidate against Emergency Exit, Wimp Out, Eject
    // Button and Red Card holders. The engine has no start effect that switches a lead out.
    let intimidate = vec![
        set("Gyarados", "Eject Button", "Intimidate", &["Waterfall", "Protect", "Dragon Dance", "Ice Fang"]),
        set("Arcanine", "Red Card", "Intimidate", &["Flare Blitz", "Protect", "Extreme Speed", "Crunch"]),
        set("Incineroar", "Eject Button", "Intimidate", &["Flare Blitz", "Protect", "Darkest Lariat", "U-turn"]),
        set("Salamence", "Red Card", "Intimidate", &["Dragon Claw", "Protect", "Fly", "Rock Slide"]),
        set("Scrafty", "Eject Button", "Intimidate", &["Close Combat", "Protect", "Fake Out", "Rock Slide"]),
        set("Krookodile", "Red Card", "Intimidate", &["Crunch", "Protect", "Earthquake", "Rock Slide"]),
    ];
    let exit = vec![
        set("Golisopod", "Eject Button", "Emergency Exit", &["Liquidation", "Protect", "First Impression", "Leech Life"]),
        set("Golisopod", "Red Card", "Wimp Out", &["Liquidation", "Protect", "First Impression", "Leech Life"]),
        set("Golisopod", "Red Card", "Emergency Exit", &["Liquidation", "Protect", "First Impression", "Leech Life"]),
        set("Golisopod", "Eject Button", "Wimp Out", &["Liquidation", "Protect", "First Impression", "Leech Life"]),
        set("Gyarados", "Eject Button", "Intimidate", &["Waterfall", "Protect", "Dragon Dance", "Ice Fang"]),
        set("Incineroar", "Red Card", "Intimidate", &["Flare Blitz", "Protect", "Darkest Lariat", "U-turn"]),
    ];
    let pool = built_pool(&[intimidate.clone(), exit.clone(), exit, intimidate], None);
    let games = 64;
    let mut env = seat_env(pool, games, 26, 8);
    let (mut decisions, mut turn0, mut provoked) = (0u64, 0u64, 0u64);
    let mut episode = vec![u64::MAX; games];
    for call in 0..4000u64 {
        if env.counters.games >= 200 {
            break;
        }
        for g in 0..games {
            let s = env.slot(g);
            decisions += 1;
            turn0 += (s.state.turn == 0 || s.open_views.as_ref().unwrap()[0].turn == 0) as u64;
            if episode[g] != s.episode {
                // a game's first decision: leads that Intimidate lowered and that hold a switch trigger
                episode[g] = s.episode;
                for side in 0..2 {
                    for p in 0..2 {
                        let Some(k) = s.state.sides[side].slot_at(p) else { continue };
                        let m = &s.state.sides[side].mons[k];
                        let trigger = [items::EJECTBUTTON, items::REDCARD].contains(&m.item) || [abilities::EMERGENCYEXIT, abilities::WIMPOUT].contains(&m.ability);
                        provoked += (m.boosts[0] < 0 && trigger) as u64;
                    }
                }
            }
        }
        let acts = random_pairs(&env, 26, call);
        env.act(&acts).unwrap();
    }
    eprintln!("{} games, {} decisions, {} at turn 0, {} not asked, {} leads with a switch trigger lowered by Intimidate", env.counters.games, decisions, turn0, env.counters.unasked, provoked);
    assert!(env.counters.games >= 200, "{} games", env.counters.games);
    assert!(provoked >= env.counters.games, "Intimidate reached the trigger holders {} times", provoked);
    assert_eq!(turn0, 0, "a replace before turn 1");
}

// ---------------------------------------------------------------------------------------------- nothing to decide

#[derive(Default, Debug)]
struct Cases {
    recharge: u32,
    struggle_switch: u32,
    struggle_switch_rows: u32,
    struggle_switch_rows_nonzero: u32,
    struggle_alone: u32,
    locked_outside: u32,
    locked_none: u32,
    locked_left: u32,
    locked_right: u32,
    commanding: u32,
    fainted: u32,
    not_asked: u32,
    empty: u32,
}

/// Each own position with nothing to decide against the interface table.
fn nothing_to_decide(s: &DSlot, seat: usize, o: &DOpen, k: &mut Cases) -> Vec<String> {
    let mut bad = Vec::new();
    let st = &s.state;
    let pm = pm_of(o);
    let t = &s.truth[seat];
    let zero = |p: usize, a: usize| o.actions[p][a].iter().all(|&x| x == 0.0) && o.action_ids[p][a] == 0;
    let only = |p: usize, want: &[u16]| singles(&pm, p) == want;
    for p in 0..2 {
        let deciding = matches!(t.kind, Kind::Turn | Kind::Replace);
        let Some(slot) = st.sides[seat].slot_at(p) else {
            if deciding && !(only(p, &[PASS]) && zero(p, 44)) {
                bad.push(format!("position {} empty", p));
            }
            k.empty += deciding as u32;
            continue;
        };
        let m = &st.sides[seat].mons[slot];
        if !deciding {
            continue;
        }
        if m.fainted && !m.switch_flag {
            k.fainted += 1;
            if !(only(p, &[PASS]) && zero(p, 44)) {
                bad.push(format!("position {} fainted: {:?}", p, singles(&pm, p)));
            }
        } else if st.sides[seat].pos[p].has_vol(conds::COMMANDING) {
            k.commanding += 1;
            if !(only(p, &[PASS]) && zero(p, 44)) {
                bad.push(format!("position {} commanding", p));
            }
        } else if t.kind == Kind::Replace && !m.switch_flag {
            k.not_asked += 1;
            if !(only(p, &[PASS]) && zero(p, 44)) {
                bad.push(format!("position {} not asked in a replace", p));
            }
        } else if t.kind == Kind::Turn {
            let po = &t.pos[p];
            let locked = st.locked_move((seat, slot));
            if locked == Some(MoveId::NONE) {
                k.recharge += 1;
                if !(only(p, &[2]) && zero(p, 2)) {
                    bad.push(format!("position {} recharging: {:?}", p, singles(&pm, p)));
                }
            } else if po.struggle {
                let sws: Vec<u16> = singles(&pm, p).into_iter().filter(|&a| a >= 40).collect();
                if sws.is_empty() {
                    k.struggle_alone += 1;
                } else {
                    k.struggle_switch += 1;
                }
                if !singles(&pm, p).contains(&2) || !zero(p, 2) {
                    bad.push(format!("position {} Struggle: action 2 not a zero row", p));
                }
                // its switch rows are filled as those of a position that is not forced
                let ov = &s.open_views.as_ref().unwrap()[seat];
                for a in sws {
                    let mut mask = [false; layout::N_ACTIONS];
                    mask[a as usize] = true;
                    let mut x = DObs::default();
                    observe_doubles_into(ov, &Decision { kind: DKind::Turn, pos: p as u8, mask: &mask, partner: None, forced: false }, None, x.out());
                    if o.actions[p][a as usize] != x.actions[a as usize] {
                        bad.push(format!("position {} Struggle: switch {} row {:?}, want {:?}", p, a, &o.actions[p][a as usize][old::A_SW_OUT..], &x.actions[a as usize][old::A_SW_OUT..]));
                    }
                    k.struggle_switch_rows += 1;
                    k.struggle_switch_rows_nonzero += o.actions[p][a as usize].iter().any(|&y| y != 0.0) as u32;
                }
            } else if let Some(mvid) = locked.filter(|m| !m.is_none()) {
                let Some(i) = m.moves().iter().position(|ms| ms.id == mvid) else {
                    // a lock outside its slots: legitimate only as the engine's forced move (action 2, zero row)
                    if po.forced == Some(mvid.id()) && only(p, &[2]) && zero(p, 2) {
                        k.locked_outside += 1;
                    } else {
                        bad.push(format!("position {} locked into {} outside its slots: forced {:?}, singles {:?}", p, mvid.id(), po.forced, singles(&pm, p)));
                    }
                    continue;
                };
                let a = mv(i as u8, 0) as usize;
                if !only(p, &[a as u16]) {
                    bad.push(format!("position {} locked: {:?}", p, singles(&pm, p)));
                    continue;
                }
                if o.action_ids[p][a] != mvid.0 as i32 {
                    bad.push(format!("position {} locked: id {}", p, o.action_ids[p][a]));
                }
                // the target the engine keeps, from its lock record: a two-turn move's volatile, else the last
                // target location; none for a move that takes no chosen target
                let two = st.sides[seat].pos[p].vol(conds::TWOTURNMOVE).map(|v| v.data).filter(|&l| l != 0);
                let rec = two.unwrap_or(m.last_move_tloc);
                let kept = if chooses_target(mvid.data().target) && (-2..=2).contains(&rec) { rec } else { 0 };
                let in_view = s.open_views.as_ref().unwrap()[seat].sides[0].mons[s.picks[seat].unwrap()[slot] as usize].kept_loc;
                if in_view != kept {
                    bad.push(format!("position {} locked into {}: the view keeps {}, the engine {}", p, mvid.id(), in_view, kept));
                }
                let row = &o.actions[p][a];
                let dmg = &row[old::A_DMG..old::A_DMG + 3];
                match kept {
                    0 => {
                        k.locked_none += 1;
                        if row[old::A_AIM + 3] != 1.0 {
                            bad.push(format!("position {} locked, no target: aim {:?}", p, &row[old::A_AIM..old::A_AIM + 4]));
                        }
                    }
                    1 | 2 => {
                        let j = (kept - 1) as usize;
                        let foe_here = st.sides[1 - seat].slot_at(j).map_or(false, |x| !st.sides[1 - seat].mons[x].fainted);
                        if row[old::A_AIM] != 1.0 {
                            bad.push(format!("position {} locked at {}: aim {:?}", p, kept, &row[old::A_AIM..old::A_AIM + 4]));
                        }
                        if foe_here {
                            if dmg[1 - j] != 0.0 || dmg[2] != 0.0 {
                                bad.push(format!("position {} locked at {}: damage {:?}", p, kept, dmg));
                            }
                            if kept == 1 {
                                k.locked_left += 1;
                            } else {
                                k.locked_right += 1;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    bad
}

#[test]
fn positions_with_nothing_to_decide() {
    let mut k = Cases::default();
    for (n, pool) in [lock_pool(), struggle_pool(), commander_pool(), pivot_pool(), shipped()].into_iter().enumerate() {
        let games = 64;
        let mut env = seat_env(pool, games, 70 + n as u64, 8);
        for call in 0..400u64 {
            let obs = both(&env, None);
            for g in 0..games {
                for seat in 0..2 {
                    let (o, _) = obs[seat].get(g);
                    let bad = nothing_to_decide(env.slot(g), seat, &o, &mut k);
                    assert!(bad.is_empty(), "pool {} game {} seat {} call {}: {:?}", n, g, seat, call, bad);
                }
            }
            let acts = random_pairs(&env, 70 + n as u64, call);
            env.act(&acts).unwrap();
        }
    }
    eprintln!("{:?}", k);
    assert!(k.recharge > 0 && k.struggle_switch > 0 && k.struggle_alone > 0 && k.locked_none > 0 && k.locked_left > 0 && k.locked_right > 0, "{:?}", k);
    assert!(k.commanding > 0 && k.fainted > 0 && k.not_asked > 0, "{:?}", k);
    assert!(k.struggle_switch_rows_nonzero > 0, "switch rows beside Struggle hold values: {:?}", k);
    // no move of these pools calls another, so no lock outside the slots
    assert_eq!(k.locked_outside, 0, "{:?}", k);
}

// ---------------------------------------------------------------------------------------------- restarts, stuck and ended games, no change

#[test]
fn a_game_that_restarts_inside_act() {
    let games = 32;
    let mut env = seat_env(shipped(), games, 80, 4);
    let mut restarts = 0;
    for call in 0..400u64 {
        let before: Vec<u64> = (0..games).map(|g| env.slot(g).episode).collect();
        let acts = random_pairs(&env, 80, call);
        env.act(&acts).unwrap();
        let mut out = DOpenBufs::new(games);
        env.observe_open(None, out.batch(), None).unwrap();
        for g in 0..games {
            let r = env.results()[g];
            if !r.done {
                continue;
            }
            restarts += 1;
            let (o, e) = out.get(g);
            assert_eq!(r.episode, before[g], "results() names the old episode");
            assert!(e.episode > r.episode, "the next episode");
            assert_eq!(e.decision, 0);
            assert_eq!(check(o.view(), &e), Ok(()));
            let s = env.slot(g);
            let ov = s.open_views.as_ref().unwrap();
            for seat in 0..2 {
                assert!(ov[seat].open);
                for i in 0..6 {
                    assert_eq!(ov[seat].sides[0].mons[i].species, s.rosters[seat][i].species, "fresh open views");
                    assert_eq!(ov[seat].sides[1].mons[i].species, s.rosters[1 - seat][i].species);
                }
            }
            for r in 0..12 {
                if e.turn <= 1 {
                    // the leads came in by their side's choice; no move yet
                    assert_eq!(o.last[r][old::L_DID + 1] + o.last[r][old::L_DID + 3], 0.0, "nothing done yet in the new game");
                }
            }
        }
    }
    assert!(restarts > 20, "{}", restarts);
}

#[test]
fn stuck_slots_and_bad_arguments_are_refused() {
    // a per-position environment, a bad seat, wrong lengths (the first wrong array named)
    let pp = DoublesEnv::new(shipped(), cfg(2, 1));
    assert!(pp.observe_open(None, DOpenBufs::new(2).batch(), None).unwrap_err().contains("per_seat=True"));
    let env = seat_env(shipped(), 2, 91, 1);
    assert!(env.observe_open(Some(2), DOpenBufs::new(2).batch(), None).unwrap_err().contains("seat 2"));
    let mut short = DOpenBufs::new(2);
    short.rows.pop();
    assert!(env.observe_open(None, short.batch(), None).unwrap_err().contains("rows"));
    let mut short = DOpenBufs::new(2);
    short.turn.pop();
    short.has_decision.pop();
    let e = env.observe_open(None, short.batch(), None).unwrap_err();
    assert!(e.contains("turn has 1 entries, need 2"), "{}", e);
    let mut short = DOpenBufs::new(2);
    short.kind.push(0);
    let e = env.observe_open(None, short.batch(), None).unwrap_err();
    assert!(e.contains("kind has 3 entries, need 2"), "{}", e);
    // a stuck slot: one team with choices among many without
    let none = || six(|_| set("Garchomp", "", "Arena Trap", &["Iron Defense"]));
    let mut teams = vec![none(); 100];
    teams.push(foes());
    let pool = built_pool(&teams, None);
    let mut stuck = false;
    'seeds: for seed in 0..40u64 {
        let Ok(mut env) = DoublesEnv::new_per_seat(pool.clone(), DConfig { games: 1, seed, max_steps: 2, stop_on_unimplemented: true }, ["random", "random"]) else { continue };
        for call in 0..2000u64 {
            let acts = random_pairs(&env, seed, call);
            if env.act(&acts).is_err() {
                let e = env.observe_open(None, DOpenBufs::new(1).batch(), None).unwrap_err();
                assert!(e.contains("game 0") && e.contains("stuck"), "{}", e);
                stuck = true;
                break 'seeds;
            }
        }
    }
    assert!(stuck, "no slot got stuck");
}

/// Plays kept games (`keep_end`) until some have ended; returns the environment.
fn kept_until_some_end(games: usize, seed: u64) -> DoublesEnv {
    let mut env = seat_env(shipped(), games, seed, 4);
    env.set_keep_end(true);
    for call in 0..2000u64 {
        let acts = random_pairs(&env, seed, call);
        env.act(&acts).unwrap();
        if (0..games).any(|g| env.results()[g].done) {
            return env;
        }
    }
    panic!("no game ended");
}

#[test]
fn ended_games_give_kind_255_and_zeros() {
    let (mut ended, mut live) = (0u32, 0u32);
    for seed in 0..4u64 {
        let games = 64;
        let env = kept_until_some_end(games, 100 + seed);
        for seat in [None, Some(0), Some(1)] {
            let mut pool_out = DOpenBufs::new(games);
            env.observe_open(seat, pool_out.batch(), None).unwrap();
            let mut one = DOpenBufs::new(games);
            env.observe_open(seat, one.batch(), Some(1)).unwrap();
            assert_eq!(pool_out, one, "the same at one thread");
            for g in 0..games {
                let (o, e) = pool_out.get(g);
                assert_eq!(check(o.view(), &e), Ok(()), "game {}", g);
                if env.slot(g).ended {
                    assert!(env.results()[g].done);
                    assert!(o == DOpen::default() && e == OpenEntries { kind: 255, ..OpenEntries::default() }, "game {}: {:?}", g, e);
                    ended += 1;
                } else {
                    assert!(e.kind == 1 || e.kind == 2, "game {}: {:?}", g, e);
                    live += 1;
                }
            }
        }
    }
    eprintln!("ended {} live {}", ended, live);
    assert!(ended >= 12 && live > ended, "ended {} live {}", ended, live);
}

#[test]
fn a_save_of_an_ended_game_restores_as_ended() {
    let games = 64;
    let env = kept_until_some_end(games, 110);
    let g = (0..games).find(|&g| env.slot(g).ended).unwrap();
    let live = (0..games).find(|&g| !env.slot(g).ended).unwrap();
    for (from, want) in [(g, true), (live, false)] {
        let save = env.save(from);
        assert_eq!(save.ended(), want);
        let mut target = seat_env(shipped(), 1, 111, 1);
        target.set_keep_end(true);
        target.restore(0, &save, None).unwrap();
        assert_eq!(target.slot(0).ended, want, "game {}", from);
        let mut out = DOpenBufs::new(1);
        target.observe_open(None, out.batch(), None).unwrap();
        let (o, e) = out.get(0);
        assert_eq!(check(o.view(), &e), Ok(()));
        assert_eq!(e.kind == 255, want, "game {}: {:?}", from, e);
    }
}

#[test]
fn an_unknown_item_is_an_error_not_a_panic() {
    let env = seat_env(shipped(), 2, 112, 1);
    let mut s = env.slot(0).clone();
    assert_eq!(s.open_ready(0), Ok(()));
    s.open_views.as_mut().unwrap()[0].sides[1].mons[2].item = ItemSeen::Unknown;
    let e = s.open_ready(0).unwrap_err();
    assert!(e.contains("row 8") && e.contains("unknown item"), "{}", e);
    assert_eq!(s.open_ready(1), Ok(()));
    s.open_views.as_mut().unwrap()[1].open = false;
    assert!(s.open_ready(1).unwrap_err().contains("not an open view"));
}

#[test]
fn observe_open_changes_nothing() {
    let games = 48;
    let mut env = seat_env(shipped(), games, 95, 4);
    for call in 0..80u64 {
        let print = |env: &DoublesEnv| -> Vec<String> { (0..games).map(|g| {
            let s = env.slot(g);
            format!("{:?}", (s.state, &s.rng, s.decision, s.chosen, s.episode, s.views, &s.open_views, s.pending, s.asked_in_game))
        }).collect() };
        let a = print(&env);
        let _ = both(&env, None);
        let mut out = DOpenBufs::new(games);
        env.observe_open(None, out.batch(), None).unwrap();
        assert_eq!(a, print(&env), "call {}", call);
        // with seat 0's choice stored
        let mut c = DCounters::default();
        for g in 0..games {
            let s = env.slot(g);
            if s.pending.seat == 0 {
                let mut x = s.clone();
                let mut cx = DCtx { cfg: env.config(), pool: env.pool(), c: &mut c };
                x.act_pair(&mut cx, legal(&x.pair_mask())[0]);
                let before = format!("{:?}", (x.state, &x.rng, x.decision, x.chosen, x.episode));
                let mut o = DOpen::default();
                x.observe_open(0, &mut o);
                x.observe_open(1, &mut o);
                assert_eq!(before, format!("{:?}", (x.state, &x.rng, x.decision, x.chosen, x.episode)));
            }
        }
        let acts = random_pairs(&env, 95, call);
        env.act(&acts).unwrap();
    }
}

// ---------------------------------------------------------------------------------------------- the check and the hash

#[test]
fn kind_255_is_all_zero() {
    let o = DOpen::default();
    let e = OpenEntries { kind: 255, ..Default::default() };
    assert_eq!(check(o.view(), &e), Ok(()));
    let mut x = o.clone();
    x.actions[1][44][45] = 1.0;
    assert!(check(x.view(), &e).unwrap_err().starts_with("actions"));
    let mut x = o.clone();
    x.pos_rows[0] = -1;
    assert!(check(x.view(), &e).unwrap_err().starts_with("pos_rows"));
    assert!(check(o.view(), &OpenEntries { kind: 255, episode: 3, ..Default::default() }).is_err());
    // and an ordinary observation with one value broken fails on its array
    let env = seat_env(shipped(), 2, 96, 1);
    let mut o = DOpen::default();
    let e = env.slot(0).observe_open(0, &mut o);
    assert_eq!(check(o.view(), &e), Ok(()));
    let mut x = o.clone();
    x.field[0] = f32::NAN;
    assert!(check(x.view(), &e).unwrap_err().starts_with("field"));
    let mut x = o.clone();
    x.row_ids[0][4] = vocab::MOVE_VOCAB as i32;
    assert!(check(x.view(), &e).unwrap_err().starts_with("row_ids"));
    let mut x = o.clone();
    x.pair_mask = [[0; 45]; 45];
    assert!(check(x.view(), &e).unwrap_err().starts_with("pair_mask"));
    let mut x = o.clone();
    let pm = pm_of(&o);
    let off = (0..N_TURN).find(|&a| !singles(&pm, 0).contains(&(a as u16))).unwrap();
    x.actions[0][off][0] = 0.5;
    assert!(check(x.view(), &e).unwrap_err().starts_with("actions"));
}

#[test]
fn the_spec_hash_is_pinned() {
    assert_eq!(op::spec_hash(), "038f226ea13a1f6a");
    assert_eq!(op::INTERFACE, "D2");
}
