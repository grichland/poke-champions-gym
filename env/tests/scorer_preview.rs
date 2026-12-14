//! Team preview with a scorer (contracts/SCORER.md 0.5, section 2.2): one call holding one position per (our
//! option, their world), each our Battle at our first turn request; the blend of the turn search; the time
//! budget; the fallback to the matchup preview; without a scorer nothing changes.

mod common;

use battle::json::Json;
use battle::{Battle, ReqKind};
use env::lookahead::{Config, LookaheadPlayer};
use env::scorer::{Batch, Position, Scorer};
use env::teams::TeamMode;
use env::{BatchEnv, EnvConfig, Picker, RequestKind};
use players::Player;
use std::sync::{Arc, Mutex};

/// Our Battle at team preview in `games` games (random picks on both sides), with the first turn request's
/// Battle of our seat, the picks of both sides, the opponent's six sets and the game's State after the
/// leads entered.
struct Previewed {
    b: Battle,
    first: Battle,
    ours: [u8; 3],
    theirs: [u8; 3],
    team: [cg_engine::sim::MonSpec; 6],
    state: cg_engine::sim::state::State,
}

fn previews(games: u64, seed: u64, pool: Arc<env::teams::TeamPool>, rbr: bool) -> Vec<Previewed> {
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 3, checks: false, keep_records: false, auto_locked: true, replace_before_rows: rbr, pickers: [Picker::Manual; 2] };
    let mut env = BatchEnv::new(pool, cfg);
    let mut rng = players::Rng::new(seed);
    let mut out = Vec::new();
    let mut held: Option<Battle> = None;
    let mut lg = Vec::new();
    while env.games_done < games {
        let p = env.pending(0);
        env.legal_actions(0, &mut lg);
        if p.kind == RequestKind::Preview {
            if p.seat == 0 {
                held = Some(*env.battle(0, 0));
            }
            let a = lg[rng.below(lg.len())];
            env.act(&[a]).unwrap();
            continue;
        }
        let s = env.slot(0);
        if p.seat == 0 && s.steps == 0 {
            if let Some(b) = held.take() {
                out.push(Previewed { b, first: *env.battle(0, 0), ours: s.picks[0].unwrap(), theirs: s.picks[1].unwrap(), team: s.rosters[1], state: s.game.state });
            }
        }
        let a = lg[rng.below(lg.len())];
        env.act(&[a]).unwrap();
    }
    out
}

/// The shipped pool (`common::pool`).
fn shipped_pool() -> env::teams::TeamPool {
    common::pool()
}

/// The rig's pool (`players_run`'s default).
fn rig_pool() -> env::teams::TeamPool {
    env::teams::TeamPool::from_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/rig/data/teams.json")).expect("rig teams")
}

/// A scorer whose value is `f(position)`, keeping every batch; `fail` makes every call fail.
struct Rec {
    seen: Arc<Mutex<Vec<Batch>>>,
    f: fn(&Position) -> f32,
    fail: bool,
    panic: bool,
}

impl Scorer for Rec {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn score(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        self.seen.lock().unwrap().push(b.clone());
        if self.panic {
            panic!("scripted panic");
        }
        if self.fail {
            return Err("scripted failure".into());
        }
        for (i, p) in b.positions.iter().enumerate() {
            values[i] = (self.f)(p);
        }
        odds.iter_mut().for_each(|x| *x = 1.0);
        Ok(())
    }
    fn notes(&mut self) -> Option<String> {
        Some("{\"rec\": 1}".into())
    }
}

fn zero(_: &Position) -> f32 {
    0.0
}

fn player(name: &str, f: fn(&Position) -> f32) -> (LookaheadPlayer, Arc<Mutex<Vec<Batch>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let p = LookaheadPlayer::with_scorer(Config::parse(name).unwrap(), Box::new(Rec { seen: seen.clone(), f, fail: false, panic: false })).unwrap();
    (p, seen)
}

fn notes(p: &mut LookaheadPlayer) -> Json {
    Json::parse(&p.search_notes().expect("preview notes").to_string()).unwrap()
}

fn arr(j: &Json, k: &str) -> Vec<Json> {
    j.get(k).and_then(|x| x.as_arr()).unwrap_or_else(|| panic!("no array {}", k)).to_vec()
}

fn int(j: &Json, k: &str) -> i64 {
    j.get(k).and_then(|x| x.as_f64()).unwrap_or_else(|| panic!("no number {}", k)) as i64
}

fn picks_of(j: &Json) -> [u8; 3] {
    let v: Vec<u8> = arr(j, "picks").iter().map(|x| x.as_f64().unwrap() as u8).collect();
    [v[0], v[1], v[2]]
}

/// Our team members holding a Mega Stone of their own species.
fn holders(b: &Battle) -> usize {
    (0..b.n_own as usize).filter(|&i| b.sets[i].item.map_or(false, |it| it.data().mega_stone.iter().any(|(from, _)| *from == b.sets[i].species))).count()
}

fn fired(p: &LookaheadPlayer) -> std::collections::BTreeMap<&'static str, u64> {
    p.fired().into_iter().collect()
}

/// `scorer::turn_one` replayed on real games: our Battle and arrays at our first turn request, built from our
/// preview Battle, the picks of both sides and the opponent's true sets, equal the real ones.
#[test]
fn turn_one_gives_the_real_first_turn_request() {
    let pool = Arc::new(rig_pool());
    let (mut same, mut n, mut obs_same, mut states) = (0usize, 0usize, 0usize, 0usize);
    let mut bad = Vec::new();
    for rbr in [false, true] {
        for p in previews(150, 70 + rbr as u64, pool.clone(), rbr) {
            n += 1;
            let (tb, st) = env::scorer::turn_one(&p.b, p.ours, &p.team, p.theirs, 1).unwrap();
            states += (st == p.state) as usize;
            if tb == p.first {
                same += 1;
            } else if bad.len() < 5 {
                bad.push(format!("turn {} {:?} {:?}", p.first.turn, p.ours, p.theirs));
            }
            let (mut a, mut w) = (env::observe::ObsArrays::new(1), env::observe::ObsArrays::new(1));
            env::scorer::observe_request(&tb, ReqKind::Turn, &p.team, p.theirs, &mut a, 0);
            env::scorer::observe_request(&p.first, ReqKind::Turn, &p.team, p.theirs, &mut w, 0);
            obs_same += (a.rows == w.rows && a.field == w.field && a.mask == w.mask && a.opp_prior == w.opp_prior && a.last == w.last && a.row_ids == w.row_ids) as usize;
        }
    }
    println!("first turn requests {}: Battle equal {}, arrays equal {}, State equal {}; {:?}", n, same, obs_same, states, bad);
    assert!(n >= 290);
    assert_eq!((same, obs_same), (n, n), "{:?}", bad);
}

/// One call per preview, options x worlds positions, all marked; the notes say what was asked; every world
/// member complete; default 60 x 60.
#[test]
fn one_call_with_every_option_against_every_world() {
    let ps = previews(12, 5, Arc::new(shipped_pool()), false);
    // the owner's preview rules off (`theirlead`, `previewmega`, 7 Dec 2026): every one of their 60 worlds
    let (mut p, seen) = player("lookahead@threads=2,previewmega=0,theirlead=none", |p| 0.01 * p.ours as f32 - 0.001 * p.world as f32);
    for (k, pv) in ps.iter().enumerate() {
        let picks = p.teampreview(&pv.b, &mut players::Rng::new(k as u64));
        let batches = seen.lock().unwrap();
        assert_eq!(batches.len(), k + 1, "one call per preview");
        let bt = batches.last().unwrap();
        let n = notes(&mut p);
        let opts = arr(&n, "options").len();
        let worlds = arr(&n, "worlds");
        let sc = n.get("scorer").unwrap();
        assert_eq!((opts, worlds.len(), int(sc, "worlds_used")), (60, 60, 60));
        assert!(bt.preview && bt.call == 1 && bt.offset == 0 && bt.turn == pv.b.turn && bt.battle_key == pv.b.key);
        assert_eq!(bt.len(), opts * worlds.len());
        assert_eq!(int(sc, "positions") as usize, bt.len());
        assert_eq!(bt.worlds, worlds.iter().map(|w| w.get("id").unwrap().as_str().unwrap().to_string()).collect::<Vec<_>>());
        for (i, q) in bt.positions.iter().enumerate() {
            assert!(q.root && !q.history && !q.between && q.level == 0 && q.parent == -1 && q.root_index as usize == i && q.theirs == -1 && q.our_action == -1 && q.their_action == -1 && q.after == 0 && q.prev == -1);
            assert_eq!((q.world as usize, q.ours as usize), (i / opts, i % opts), "by world, then by our option");
            assert_eq!(bt.obs.kind[i], 1);
        }
        // the first option is today's preview; the best here is the last option (values rise with it)
        assert_eq!(n.get("chosen").and_then(|x| x.as_f64()), Some((opts - 1) as f64));
        let chosen = &arr(&n, "options")[opts - 1];
        assert_eq!(picks_of(chosen), picks);
        assert_eq!(picks_of(&n), picks);
        assert_eq!(n.get("answered_by").and_then(|x| x.as_str()), Some("scorer"));
        assert_eq!(sc.get("notes").and_then(|x| x.get("rec")).and_then(|x| x.as_f64()), Some(1.0));
        // every member complete: four moves, an item, an ability, a nature and points; the lead first
        for w in &worlds {
            let three = arr(w, "three");
            assert_eq!(three.len(), 3);
            assert_eq!(three[0].get("mon"), w.get("lead"));
            assert!(w.get("id").unwrap().as_str().unwrap().contains("-l"));
            for m in &three {
                // four moves, but Ditto's one (Transform is all it learns; met on 0.9.0.dev17's shipped pool)
                let four = if m.get("mon").and_then(|x| x.as_str()) == Some("ditto") { 1 } else { 4 };
                assert_eq!(arr(m, "moves").len(), four, "{}", m.to_string());
                for k in ["item", "ability", "nature", "points", "build"] {
                    assert!(!matches!(m.get(k), None | Some(Json::Null)), "{} {}", k, m.to_string());
                }
            }
        }
    }
    let f = fired(&p);
    assert_eq!((f["scorer_previews"], f["scorer_preview_positions"], f["preview_fallback"], f["builds_incomplete"]), (12, 12 * 3600, 0, 0));
    // the turn counts are the turns' alone
    assert_eq!((f["scorer_calls"], f["scorer_decisions"], f["scorer_positions"], f["fallback"]), (0, 0, 0, 0));
}

/// The worlds' weights come from the brings file: each three's product of rates (1 - rate for those left
/// out), normalised, a third per lead; heaviest first.
#[test]
fn weights_from_a_brings_file() {
    let ps = previews(4, 9, Arc::new(shipped_pool()), false);
    for (k, pv) in ps.iter().enumerate() {
        let opp = &pv.b.sides[1];
        let sp: Vec<_> = (0..6).map(|i| opp.team[i].preview.unwrap()).collect();
        let rates: Vec<f64> = (0..6).map(|i| 0.1 + 0.13 * i as f64).collect();
        let mut text = String::from("{");
        for i in 0..6 {
            if !text.ends_with('{') {
                text.push(',');
            }
            text.push_str(&format!("\"{}\": {}", sp[i].id(), rates[i]));
        }
        text.push('}');
        let path = std::env::temp_dir().join(format!("cg-preview-brings-{}-{}.json", std::process::id(), k));
        std::fs::write(&path, &text).unwrap();
        // `theirmega=1`: the weights are the bring rates' alone (0.9.0.dev14's default 0.3 moves those of the
        // threes without exactly one Mega Stone holder); `previewmega=0,theirlead=none`: every world kept
        let (mut p, _) = player(&format!("lookahead@threads=2,theirmega=1,previewmega=0,theirlead=none,brings={}", path.display()), zero);
        p.teampreview(&pv.b, &mut players::Rng::new(1));
        let n = notes(&mut p);
        let worlds = arr(&n, "worlds");
        // by hand
        let mut total = 0.0;
        let mut want = std::collections::HashMap::new();
        for a in 0..6 {
            for b in a + 1..6 {
                for c in b + 1..6 {
                    let w: f64 = (0..6).map(|i| if [a, b, c].contains(&i) { rates[i] } else { 1.0 - rates[i] }).product();
                    total += w;
                    want.insert(format!("c{}{}{}", a, b, c), w);
                }
            }
        }
        let mut last = f64::INFINITY;
        let mut sum = 0.0;
        for w in &worlds {
            let id = w.get("id").unwrap().as_str().unwrap();
            let x = w.get("weight").unwrap().as_f64().unwrap();
            assert!((x - want[&id[..4]] / total / 3.0).abs() < 1e-12, "{} {}", id, x);
            assert!(x <= last + 1e-15, "heaviest first");
            last = x;
            sum += x;
        }
        assert!((sum - 1.0).abs() < 1e-9);
        let _ = std::fs::remove_file(&path);
    }
}

/// `lead=` keeps one lead in the threes that hold that species; `onemega` keeps the threes with exactly one
/// Mega Stone holder: 30 options with one holder, 60 without the option.
#[test]
fn lead_and_onemega_options() {
    let ps = previews(60, 11, Arc::new(shipped_pool()), false);
    let (mut one, mut checked_lead) = (0usize, 0usize);
    for (k, pv) in ps.iter().enumerate() {
        let b = &pv.b;
        let (mut p, _) = player("lookahead@threads=2", zero);
        p.teampreview(b, &mut players::Rng::new(1));
        assert_eq!(arr(&notes(&mut p), "options").len(), 60);
        if holders(b) == 1 {
            one += 1;
            let (mut p, _) = player("lookahead@threads=2,onemega=1", zero);
            p.teampreview(b, &mut players::Rng::new(1));
            let n = notes(&mut p);
            let opts = arr(&n, "options");
            assert_eq!(opts.len(), 30);
            for o in &opts {
                assert_eq!(holders_in(b, picks_of(o)), 1);
            }
        }
        if k % 5 == 0 {
            // the lead forced: member 2's species leads every three that holds it
            let sp = b.sets[2].species;
            let (mut p, _) = player(&format!("lookahead@threads=2,lead={}", sp.id()), |q| q.ours as f32);
            let picks = p.teampreview(b, &mut players::Rng::new(1));
            let n = notes(&mut p);
            let opts = arr(&n, "options");
            assert_eq!(opts.len(), 10 * 3 + 10);
            for o in &opts {
                let pk = picks_of(o);
                assert!(!pk.contains(&2) || pk[0] == 2, "{:?}", pk);
            }
            assert!(!picks.contains(&2) || picks[0] == 2);
            checked_lead += 1;
        }
    }
    println!("previews {}, with one stone holder {}, lead= checked {}", ps.len(), one, checked_lead);
    assert!(one >= 5 && checked_lead >= 10);
}

fn holders_in(b: &Battle, pk: [u8; 3]) -> usize {
    pk.iter().filter(|&&i| b.sets[i as usize].item.map_or(false, |it| it.data().mega_stone.iter().any(|(from, _)| *from == b.sets[i as usize].species))).count()
}

/// The blend by hand: option 1 is best on the mean but worst against world 0, option 2 the same everywhere.
#[test]
fn the_blend_chooses_as_by_hand() {
    fn f(q: &Position) -> f32 {
        match (q.ours, q.world) {
            (1, 0) => -1.0,
            (1, _) => 1.0,
            (2, _) => 0.5,
            _ => 0.0,
        }
    }
    let pv = &previews(1, 13, Arc::new(shipped_pool()), false)[0];
    for (blend, want) in [(0.8, 1usize), (1.0, 1), (0.0, 2), (0.6, 2)] {
        // `theirmega=1`: every world at the same weight (0.9.0.dev14's default 0.3 weights some down)
        let (mut p, _) = player(&format!("lookahead@threads=2,theirmega=1,blend={}", blend), f);
        let picks = p.teampreview(&pv.b, &mut players::Rng::new(1));
        let n = notes(&mut p);
        let opts = arr(&n, "options");
        let w = arr(&n, "worlds").len() as f64;
        // equal weights: option 1's mean (w - 2) / w, worst -1; option 2: 0.5
        let s1 = blend * (w - 2.0) / w - (1.0 - blend);
        let s2 = 0.5;
        let got = |i: usize| opts[i].get("score").unwrap().as_f64().unwrap();
        assert!((got(1) - s1).abs() < 1e-9 && (got(2) - s2).abs() < 1e-9 && got(0).abs() < 1e-12, "{} {} {}", got(1), s1, got(2));
        assert_eq!(n.get("chosen").and_then(|x| x.as_f64()), Some(want as f64), "blend {}", blend);
        assert_eq!(picks, picks_of(&opts[want]));
    }
    // all equal: today's preview (the first option)
    let (mut p, _) = player("lookahead@threads=2", zero);
    let picks = p.teampreview(&pv.b, &mut players::Rng::new(1));
    let mut plain = LookaheadPlayer::new(Config::parse("lookahead@threads=2").unwrap());
    assert_eq!(picks, plain.teampreview(&pv.b, &mut players::Rng::new(1)));
    assert_eq!(notes(&mut p).get("chosen").and_then(|x| x.as_f64()), Some(0.0));
}

/// The budget stops adding worlds, heaviest first; the batch holds the worlds used, in the notes' order.
#[test]
fn the_budget_cuts_worlds_in_weight_order() {
    let pv = &previews(1, 17, Arc::new(shipped_pool()), false)[0];
    let opp = &pv.b.sides[1];
    let mut text = String::from("{");
    for i in 0..6 {
        text.push_str(&format!("{}\"{}\": {}", if i > 0 { "," } else { "" }, opp.team[i].preview.unwrap().id(), 0.2 + 0.1 * i as f64));
    }
    text.push('}');
    let path = std::env::temp_dir().join(format!("cg-preview-budget-{}.json", std::process::id()));
    std::fs::write(&path, &text).unwrap();
    // `previewmega=0,theirlead=none`: all 60 of their worlds available
    let (mut p, seen) = player(&format!("lookahead@threads=2,brings={},previewms=1,previewmega=0,theirlead=none", path.display()), zero);
    p.teampreview(&pv.b, &mut players::Rng::new(1));
    let n = notes(&mut p);
    let sc = n.get("scorer").unwrap();
    let (used, avail) = (int(sc, "worlds_used") as usize, int(sc, "worlds_available") as usize);
    println!("previewms=1: {} of {} worlds", used, avail);
    assert!(used >= 1 && used < avail && avail == 60);
    assert_eq!(sc.get("budget_stopped"), Some(&Json::Bool(true)));
    let worlds = arr(&n, "worlds");
    let bt = seen.lock().unwrap().last().unwrap().clone();
    assert_eq!(bt.worlds.len(), used);
    for (k, w) in worlds.iter().enumerate() {
        assert_eq!(w.get("used"), Some(&Json::Bool(k < used)));
        if k < used {
            assert_eq!(w.get("id").unwrap().as_str().unwrap(), bt.worlds[k]);
        }
        if k > 0 {
            assert!(worlds[k - 1].get("weight").unwrap().as_f64() >= w.get("weight").unwrap().as_f64());
        }
    }
    assert_eq!(bt.len(), used * arr(&n, "options").len());
    assert!(arr(&n, "matrix").iter().all(|r| r.as_arr().unwrap().len() == used));
    assert_eq!(fired(&p)["scorer_preview_budget"], 1);
    // no limit: all of them
    let (mut p, _) = player(&format!("lookahead@threads=2,brings={},previewms=0,previewmega=0,theirlead=none", path.display()), zero);
    p.teampreview(&pv.b, &mut players::Rng::new(1));
    assert_eq!(int(notes(&mut p).get("scorer").unwrap(), "worlds_used"), 60);
    let _ = std::fs::remove_file(&path);
}

/// A failed or panicking scorer: today's preview answers, counted, with its cause; `previewscorer=0`: the
/// scorer is not asked at preview.
#[test]
fn a_failed_preview_falls_back_to_the_matchup_preview() {
    let ps = previews(3, 19, Arc::new(shipped_pool()), false);
    for (fail, panic) in [(true, false), (false, true)] {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut p = LookaheadPlayer::with_scorer(Config::parse("lookahead@threads=2").unwrap(), Box::new(Rec { seen: seen.clone(), f: zero, fail, panic })).unwrap();
        for pv in &ps {
            let mut plain = LookaheadPlayer::new(Config::parse("lookahead@threads=2").unwrap());
            assert_eq!(p.teampreview(&pv.b, &mut players::Rng::new(1)), plain.teampreview(&pv.b, &mut players::Rng::new(1)));
            let n = notes(&mut p);
            assert_eq!(n.get("answered_by").and_then(|x| x.as_str()), Some("fallback"));
            let why = n.get("reason").and_then(|x| x.as_str()).unwrap().to_string();
            assert!(why.starts_with(if panic { "preview: panic in the preview with the scorer: scripted panic" } else { "preview: scorer: scripted failure" }), "{}", why);
            assert_eq!(p.fallback_reason(), Some(why.as_str()));
        }
        let f = fired(&p);
        assert_eq!((f["preview_fallback"], f["scorer_preview_errors"], f["scorer_previews"], f["fallback"], f["scorer_errors"]), (3, 3, if panic { 3 } else { 3 }, 0, 0));
        assert_eq!(seen.lock().unwrap().len(), 3);
    }
    let (mut p, seen) = player("lookahead@threads=2,previewscorer=0", zero);
    for pv in &ps {
        let mut plain = LookaheadPlayer::new(Config::parse("lookahead@threads=2").unwrap());
        assert_eq!(p.teampreview(&pv.b, &mut players::Rng::new(1)), plain.teampreview(&pv.b, &mut players::Rng::new(1)));
        assert!(p.search_notes().is_none());
    }
    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(fired(&p)["scorer_previews"], 0);
}

fn digest(h: u64, x: u64) -> u64 {
    (h ^ x).wrapping_mul(0x100000001b3).rotate_left(17)
}

/// Without a scorer the preview is today's: the picks over 400 previews on both pools and four
/// configurations equal those of 0.9.0.dev6 (4bd3a0f, the digest below computed there), and no notes.
/// 0.9.0.dev15's defaults change no pick here: the same digest with them off (`rewardmix=0,seenweight=1`).
#[test]
fn without_a_scorer_the_preview_is_unchanged() {
    let digest_of = |extra: &str| {
        let mut h = 0u64;
        let mut count = 0;
        for (pool, seed) in [(Arc::new(rig_pool()), 23u64), (Arc::new(shipped_pool()), 29)] {
            let ps = previews(100, seed, pool, false);
            for name in ["lookahead@threads=2", "lookahead@threads=2,onemega=1", "lookahead@threads=2,lead=garchomp+incineroar+gholdengo", "lookahead@threads=2,worlds=1,onemega=1"] {
                let mut p = LookaheadPlayer::new(Config::parse(&format!("{}{}", name, extra)).unwrap());
                for pv in &ps {
                    let k = p.teampreview(&pv.b, &mut players::Rng::new(3));
                    assert!(p.search_notes().is_none());
                    for x in k {
                        h = digest(h, x as u64);
                    }
                    count += 1;
                }
            }
        }
        assert_eq!(count, 800);
        h
    };
    let (now, off) = (digest_of(""), digest_of(",rewardmix=0,seenweight=1"));
    println!("800 previews, digest {:#018x}; with rewardmix=0,seenweight=1 {:#018x}", now, off);
    assert_eq!((now, off), (PREVIEW_DIGEST_DEV11, PREVIEW_DIGEST_DEV11));
}

/// The picks digest of `without_a_scorer_the_preview_is_unchanged` at 0.9.0.dev6 (4bd3a0f) was
/// 0xa036_54f9_637b_0b06; re-pinned for the shipped pool of 0.9.0.dev11 (874 teams and 144 dated ladder
/// teams of pcsa bebd4a0: other previews of the shipped pool, another build table), whose 874 teams alone
/// still give it (with pcsa's 1bfb9a1 export of the same teams: 0x3dbe_5261_983d_b181). Re-pinned for the
/// shipped pool of 0.9.0.dev13 (153 dated ladder teams of pcsa 61dc7f7, 42 sets of the 874 repaired), whose
/// predecessor (0.9.0.dev11's pool) still gives 0x9f5c_3194_c36a_de03. Re-pinned for the shipped pool of
/// 0.9.0.dev15 (352 pcsa-ladder teams with build alternatives and brings, 26 op.gg teams at weight 3: other
/// previews drawn); 0.9.0.dev13's pool gave 0xa8fd_8730_a02f_a526. Re-pinned for 0.9.0.dev17's pool (1,385
/// teams: 869 plain, 490 pcsa-ladder teams, 26 op.gg teams; other previews drawn); 0.9.0.dev15's pool gave
/// 0x250e_ac72_fc09_9882. Re-pinned for 0.9.0.dev20's pool (1,550 teams: 869 plain, 655 pcsa-ladder teams,
/// 26 op.gg teams; other previews drawn); 0.9.0.dev17's pool (1,385 teams) gave 0x028d_d081_dd03_b049.
/// Re-pinned for 0.9.0.dev21's pool (1,885 teams: 869 plain, 990 pcsa-ladder teams, 26 op.gg teams; other
/// previews drawn); 0.9.0.dev20's pool (1,550 teams) gave 0xd848_9494_a5a3_37d5.
const PREVIEW_DIGEST_DEV11: u64 = 0x27cd_aecd_dad9_d4fb;

/// With `previewms=0` a preview is a pure function of the Battle and the options: two players give equal
/// batches, picks and notes (but the times).
#[test]
fn a_preview_without_a_budget_is_deterministic() {
    let ps = previews(4, 31, Arc::new(shipped_pool()), false);
    let run = || {
        let (mut p, seen) = player("lookahead@threads=2,previewms=0", |q| ((q.ours as u32 * 7 + q.world as u32 * 13) % 17) as f32 / 17.0);
        let mut out = Vec::new();
        for pv in &ps {
            let k = p.teampreview(&pv.b, &mut players::Rng::new(5));
            let mut n = notes(&mut p);
            n.set("ms", 0.0);
            let mut sc = n.get("scorer").cloned().unwrap();
            sc.set("obs_ms", 0.0);
            sc.set("scorer_ms", 0.0);
            n.set("scorer", sc);
            let bt = seen.lock().unwrap().last().unwrap().clone();
            let mut h = 0u64;
            for x in bt.obs.rows.iter().chain(&bt.obs.field).chain(&bt.obs.opp_prior) {
                h = digest(h, x.to_bits() as u64);
            }
            out.push((k, n.to_string(), h, bt.worlds.clone()));
        }
        out
    };
    let (a, b) = (run(), run());
    assert_eq!(a.len(), 4);
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x, y);
    }
}

/// `previewdraws=N`: N independent build draws of their worlds at preview, each at 1/N of its weight; ids
/// stay distinct, N = 1 is today's preview, and the turn search is not touched.
#[test]
fn previewdraws_draws_more_builds_per_three() {
    let ps = previews(6, 21, Arc::new(shipped_pool()), false);
    // `previewmega=0,theirlead=none`: every world of every draw (the rules cut each draw on its own)
    let (mut p1, s1) = player("lookahead@threads=2,previewms=0,previewmega=0,theirlead=none", zero);
    let (mut d1, t1) = player("lookahead@threads=2,previewms=0,previewdraws=1,previewmega=0,theirlead=none", zero);
    let (mut p3, s3) = player("lookahead@threads=2,previewms=0,previewdraws=3,previewmega=0,theirlead=none", zero);
    for (k, pv) in ps.iter().enumerate() {
        let a = p1.teampreview(&pv.b, &mut players::Rng::new(k as u64));
        let na = notes(&mut p1);
        let b = d1.teampreview(&pv.b, &mut players::Rng::new(k as u64));
        let nb = notes(&mut d1);
        assert_eq!(a, b);
        assert_eq!(na.get("chosen").and_then(|x| x.as_f64()), nb.get("chosen").and_then(|x| x.as_f64()), "previewdraws=1 is today's preview");
        assert_eq!(s1.lock().unwrap().last().unwrap().worlds, t1.lock().unwrap().last().unwrap().worlds);
        let _ = p3.teampreview(&pv.b, &mut players::Rng::new(k as u64));
        let n3 = notes(&mut p3);
        let w1 = arr(&na, "worlds");
        let w3 = arr(&n3, "worlds");
        assert_eq!(w3.len(), 3 * w1.len(), "three draws per world");
        assert_eq!(int(&n3.get("scorer").unwrap().clone(), "previewdraws"), 3);
        let ids: std::collections::BTreeSet<String> = w3.iter().map(|w| w.get("id").unwrap().as_str().unwrap().to_string()).collect();
        assert_eq!(ids.len(), w3.len(), "distinct world ids");
        let sum = |ws: &[Json]| ws.iter().map(|w| w.get("weight").unwrap().as_f64().unwrap()).sum::<f64>();
        assert!((sum(&w1) - sum(&w3)).abs() < 1e-3, "{} vs {}", sum(&w1), sum(&w3));
        let bt = s3.lock().unwrap().last().unwrap().clone();
        assert_eq!(bt.len(), arr(&n3, "options").len() * w3.len());
    }
    assert_eq!(fired(&p3)["builds_incomplete"], 0);
}
