//! Team preview by playouts (contracts/SCORER.md 0.6, section 2.3, `previewplayouts=1`): section 2.2's
//! preview first, then our options played out by the scorer as the policy of both sides, one call per
//! playout turn, successive halving within `previewms`; `previewplayouts=0` is section 2.2's preview.

mod common;

use battle::json::Json;
use battle::Battle;
use env::lookahead::{Config, LookaheadPlayer};
use env::scorer::{Batch, Position, Scorer, N_OPP};
use env::teams::TeamMode;
use env::{BatchEnv, EnvConfig, Picker, RequestKind};
use players::Player;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Our Battle at team preview in `games` games (random picks and actions on both sides).
fn previews(games: u64, seed: u64) -> Vec<Battle> {
    let pool = Arc::new(common::pool());
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1, checks: false, keep_records: false, auto_locked: true, replace_before_rows: false, pickers: [Picker::Manual; 2] };
    let mut env = BatchEnv::new(pool, cfg);
    let mut rng = players::Rng::new(seed);
    let mut out = Vec::new();
    let mut lg = Vec::new();
    while (out.len() as u64) < games {
        let p = env.pending(0);
        env.legal_actions(0, &mut lg);
        if p.kind == RequestKind::Preview && p.seat == 0 {
            out.push(*env.battle(0, 0));
        }
        let a = lg[rng.below(lg.len())];
        env.act(&[a]).unwrap();
    }
    out
}

/// What a scripted scorer saw of a batch (not its arrays: a preview by playouts asks about tens of
/// thousands of positions).
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    call: u8,
    offset: u32,
    preview: bool,
    worlds: usize,
    positions: Vec<Position>,
    kinds: Vec<u8>,
    /// per position: the action of ours and of theirs the scorer favoured (-1: none)
    fav_ours: Vec<i8>,
    fav_theirs: Vec<i8>,
    /// a digest of the arrays
    digest: u64,
}

fn digest(h: u64, x: u64) -> u64 {
    (h ^ x).wrapping_mul(0x100000001b3).rotate_left(17)
}

/// A scripted scorer: `value(position, call)`; with `ours`, our odds 1 on one legal action (the highest
/// legal move 0..7, else the highest legal switch), else none given; their odds 1 on the lowest action with
/// a prior above 0. `fail_from`/`panic_from`: every call from that call on fails or panics. `spin`: ms per
/// position and per call spent in the scorer.
struct Script {
    seen: Arc<Mutex<Vec<Seen>>>,
    value: fn(&Position, u8) -> f32,
    ours: bool,
    fail_from: u8,
    panic_from: u8,
    spin: (f64, f64),
}

impl Script {
    fn new(value: fn(&Position, u8) -> f32) -> Script {
        Script { seen: Arc::new(Mutex::new(Vec::new())), value, ours: true, fail_from: 0, panic_from: 0, spin: (0.0, 0.0) }
    }
}

impl Scorer for Script {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn score(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        let mut q = vec![0f32; b.len() * N_OPP];
        self.score_with_ours(b, values, odds, &mut q).map(|_| ())
    }
    fn score_with_ours(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32], ours: &mut [f32]) -> Result<bool, String> {
        let t = Instant::now();
        let (mut fo, mut ft) = (Vec::with_capacity(b.len()), Vec::with_capacity(b.len()));
        let mut h = 0u64;
        for (i, p) in b.positions.iter().enumerate() {
            values[i] = (self.value)(p, b.call);
            let mask = &b.obs.mask[i * obs::MASK..(i + 1) * obs::MASK];
            let fav = (0..8).rev().find(|&a| mask[a] != 0).or_else(|| (8..11).rev().find(|&a| mask[a] != 0)).map_or(-1, |a| a as i8);
            if self.ours && fav >= 0 {
                ours[i * N_OPP + fav as usize] = 1.0;
            }
            fo.push(fav);
            let prior = &b.obs.opp_prior[i * N_OPP..(i + 1) * N_OPP];
            let th = (0..N_OPP).find(|&k| prior[k] > 0.0).map_or(-1, |k| k as i8);
            if th >= 0 {
                odds[i * N_OPP + th as usize] = 1.0;
            }
            ft.push(th);
        }
        for x in b.obs.rows.iter().chain(&b.obs.field).chain(&b.obs.opp_prior) {
            h = digest(h, x.to_bits() as u64);
        }
        self.seen.lock().unwrap().push(Seen { call: b.call, offset: b.offset, preview: b.preview, worlds: b.worlds.len(), positions: b.positions.clone(), kinds: b.obs.kind.clone(), fav_ours: fo, fav_theirs: ft, digest: h });
        if self.panic_from > 0 && b.call >= self.panic_from {
            panic!("scripted panic");
        }
        if self.fail_from > 0 && b.call >= self.fail_from {
            return Err("scripted failure".into());
        }
        let want = self.spin.1 + self.spin.0 * b.len() as f64;
        while t.elapsed().as_secs_f64() * 1000.0 < want {
            std::hint::spin_loop();
        }
        Ok(self.ours)
    }
}

fn player(name: &str, s: Script) -> (LookaheadPlayer, Arc<Mutex<Vec<Seen>>>) {
    let seen = s.seen.clone();
    (LookaheadPlayer::with_scorer(Config::parse(name).unwrap(), Box::new(s)).unwrap(), seen)
}

fn notes(p: &mut LookaheadPlayer) -> Json {
    Json::parse(&p.search_notes().expect("preview notes").to_string()).unwrap()
}

fn arr(j: &Json, k: &str) -> Vec<Json> {
    j.get(k).and_then(|x| x.as_arr()).unwrap_or_else(|| panic!("no array {} in {}", k, j.to_string())).to_vec()
}

fn num(j: &Json, k: &str) -> f64 {
    j.get(k).and_then(|x| x.as_f64()).unwrap_or_else(|| panic!("no number {} in {}", k, j.to_string()))
}

fn int(j: &Json, k: &str) -> i64 {
    num(j, k) as i64
}

fn s(j: &Json, k: &str) -> String {
    j.get(k).and_then(|x| x.as_str()).unwrap_or_else(|| panic!("no string {}", k)).to_string()
}

fn picks_of(j: &Json) -> [u8; 3] {
    let v: Vec<u8> = arr(j, "picks").iter().map(|x| x.as_f64().unwrap() as u8).collect();
    [v[0], v[1], v[2]]
}

fn fired(p: &LookaheadPlayer) -> std::collections::BTreeMap<&'static str, u64> {
    p.fired().into_iter().collect()
}

/// The notes with every time set to 0.
fn timeless(j: &Json) -> Json {
    match j {
        Json::Obj(m) => {
            let mut o = Json::obj();
            for (k, v) in m {
                if ["ms", "obs_ms", "scorer_ms", "predicted_ms"].contains(&k.as_str()) {
                    o.set(k, 0.0);
                } else {
                    o.set(k, timeless(v));
                }
            }
            o
        }
        Json::Arr(v) => Json::from(v.iter().map(timeless).collect::<Vec<_>>()),
        x => x.clone(),
    }
}

fn by_option(p: &Position, _: u8) -> f32 {
    0.01 * p.ours as f32
}

fn zero(_: &Position, _: u8) -> f32 {
    0.0
}

/// `previewplayouts=0` (the default) is section 2.2's preview, bit for bit: picks and notes (but the times)
/// of 120 previews over three configurations digest as without the playout code (computed with `PP_HEAD` on
/// eb6da6e, 0.9.0.dev9 before playouts; 0x5b23dde3bf2217e1 at 0.9.0.dev8, before the worlds followed the counts), and `previewplayouts=0` or `previewturns` given change nothing.
#[test]
fn without_playouts_the_preview_is_unchanged() {
    let cases = [
        // the defaults (0.9.0.dev15: `rewardmix` 0.1, `seenweight` 5)
        (String::new(), 0, DIGEST_DEV15),
        // 0.9.0.dev15's defaults off (`DEV15_OFF`): 0.9.0.dev14's with the owner's preview rules
        (DEV15_OFF.to_string(), 0, DIGEST_DEV14_RULES),
        // the owner's preview rules of 7 Dec 2026 off: 0.9.0.dev14's digest before them
        (format!("{}{}", RULES_OFF, DEV15_OFF), 0, DIGEST_DEV14),
        // 0.9.0.dev14's `theirmega` off too: 0.9.0.dev13's digest (the notes carry `holders` and `theirmega`
        // only below 1)
        (format!(",theirmega=1{}{}", RULES_OFF, DEV15_OFF), 0, DIGEST_DEV13),
        // and 0.9.0.dev13's evidence off and its notes key (`reasons.damage`) left out: 0.9.0.dev11's digest
        (format!(",speed_one=0,scarf=0,speedhp=0,damage=0,theirmega=1{}{}", RULES_OFF, DEV15_OFF), 1, DIGEST_DEV11),
    ];
    let got: Vec<u64> = cases.iter().map(|(extra, strip, _)| preview_digest(extra, *strip)).collect();
    for ((extra, strip, want), got) in cases.iter().zip(&got) {
        println!("preview digest {:?} strip {}: {:#018x} (pinned {:#018x})", extra, strip, got, want);
    }
    assert_eq!(got, cases.iter().map(|c| c.2).collect::<Vec<_>>());
}

/// 0.9.0.dev15's defaults off: `rewardmix` 0 and `seenweight` 1 (0.1 and 5 since).
///
/// Every digest and `replace_fixed` count here re-pinned for 0.9.0.dev15's shipped pool (874 teams, 352
/// pcsa-ladder teams with build alternatives and brings, 26 op.gg teams at weight 3: other previews drawn,
/// another build table); with `DEV15_OFF` none of the earlier values comes back on it. On 0.9.0.dev13's pool
/// (as through 0.9.0.dev14): `DIGEST_DEV14_RULES` 0x71d2_a1ea_9904_925f, `DIGEST_DEV14`
/// 0x1dc0_1e09_5bf2_c630, `DIGEST_DEV13` 0xb173_4b0d_2c23_a2d5, `DIGEST_DEV11` 0xde4b_bb18_f612_5962,
/// `DIGEST_WORLDS_OFF` 0xd3a2_f90c_9e4b_9e18; `FIXED_REPLACES_RULES` [0, 0, 3], `FIXED_REPLACES` [0, 0, 5],
/// `FIXED_REPLACES_DEV13` [0, 0, 7]. On the new pool none of the three previews meets a replacement the
/// engine refuses (every count 0).
///
/// Every digest here re-pinned for 0.9.0.dev17's pool (1,385 teams: 869 plain, 490 pcsa-ladder, 26 op.gg;
/// other previews drawn, another build table). On 0.9.0.dev15's pool (1,252 teams): `DIGEST_DEV15`
/// 0xa846_277d_6c04_3c4a, `DIGEST_DEV14_RULES` 0xe951_ee44_6437_53e9, `DIGEST_DEV14` 0x11cd_9278_58a9_0c3a,
/// `DIGEST_DEV13` 0xeafa_3b1e_1eab_3306, `DIGEST_DEV11` 0x254a_7a7e_d8f6_59e3, `DIGEST_WORLDS_OFF`
/// 0x4428_4f80_e4ff_aff7.
///
/// Every digest here re-pinned with 0.9.0.dev18's belief fixes (other previews' notes and picks, with the
/// options off too). 0.9.0.dev17's: `DIGEST_DEV15` 0xf37f_4b75_044d_8e45, `DIGEST_DEV14_RULES`
/// 0x6a7f_85cb_4ee5_b771, `DIGEST_DEV14` 0x640e_c4af_2fcd_0ffe, `DIGEST_DEV13` 0xb9d6_6450_2cbd_c45d,
/// `DIGEST_DEV11` 0xd8bb_2d79_8a29_65fb, `DIGEST_WORLDS_OFF` 0xe43d_68a4_eac4_6a19.
///
/// Every digest and `replace_fixed` count here re-pinned for 0.9.0.dev21's pool (1,885 teams: 869 plain, 990
/// pcsa-ladder, 26 op.gg; other previews drawn, another build table): previews 0 and 1 now meet replacements the
/// engine refuses (`FIXED_REPLACES_15` [0, 2, 0], `FIXED_REPLACES_RULES` [0, 1, 0], `FIXED_REPLACES_DEV13` [3,
/// 0, 0]; every count 0 on 0.9.0.dev15's to 0.9.0.dev20's pools). On 0.9.0.dev20's pool (1,550 teams):
/// `DIGEST_DEV15` 0x2716_f4a9_8b65_507f, `DIGEST_DEV14_RULES` 0x56a6_50ad_bd2a_d15a, `DIGEST_DEV14`
/// 0xd076_4cef_a7d0_df81, `DIGEST_DEV13` 0x4be2_fbe9_9fd6_c253, `DIGEST_DEV11` 0x4b3b_1638_3806_87a1,
/// `DIGEST_WORLDS_OFF` 0xf979_12d8_22db_f3c5. On 0.9.0.dev17's pool (1,385 teams), with 0.9.0.dev18's belief
/// fixes: `DIGEST_DEV15` 0x8087_b32a_1d4d_eedc, `DIGEST_DEV14_RULES` 0x931d_1762_4584_4a70, `DIGEST_DEV14`
/// 0x1845_4997_b57e_e5b2, `DIGEST_DEV13` 0x3b3b_1e78_bb04_73a2, `DIGEST_DEV11` 0x6004_496c_f3d9_4ac0,
/// `DIGEST_WORLDS_OFF` 0x5270_2d96_da44_937b.
const DEV15_OFF: &str = ",rewardmix=0,seenweight=1";

/// The owner's team preview rules on their worlds (0.9.0.dev14, 7 Dec 2026) off: `theirlead` and
/// `previewmega` (env/tests/preview_rules.rs), with which the earlier digests come back.
const RULES_OFF: &str = ",previewmega=0,theirlead=none";

/// With what 0.9.0.dev11 added to the worlds turned off (`berry=0,sash=0,clause=0`; and dev13's and dev14's) and the notes' new keys
/// (the `sitrus_berry` and `focus_sash` reasons, `can_mega`) left out, the previews digest as before the world
/// quality (on the 874 teams alone as at 0.9.0.dev8).
#[test]
fn without_the_world_options_the_preview_is_as_before() {
    let got = preview_digest(&format!(",berry=0,sash=0,clause=0,speed_one=0,scarf=0,speedhp=0,damage=0,theirmega=1{}{}", RULES_OFF, DEV15_OFF), 2);
    println!("preview digest with the world options off: {:#018x} (pinned {:#018x})", got, DIGEST_WORLDS_OFF);
    assert_eq!(got, DIGEST_WORLDS_OFF);
}

/// The notes without the keys `strip` names: 1, what 0.9.0.dev13 added (`damage`); 2, also what
/// 0.9.0.dev11 added.
fn before(j: &Json, strip: u8) -> Json {
    let keys: &[&str] = match strip {
        0 => &[],
        1 => &["damage"],
        _ => &["damage", "sitrus_berry", "focus_sash", "can_mega"],
    };
    match j {
        Json::Obj(m) => {
            let mut o = Json::obj();
            for (k, v) in m {
                if !keys.contains(&k.as_str()) {
                    o.set(k, before(v, strip));
                }
            }
            o
        }
        Json::Arr(v) => Json::from(v.iter().map(|x| before(x, strip)).collect::<Vec<_>>()),
        x => x.clone(),
    }
}

/// The digest of 120 previews' picks, notes (but the times; `strip`: without the keys `before` leaves out)
/// and batches over three configurations, each name with `extra` options.
fn preview_digest(extra: &str, strip: u8) -> u64 {
    let ps = previews(40, 41);
    let mut h = 0u64;
    let mut count = 0;
    for base in ["lookahead@threads=2,previewms=0", "lookahead@threads=2,previewms=0,onemega=1,previewdraws=2", "lookahead@threads=2,previewms=0,worlds=1,blend=0.3"] {
        let name = format!("{}{}", base, extra);
        let name = name.as_str();
        let f = |q: &Position, _: u8| ((q.ours as u32 * 7 + q.world as u32 * 13) % 17) as f32 / 17.0 - 0.5;
        let (mut p, seen) = player(name, Script::new(f));
        // `PP_HEAD` set: run on 0.9.0.dev8's code, which has no such options
        let (mut p0, seen0) = std::env::var("PP_HEAD").is_err().then(|| player(&format!("{},previewplayouts=0,previewturns=7", name), Script::new(f))).unzip();
        for (k, b) in ps.iter().enumerate() {
            let picks = p.teampreview(b, &mut players::Rng::new(k as u64));
            let n = timeless(&notes(&mut p));
            let n = before(&n, strip);
            let bt = seen.lock().unwrap().last().unwrap().clone();
            for x in picks {
                h = digest(h, x as u64);
            }
            for c in n.to_string().bytes() {
                h = digest(h, c as u64);
            }
            h = digest(h, bt.digest);
            if let (Some(p0), Some(s0)) = (p0.as_mut(), seen0.as_ref()) {
                assert_eq!(p0.teampreview(b, &mut players::Rng::new(k as u64)), picks);
                let n0 = timeless(&notes(p0));
                assert_eq!(before(&n0, strip).to_string(), n.to_string());
                assert_eq!(s0.lock().unwrap().last().unwrap(), &bt);
                assert!(n.get("playouts").is_none());
            }
            count += 1;
        }
        assert_eq!(seen.lock().unwrap().len(), ps.len(), "one call per preview");
    }
    println!("{} previews, digest {:#018x}", count, h);
    assert_eq!(count, 120);
    h
}

/// The digest of `without_playouts_the_preview_is_unchanged` with `berry=0,sash=0,clause=0` and the notes'
/// new keys left out (`without_the_world_options_the_preview_is_as_before`): on the shipped pool of
/// 0.9.0.dev11 (874 teams and 144 dated ladder teams of pcsa bebd4a0: other previews, another build table) the
/// digest before the world quality (commit f1c2fa1); its 874 teams alone give 0.9.0.dev8's (53f0b10)
/// 0x82b8_d675_53f6_670f, as to 0.9.0.dev10 (with pcsa's 1bfb9a1 export of the ladder teams: 0xf06d_8613_77f8_fdf1).
/// Re-pinned for 0.9.0.dev13's shipped pool (874 teams with 42 sets repaired and 153 dated ladder teams of
/// pcsa 61dc7f7); 0.9.0.dev11's pool still gives 0xb95d_bca1_752d_236d.
const DIGEST_WORLDS_OFF: u64 = 0xf875_35f4_080e_b6a1;

/// The same at 0.9.0.dev11, on its shipped pool: the notes name two more evidence kinds in every member's
/// `reasons` (and `can_mega`), and the new facts and Item Clause's replacement can change a build (on the 874
/// teams alone 0x760e_26da_f558_0251). On 0.9.0.dev13's shipped pool; 0.9.0.dev11's still gives
/// 0x7355_e918_0b4e_461d.
const DIGEST_DEV11: u64 = 0xeedd_11b8_1d49_0cbb;

/// The same at 0.9.0.dev13: every member's `reasons` names `damage` too (team preview has no fact yet). On
/// 0.9.0.dev13's shipped pool; on 0.9.0.dev12's pool 0xaf13_9f48_c42d_5071 (the evidence branch's pin).
const DIGEST_DEV13: u64 = 0x53a1_b5aa_4891_0850;

/// The same at 0.9.0.dev14: `theirmega` at its default 0.3 weights the worlds whose three does not hold
/// exactly one Mega Stone holder, and the notes' worlds carry `holders` and `theirmega`. With `theirmega=1`
/// the previews digest as `DIGEST_DEV13`. Since the owner's preview rules (7 Dec 2026) with them off
/// (`RULES_OFF`).
const DIGEST_DEV14: u64 = 0xa4ac_4657_0b4d_33b6;

/// The same with the owner's preview rules on, as by default (7 Dec 2026): `theirlead` keeps the worlds a
/// listed species leads when it is among their six, `previewmega` leaves out the threes without a Mega
/// Stone holder, and the notes carry `theirlead` and `previewmega`.
const DIGEST_DEV14_RULES: u64 = 0xa15f_b5c0_09a5_32f8;

/// The same with 0.9.0.dev15's defaults (`rewardmix` 0.1, `seenweight` 5); with them off (`DEV15_OFF`)
/// `DIGEST_DEV14_RULES`.
///
/// Every digest in this file re-pinned 7 Dec 2026 to what d96ed56 gives (commit 2af6f4b's code): the
/// values pinned with 0.9.0.dev15 were not what its committed code gives (the same decision counts, other
/// search values, every option set alike; old values in the commit that re-pinned them). Re-pinned for
/// 0.9.0.dev17's pool (1,385 teams), as every digest here (old values above `DEV15_OFF`).
const DIGEST_DEV15: u64 = 0xac85_9480_1177_ce27;

/// With the material scorer (uniform odds, no `ours`: our side the built-in one-turn worst case) and
/// `previewturns=200`, the playouts reach the game's end; every playout is accounted for. Previews 0, 1 and 5
/// of `previews(6, 43)` (0.9.0.dev13: on its shipped pool the first two meet no replacement the engine
/// refuses, the sixth does). As named (`theirmega` 0.3 and the owner's preview rules on, the defaults), with
/// the rules off (`RULES_OFF`: 0.9.0.dev14's counts before them) and with `theirmega=1` too (0.9.0.dev13's
/// worlds and counts).
#[test]
fn playouts_reach_the_end_of_the_game() {
    let cases = [("", FIXED_REPLACES_15), (DEV15_OFF, FIXED_REPLACES_RULES), (",previewmega=0,theirlead=none,rewardmix=0,seenweight=1", FIXED_REPLACES), (",theirmega=1,previewmega=0,theirlead=none,rewardmix=0,seenweight=1", FIXED_REPLACES_DEV13)];
    let got: Vec<Vec<i64>> = cases.iter().map(|(extra, _)| playouts_end(extra)).collect();
    for ((extra, want), got) in cases.iter().zip(&got) {
        println!("replace fixed {:?}: {:?} (pinned {:?})", extra, got, want);
    }
    assert_eq!(got, cases.iter().map(|c| c.1.to_vec()).collect::<Vec<_>>());
}

fn playouts_end(extra: &str) -> Vec<i64> {
    let ps: Vec<(usize, Battle)> = previews(6, 43).into_iter().enumerate().filter(|(k, _)| PREVIEWS.contains(k)).collect();
    let mut p = LookaheadPlayer::with_scorer(Config::parse(&format!("lookahead@threads=2,previewplayouts=1,previewms=0,previewturns=200,onemega=1{}", extra)).unwrap(), Box::new(env::scorer::Material::default())).unwrap();
    let mut fixed = Vec::new();
    for (i, (k, b)) in ps.iter().enumerate() {
        let k = *k;
        let picks = p.teampreview(b, &mut players::Rng::new(k as u64));
        let n = notes(&mut p);
        let x = n.get("playouts").unwrap();
        let (all, ended, capped, cut, failed) = (int(x, "playouts"), int(x, "ended"), int(x, "turn_cap_hits"), int(x, "cut"), int(x, "failed"));
        fixed.push(int(x, "replace_fixed"));
        println!("preview {}: {} playouts, ended {}, capped {}, cut {}, failed {}, replace fixed {}, positions {}, calls {}, ours missing {}, {} ms", k, all, ended, capped, cut, failed, fixed[i], int(x, "positions"), int(x, "calls"), int(x, "ours_missing"), num(&n, "ms"));
        assert_eq!(ended + capped + cut + failed, all);
        assert_eq!((cut, failed), (0, 0));
        assert!(ended as f64 >= 0.9 * all as f64, "most playouts end the game");
        assert!(int(x, "ours_missing") > 0, "material gives no ours");
        assert_eq!(s(&n, "answered_by"), "scorer");
        assert_eq!(picks_of(&n), picks);
        assert_eq!(arr(x, "left").len(), 2, "the last round's two options");
        assert_eq!(s(x, "stop"), "final_round");
        // every result of a finished game is a win, a loss or a tie on the scale
        for o in arr(x, "options") {
            if let Some(m) = o.get("mean").and_then(|v| v.as_f64()) {
                assert!((-1.0..=1.0).contains(&m));
            }
        }
    }
    let f = fired(&p);
    assert_eq!((f["scorer_playout_previews"], f["scorer_playout_cut"], f["scorer_playout_budget"], f["preview_fallback"]), (3, 0, 0, 0));
    assert!(f["scorer_playout_ours_missing"] > 0 && f["scorer_playouts"] > 0 && f["scorer_playout_calls"] > 0);
    // replace requests where our Battle offered a replacement the engine refused (it had not read the turn's
    // rows yet): the engine's first stood in, counted in the notes and the counts
    assert_eq!(f["scorer_playout_replace_fixed"], fixed.iter().sum::<i64>() as u64);
    fixed
}

/// The previews of `previews(6, 43)` played above.
const PREVIEWS: [usize; 3] = [0, 1, 5];

/// `replace_fixed` of the previews above with the shipped pool of 0.9.0.dev13 and 0.9.0.dev14's default
/// `theirmega` (0.3: other worlds weigh more, so other picks and playouts), the owner's preview rules off.
const FIXED_REPLACES: [i64; 3] = [0, 0, 0];

/// The same with the owner's preview rules on (the default since 7 Dec 2026; `FIXED_REPLACES` with them off).
const FIXED_REPLACES_RULES: [i64; 3] = [0, 1, 0];

/// The same with 0.9.0.dev15's defaults (`rewardmix` 0.1, `seenweight` 5; `FIXED_REPLACES_RULES` with them
/// off, `DEV15_OFF`).
const FIXED_REPLACES_15: [i64; 3] = [0, 2, 0];

/// The same with `theirmega=1`, as at 0.9.0.dev13 (with 0.9.0.dev11's pool, the first two alone: [3, 0],
/// preview 0's 3 playouts failing before the fix)
const FIXED_REPLACES_DEV13: [i64; 3] = [3, 0, 0];

/// Both sides follow the scorer's odds: in the first playout, each of our choices is the action our odds
/// favoured at that position and each of theirs the action their odds favoured whenever it was one of their
/// choices; every playout position is a position of ours at a request or where we are not asked.
#[test]
fn both_sides_follow_the_scorers_odds() {
    let ps = previews(4, 47);
    let (mut ours_checked, mut theirs_checked) = (0, 0);
    for (k, b) in ps.iter().enumerate() {
        let (mut p, seen) = player("lookahead@threads=2,previewplayouts=1,previewms=0,previewturns=12,onemega=1", Script::new(by_option));
        p.teampreview(b, &mut players::Rng::new(k as u64));
        let n = notes(&mut p);
        let t = n.get("playouts").unwrap().get("trace").unwrap().clone();
        let seen = seen.lock().unwrap();
        let decisions = arr(&t, "decisions");
        assert!(!decisions.is_empty());
        for d in &decisions {
            let call = int(d, "call") as usize;
            let bt = &seen[call - 1];
            assert!(call >= 2 && bt.preview && bt.call as usize == call.min(255));
            let i = int(d, "index") as usize;
            let ours = int(d, "ours");
            let mask_actions = bt.fav_ours[i];
            // our odds were one-hot on `mask_actions`: when we had a choice, that is ours
            if ours >= 0 && bt.kinds[i] != 3 {
                assert_eq!(ours, mask_actions as i64, "call {} index {}", call, i);
                ours_checked += 1;
            }
            let theirs = int(d, "theirs");
            if theirs >= 0 {
                let entries: Vec<i64> = arr(d, "their_entries").iter().map(|x| x.as_f64().unwrap() as i64).collect();
                let fav = bt.fav_theirs[i] as i64;
                if entries.contains(&fav) {
                    assert_eq!(theirs, fav, "call {} index {}", call, i);
                    theirs_checked += 1;
                } else {
                    // nothing of theirs favoured: the first choice
                    assert_eq!(theirs, entries[0]);
                }
            }
        }
        for bt in seen.iter().filter(|x| x.call >= 2) {
            assert!(bt.preview && bt.kinds.iter().all(|&k| (1..=3).contains(&k)));
            assert!(bt.positions.iter().all(|q| q.root && q.theirs == -1 && q.parent == -1 && q.ours >= 0));
        }
    }
    println!("our choices checked {}, theirs {}", ours_checked, theirs_checked);
    assert!(ours_checked >= 10 && theirs_checked >= 10);
}

/// Batched: one call per playout turn holding every playout in flight; a round's first call holds all its
/// playouts (options left x worlds per option), its calls only fewer as playouts end; the calls' offsets
/// follow on; the notes' counts are the calls'.
#[test]
fn one_call_per_playout_turn_with_every_playout_in_flight() {
    let ps = previews(2, 53);
    for (k, b) in ps.iter().enumerate() {
        let (mut p, seen) = player("lookahead@threads=2,previewplayouts=1,previewms=0,previewturns=15", Script::new(by_option));
        p.teampreview(b, &mut players::Rng::new(k as u64));
        let n = notes(&mut p);
        let x = n.get("playouts").unwrap().clone();
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].call, 1, "section 2.2's call first");
        let rest = &seen[1..];
        assert_eq!(rest.len() as i64, int(&x, "calls"));
        assert_eq!(rest.iter().map(|b| b.positions.len() as i64).sum::<i64>(), int(&x, "positions"));
        let mut off = seen[0].positions.len() as u32;
        for (c, bt) in rest.iter().enumerate() {
            assert_eq!((bt.call as usize, bt.offset), ((c + 2).min(255), off));
            assert_eq!(bt.worlds, seen[0].worlds, "every world available (all used without a limit)");
            off += bt.positions.len() as u32;
        }
        let mut at = 0;
        for r in arr(&x, "rounds") {
            let calls = int(&r, "calls") as usize;
            let mine = &rest[at..at + calls];
            assert_eq!(mine[0].positions.len() as i64, int(&r, "playouts"), "every playout in the first call of its round");
            assert_eq!(int(&r, "playouts"), int(&r, "options") * int(&r, "worlds_per_option"));
            assert!(mine.windows(2).all(|w| w[1].positions.len() <= w[0].positions.len()));
            assert_eq!(mine.iter().map(|b| b.positions.len() as i64).sum::<i64>(), int(&r, "positions"));
            // each option left plays the same worlds
            let opts: std::collections::BTreeSet<i16> = mine[0].positions.iter().map(|q| q.ours).collect();
            assert_eq!(opts.len() as i64, int(&r, "options"));
            let worlds_of = |o: i16| {
                let mut w: Vec<u16> = mine[0].positions.iter().filter(|q| q.ours == o).map(|q| q.world).collect();
                w.sort();
                w
            };
            let w0 = worlds_of(*opts.iter().next().unwrap());
            assert!(opts.iter().all(|&o| worlds_of(o) == w0));
            at += calls;
        }
        assert_eq!(at, rest.len());
        println!("preview {}: rounds {}", k, arr(&x, "rounds").iter().map(|r| format!("{}x{}={} in {} calls", int(r, "options"), int(r, "worlds_per_option"), int(r, "playouts"), int(r, "calls"))).collect::<Vec<_>>().join(", "));
    }
}

/// Halving by hand, and the turn cap: with `previewturns=1` every playout is cut after one turn and takes
/// the scorer's value there, 0.01 x its option; so each round keeps the upper half (rounded up) of the
/// options left by index, the worlds per option double (no time limit: 4, 8, ...), and the last option wins.
#[test]
fn halving_keeps_the_better_half_and_the_cap_takes_the_value() {
    let b = &previews(1, 59)[0];
    let (mut p, seen) = player("lookahead@threads=2,previewplayouts=1,previewms=0,previewturns=1", Script::new(by_option));
    let picks = p.teampreview(b, &mut players::Rng::new(1));
    let n = notes(&mut p);
    let x = n.get("playouts").unwrap().clone();
    let opts = arr(&n, "options");
    let nopt = opts.len();
    assert_eq!(nopt, 60);
    let rounds = arr(&x, "rounds");
    let mut left: Vec<usize> = (0..nopt).collect();
    let mut k = 4;
    let seen = seen.lock().unwrap();
    let mut at = 1;
    for (ri, r) in rounds.iter().enumerate() {
        assert_eq!((int(r, "options") as usize, int(r, "worlds_per_option") as usize), (left.len(), k));
        let calls = int(r, "calls") as usize;
        for bt in &seen[at..at + calls] {
            assert!(bt.positions.iter().all(|q| left.contains(&(q.ours as usize))), "only the options left play");
        }
        at += calls;
        // the better half by hand: the highest indices; the last round's options are the options left
        if ri + 1 < rounds.len() {
            let keep = left.len().div_ceil(2);
            left = left[left.len() - keep..].to_vec();
            k *= 2;
        }
    }
    assert_eq!(rounds.len(), 6, "60, 30, 15, 8, 4, 2");
    assert_eq!(left, vec![nopt - 2, nopt - 1]);
    assert_eq!(s(&x, "stop"), "final_round");
    assert_eq!(arr(&x, "left").iter().map(|v| v.as_f64().unwrap() as usize).collect::<Vec<_>>(), left);
    assert_eq!(int(&x, "chosen") as usize, nopt - 1);
    assert_eq!(s(&x, "chosen_by"), "playouts");
    assert_eq!(int(&n, "chosen") as usize, nopt - 1);
    assert_eq!(picks, picks_of(&opts[nopt - 1]));
    assert_eq!(int(&x, "turn_cap_hits"), int(&x, "playouts"), "every playout cut at the cap");
    assert_eq!(int(&x, "ended") + int(&x, "failed") + int(&x, "cut"), 0);
    for (o, r) in arr(&x, "options").iter().enumerate() {
        if int(r, "results") > 0 {
            let want = 0.01 * o as f32;
            for kk in ["mean", "worst", "score"] {
                assert!((num(r, kk) - want as f64).abs() < 1e-6, "option {} {} {}", o, kk, num(r, kk));
            }
        }
    }
    assert_eq!(fired(&p)["scorer_playout_capped"] as i64, int(&x, "playouts"));
}

/// Ties and no result keep section 2.2's pick: values all equal (a tie everywhere) give section 2.2's pick
/// (`chosen_by` "turn_one", reason "tie"); playout values that are not finite (no result) too, reason "no
/// result".
#[test]
fn ties_and_no_result_keep_section_2_2s_pick() {
    let ps = previews(3, 61);
    fn nan_after_one(p: &Position, call: u8) -> f32 {
        if call == 1 {
            0.01 * p.ours as f32
        } else {
            f32::NAN
        }
    }
    for (f, why) in [(zero as fn(&Position, u8) -> f32, "tie"), (nan_after_one, "no result")] {
        for (k, b) in ps.iter().enumerate() {
            let (mut p0, _) = player("lookahead@threads=2,previewms=0", Script::new(f));
            let want = p0.teampreview(b, &mut players::Rng::new(k as u64));
            let n0 = notes(&mut p0);
            let (mut p, _) = player("lookahead@threads=2,previewplayouts=1,previewms=0,previewturns=1", Script::new(f));
            let got = p.teampreview(b, &mut players::Rng::new(k as u64));
            let n = notes(&mut p);
            let x = n.get("playouts").unwrap();
            assert_eq!(got, want, "{}", why);
            assert_eq!((s(x, "chosen_by"), s(x, "reason")), ("turn_one".to_string(), why.to_string()));
            assert_eq!(int(x, "chosen"), int(&n0, "chosen"));
            assert_eq!(int(x, "turn_one_chosen"), int(&n0, "chosen"));
            assert_eq!(s(&n, "answered_by"), "scorer");
            if why == "no result" {
                assert_eq!(int(x, "failed"), int(x, "playouts"));
                assert_eq!(arr(x, "rounds").len(), 1, "no result: nothing to halve by but section 2.2's scores");
            }
        }
    }
}

/// With `previewms=0` and a seed a preview by playouts is a pure function of the Battle and the options: two
/// players give equal picks, notes (but the times) and batches.
#[test]
fn playouts_without_a_time_limit_are_deterministic() {
    let ps = previews(2, 67);
    let run = |seed: u64| {
        let (mut p, seen) = player(&format!("lookahead@threads=2,previewplayouts=1,previewms=0,previewturns=20,onemega=1,seed={}", seed), Script::new(|q, c| ((q.ours as u32 * 7 + q.world as u32 * 13 + c as u32) % 17) as f32 / 17.0 - 0.5));
        let mut out = Vec::new();
        for (k, b) in ps.iter().enumerate() {
            let picks = p.teampreview(b, &mut players::Rng::new(k as u64));
            out.push((picks, timeless(&notes(&mut p)).to_string()));
        }
        let s = seen.lock().unwrap().clone();
        (out, s)
    };
    let (a, sa) = run(5);
    let (b, sb) = run(5);
    assert_eq!(a, b);
    assert_eq!(sa, sb);
    let (c, _) = run(6);
    assert_ne!(a, c, "another seed draws other worlds");
}

/// The time limit bounds the whole preview, the scorer's time included: a scorer that spends a known time
/// per position and per call; every preview within `previewms` and a tolerance, and the rounds stop (or are
/// not started) rather than overrun.
#[test]
fn the_time_limit_holds() {
    let ps = previews(3, 71);
    for (ms, spin) in [(1500u64, (0.02, 1.0)), (3000, (0.1, 2.0))] {
        let mut sc = Script::new(by_option);
        sc.spin = spin;
        let (mut p, _) = player(&format!("lookahead@threads=2,previewplayouts=1,previewms={}", ms), sc);
        for (k, b) in ps.iter().enumerate() {
            let t = Instant::now();
            p.teampreview(b, &mut players::Rng::new(k as u64));
            let took = t.elapsed().as_secs_f64() * 1000.0;
            let n = notes(&mut p);
            let x = n.get("playouts").unwrap();
            println!(
                "previewms {} spin {:?}: {:.0} ms, rounds {}, playouts {}, positions {}, calls {}, stop {}, left {}",
                ms,
                spin,
                took,
                arr(x, "rounds").iter().map(|r| format!("{}x{}{}", int(r, "options"), int(r, "worlds_per_option"), if r.get("stopped") == Some(&Json::Bool(true)) { "(stopped)" } else { "" })).collect::<Vec<_>>().join(" "),
                int(x, "playouts"),
                int(x, "positions"),
                int(x, "calls"),
                s(x, "stop"),
                arr(x, "left").len()
            );
            assert!(took <= ms as f64 * 1.05 + 50.0, "{} ms over previewms {}", took, ms);
            assert!(!arr(x, "rounds").is_empty(), "at least one round fits");
            assert_eq!(s(&n, "answered_by"), "scorer");
        }
    }
}

/// A scorer that fails or panics in the playouts: section 2.2's pick answers, counted as a preview fallback
/// and a failed preview call, with its cause; failing in section 2.2's call: the matchup preview, as before.
#[test]
fn a_failing_scorer_falls_back_to_section_2_2s_pick() {
    let ps = previews(2, 73);
    for (fail, panic) in [(2u8, 0u8), (5, 0), (0, 3)] {
        let mut sc = Script::new(by_option);
        sc.fail_from = fail;
        sc.panic_from = panic;
        let (mut p, _) = player("lookahead@threads=2,previewplayouts=1,previewms=0,previewturns=10", sc);
        for (k, b) in ps.iter().enumerate() {
            let (mut p0, _) = player("lookahead@threads=2,previewms=0", Script::new(by_option));
            let want = p0.teampreview(b, &mut players::Rng::new(k as u64));
            let got = p.teampreview(b, &mut players::Rng::new(k as u64));
            assert_eq!(got, want);
            let n = notes(&mut p);
            assert_eq!(s(&n, "answered_by"), "fallback");
            let why = s(&n, "reason");
            let expect = if panic > 0 { "preview: playouts: panic in the preview playouts: scripted panic" } else { "preview: playouts: scorer: scripted failure" };
            assert!(why.starts_with(expect), "{}", why);
            assert_eq!(p.fallback_reason(), Some(why.as_str()));
            assert_eq!(picks_of(&n), want);
            if panic == 0 {
                let x = n.get("playouts").unwrap();
                assert_eq!(s(x, "stop"), "scorer_error");
                assert_eq!(s(x, "reason"), "scorer: scripted failure");
            }
        }
        let f = fired(&p);
        assert_eq!((f["preview_fallback"], f["scorer_preview_errors"], f["fallback"]), (2, 2, 0));
    }
    // section 2.2's call fails: the matchup preview
    let mut sc = Script::new(by_option);
    sc.fail_from = 1;
    let (mut p, _) = player("lookahead@threads=2,previewplayouts=1,previewms=0", sc);
    for b in &ps {
        let mut plain = LookaheadPlayer::new(Config::parse("lookahead@threads=2").unwrap());
        assert_eq!(p.teampreview(b, &mut players::Rng::new(1)), plain.teampreview(b, &mut players::Rng::new(1)));
        assert!(s(&notes(&mut p), "reason").starts_with("preview: scorer: scripted failure"));
    }
    assert_eq!(fired(&p)["scorer_playout_previews"], 0);
}

/// The options: `previewplayouts` 0|1 and `previewturns` 1..200.
#[test]
fn the_options_parse() {
    let c = Config::parse("lookahead@threads=2,previewplayouts=1,previewturns=25").unwrap();
    assert!(c.previewplayouts && c.previewturns == 25);
    let d = Config::parse("lookahead@threads=2").unwrap();
    assert!(!d.previewplayouts && d.previewturns == 40 && d.previewms == 5000);
    for bad in ["previewplayouts=2", "previewturns=0", "previewturns=201"] {
        assert!(Config::check(&format!("lookahead@threads=2,{}", bad)).is_err(), "{}", bad);
    }
}
