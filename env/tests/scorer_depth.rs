//! lookahead with a scorer searching deeper than one turn (contracts/SCORER.md 0.4).

mod common;

/// Every turn and replace Battle (more than one legal action) of `games` games of tower against max damage,
/// with the request kind; and every request of the first seat's player in order (for the history).
fn golden_battles(games: u64, seed: u64) -> Vec<(battle::Battle, battle::ReqKind, bool)> {
    use env::batch::preview_action;
    use env::teams::TeamMode;
    use env::{BatchEnv, EnvConfig, Picker, RequestKind};
    let cfg = EnvConfig { games: 1, seed, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: false, keep_records: false, auto_locked: true, replace_before_rows: true, pickers: [Picker::Manual; 2] };
    let mut env = BatchEnv::new(std::sync::Arc::new(common::pool()), cfg);
    let mut ps = [env::builtin::by_name("tower").unwrap(), env::builtin::by_name("max_damage").unwrap()];
    let mut out = vec![];
    let mut rng = players::Rng::new(seed);
    let mut lg = Vec::new();
    while env.games_done < games {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let b = *env.battle(0, seat);
        let act = match p.kind {
            RequestKind::Preview => preview_action(ps[seat].teampreview(&b, &mut rng)).unwrap(),
            k => {
                let rk = if k == RequestKind::Replace { battle::ReqKind::Replace } else { battle::ReqKind::Turn };
                if seat == 0 {
                    out.push((b, rk, battle::legal(&b, rk).count() > 1));
                }
                ps[seat].choose_move(&b, rk, &mut rng) as u16
            }
        };
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    out
}

/// Material, hashing every batch it is given: its positions' fields of contract 0.3 and all arrays.
struct GoldenRec {
    m: env::scorer::Material,
    h: std::sync::Arc<std::sync::Mutex<u64>>,
}

fn golden_mix(h: u64, x: u64) -> u64 {
    (h ^ x).wrapping_mul(0x100000001b3).rotate_left(17)
}

impl env::scorer::Scorer for GoldenRec {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn history(&self) -> usize {
        self.m.history
    }
    fn score(&mut self, b: &env::scorer::Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        let mut h = *self.h.lock().unwrap();
        for p in &b.positions {
            for x in [p.world as u64, p.root as u64, p.root_index as u64, p.ours as u64, p.theirs as u64, p.our_action as u64, p.their_action as u64, p.history as u64, p.after as u64, p.between as u64, p.prev as u64] {
                h = golden_mix(h, x);
            }
        }
        let o = &b.obs;
        for x in o.rows.iter().chain(&o.field).chain(&o.last).chain(&o.opp_prior) {
            h = golden_mix(h, x.to_bits() as u64);
        }
        macro_rules! ints {
            ($($a:expr),*) => {$(for x in $a.iter() { h = golden_mix(h, *x as u64); })*};
        }
        ints!(o.row_ids, o.last_ids, o.mask, o.opp_preview, o.opp_preview_seen, o.kind);
        *self.h.lock().unwrap() = h;
        self.m.score(b, values, odds)
    }
}

/// A digest of the depth-1 search with the material scorer over `games` games' decisions: every batch, and
/// per decision the actions, every world's odds, matrix, scores and value, the final scores and the steps.
fn golden_digest(name: &str, games: u64, seed: u64) -> (u64, usize) {
    use env::lookahead::{Config, LookaheadPlayer};
    let h = std::sync::Arc::new(std::sync::Mutex::new(0u64));
    let mut p = LookaheadPlayer::with_scorer(Config::parse(name).unwrap(), Box::new(GoldenRec { m: env::scorer::Material { history: 3 }, h: h.clone() })).unwrap();
    let mut n = 0;
    for (k, (b, kind, many)) in golden_battles(games, seed).iter().enumerate() {
        p.record(b, *kind);
        if !*many {
            continue;
        }
        let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
        n += 1;
        let mut d = *h.lock().unwrap();
        let f = |x: f64| x.to_bits();
        for a in &an.actions {
            d = golden_mix(d, *a as u64);
        }
        for s in &an.scores {
            d = golden_mix(d, s.map_or(7, f));
        }
        for r in &an.runs {
            for x in r.odds.iter().chain(r.matrix.iter().flatten()) {
                d = golden_mix(d, f(*x));
            }
            for s in &r.scores {
                d = golden_mix(d, s.map_or(7, f));
            }
            d = golden_mix(d, r.value.map_or(7, f));
        }
        let sd = an.scored.as_ref().unwrap();
        d = golden_mix(d, sd.positions as u64 * 31 + sd.ended as u64 + an.steps * 1000 + an.depth as u64);
        *h.lock().unwrap() = d;
    }
    let d = *h.lock().unwrap();
    (d, n)
}

// ---------------------------------------------------------------------------------------------------------
// The search with a scorer at depth 2 and up (contracts/SCORER.md 0.4).

use battle::ReqKind;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::State;
use cg_engine::sim::{Choice, Kind, MonSpec};
use env::batch::{auto_choice, battle_options, choice_of, each_turn_action};
use env::lookahead::{Config, LookaheadPlayer, MAX_AFTER};
use env::observe::ObsArrays;
use env::scorer::{blended, end_value, leaf, observe, observe_request, reply_odds, root_views_in, world_team, Batch, Material, Position, Scorer};
use env::teams::mix;
use env::views::Views;
use std::sync::{Arc, Mutex};

/// The depth-1 digests for `GOLDEN_CASES`. The third (one world) is 0.9.0.dev6's: complete builds replaced
/// the fixed fill of one world (an item, an ability, a nature and points, four moves; dev4's, commit aa150c6,
/// was 0x56eb986301539311). The two cases with worlds are 0.9.0.dev9's: the worlds' builds are drawn by the
/// stratified draw (`worlds::Strata`, pcsa request M) in place of the exponential race, so other builds are
/// searched (dev4 to dev8 gave 0xef7c7623a21e4952 and 0x27928db83346f780); the search itself is unchanged
/// (the one-world case, which draws no build, keeps its digest). All three are 0.9.0.dev11's, on its shipped
/// pool (874 teams and 144 dated ladder teams of pcsa bebd4a0: other games, another build table) and with its
/// world quality (the Sitrus Berry and Focus Sash facts exclude builds and steer the fill's item in the one
/// world; Item Clause replaces an item where it was dropped). `WORLDS_OFF_GOLDEN`: with
/// `berry=0,sash=0,clause=0` the shipped pool's values without the world quality come back. On the 874 teams
/// alone: (0xddacabf784fced1f, 207), (0xe6033850c059d34b, 108) and (0xbd687558d4536b61, 109) as named, and
/// with the options off dev9 and dev10's (0xc523b9a8d1732b9e, 207), (0x70d808351e395aea, 108) and
/// (0x5172ee5b9bb7b83b, 109). With pcsa's 1bfb9a1 export of the ladder teams and the options off they were
/// (0x9a432d56cd2c4801, 227), (0x1df332a7a6b83501, 113) and (0xabf4aec917a2f1a4, 107). On the shipped pool
/// the one-world case digested the same with the options off (no fact or replacement changed its search).
/// Re-pinned for 0.9.0.dev13's shipped pool (874 teams with 42 sets repaired and 153 dated ladder teams of
/// pcsa 61dc7f7: other games, another build table), on which the one-world case differs with the options off;
/// 0.9.0.dev11's pool still gives (0xc94f4a82291c338b, 227), (0xf1a6f7a79b5b3099, 104) and
/// (0xb5ede91d8ef078ab, 104).
const GOLDEN: &[(u64, usize)] = &[(0xe0d99181a5ecaa7e, 197), (0x5f5b76cc54e362f4, 97), (0x1563de38a16239b4, 97)];

/// `GOLDEN_CASES` on the shipped pool with the options that turn off what 0.9.0.dev11 added to the worlds
/// (`berry=0,sash=0,clause=0`; `keepswitches=0` too, which changes nothing at depth 1): the digests of the
/// shipped pool before the world quality and contract 0.7 (commit f1c2fa1; on 0.9.0.dev11's pool
/// (0xb3672cb831f7a9ad, 227), (0x753bc1280cf4cb2f, 104) and (0xb5ede91d8ef078ab, 104)).
const WORLDS_OFF_GOLDEN: &[(u64, usize)] = &[(0x7a52cf3f4e2a3e38, 197), (0x528932b26376db46, 97), (0xd344c458fc373490, 97)];

const GOLDEN_CASES: &[(&str, u64, u64)] = &[("lookahead@threads=2", 30, 5), ("lookahead@threads=2,worlds=2,samples=2", 15, 6), ("lookahead@threads=2,worlds=1,unseen=1,blend=0.5,rowsfirst=1", 15, 7)];

/// The depth-1 digests of `GOLDEN_CASES` with `cache=1` (contract 0.7: a position found again in a world,
/// on the same line of `between` positions, is asked once: fewer positions in the batches, the same scores),
/// on the shipped pool with the world quality. On the 874 teams with `berry=0,sash=0,clause=0` (contract 0.7
/// alone): (0xe807cf078afbc222, 207), (0xdc239daa09fd11dd, 108) and (0x80c720833ebe4e54, 109). On 0.9.0.dev11's
/// pool: (0x1f5bf73d89124608, 227), (0xbd0ace72dd81c9ce, 104) and (0x53d4900d6de085c6, 104).
const GOLDEN_CACHED: &[(u64, usize)] = &[(0xc78ef01fdd21e69f, 197), (0xe3a8a06ed386ab23, 97), (0x7617f56af6442ca2, 97)];

/// `GOLDEN` and `GOLDEN_CACHED` are the values without the evidence of 0.9.0.dev13, now with it off
/// (`DEV13_OFF`); `GOLDEN_13` and `GOLDEN_CACHED_13` are those with it on (the default), on 0.9.0.dev13's
/// shipped pool. On 0.9.0.dev12's pool (the evidence branch's pins, which this code still gives there):
/// `GOLDEN_13` (0x7367880f243f5dd2, 227), (0x5b5f78a7fb1f2efc, 104), (0xf7582c784cb98f11, 104);
/// `GOLDEN_CACHED_13` (0x2c47b9aca7a1a5a8, 227), (0xdd113f6aea826476, 104), (0x58d930da125a77c8, 104).
/// Since 0.9.0.dev14 `GOLDEN_13` and `GOLDEN_CACHED_13` need `theirmega=1` (`DEV14_OFF`), and `DEV13_OFF`
/// carries it too.
/// Since 7 Dec 2026 both also carry the owner's preview rules off (`previewmega=0,theirlead=none`, as
/// `theirmega=1` was added; the digests here search turns only, so they do not move), and since 0.9.0.dev15
/// `rewardmix=0,seenweight=1` (`DEV15_OFF`).
const DEV13_OFF: &str = "speed_one=0,scarf=0,speedhp=0,damage=0,theirmega=1,previewmega=0,theirlead=none,rewardmix=0,seenweight=1";
/// 0.9.0.dev14's `theirmega` off (its default is 0.3): 0.9.0.dev13's digests.
const DEV14_OFF: &str = "theirmega=1,previewmega=0,theirlead=none,rewardmix=0,seenweight=1";
/// 0.9.0.dev15's defaults off (`rewardmix` 0.1 and `seenweight` 5 back to 0 and 1): 0.9.0.dev14's digests
/// (`GOLDEN_14`, `GOLDEN_CACHED_14`).
///
/// Every digest here re-pinned for 0.9.0.dev15's shipped pool (874 teams, 352 pcsa-ladder teams with build
/// alternatives and brings, 26 op.gg teams at weight 3: other games, another build table); with
/// `DEV15_OFF` none of 0.9.0.dev14's values comes back on it. On it the one-world case digests the same
/// with `DEV13_OFF` as without. On 0.9.0.dev13's pool (as through 0.9.0.dev14): `GOLDEN`
/// (0x74de4a48bbde4d78, 205), (0x096bad0620ee9b8e, 99), (0x915c317480403dad, 107); `GOLDEN_CACHED`
/// (0x455a2632050eae33, 205), (0x21d90d4c8e8c36c3, 99), (0x1b82a0a7bdb72d3f, 107); `WORLDS_OFF_GOLDEN`
/// (0x326240e39fbef769, 205), (0x4b8e1f0003ff38c2, 99), (0xf00adbe311fe3291, 107); `GOLDEN_13`
/// (0xe406fe6adcd304fa, 205), (0x1d1b7cc234614790, 99), (0x3d94f3218b49a8fb, 107); `GOLDEN_CACHED_13`
/// (0x87482c21c4a0e29d, 205), (0xd0534c794b60d815, 99), (0x4f815b7cc741da1a, 107); `GOLDEN_14`
/// (0x3c4f63ba884dd9e2, 205), (0x9a7422b9c03a28f3, 99), (0x3d94f3218b49a8fb, 107); `GOLDEN_CACHED_14`
/// (0x2e1f00f79c917a93, 205), (0x3013d95d845d8620, 99), (0x4f815b7cc741da1a, 107).
///
/// Every digest here re-pinned for 0.9.0.dev17's pool (1,385 teams: 869 plain, 490 pcsa-ladder teams, 26
/// op.gg teams; other games: 191, 114 and 104 decisions; another build table; every value the same on one
/// thread and on three or four); the one-world case digests the same with `DEV13_OFF`, `DEV14_OFF` and
/// `DEV15_OFF`. On 0.9.0.dev15's pool (1,252 teams): `GOLDEN` (0x040e501b8eb40bc1, 205), (0xaa55245df9feeeb9,
/// 104), (0xbf16e81273f32cd2, 101); `GOLDEN_CACHED` (0x4934242d56be9568, 205), (0xaf0958d2771b2b7f, 104),
/// (0x3db6fffa83186629, 101); `WORLDS_OFF_GOLDEN` (0xba469181e429bf49, 205), (0x0359ae2ef3e32e0f, 104),
/// (0xc777ff8abc5b2385, 101); `GOLDEN_13` (0xaef42edbe86744ad, 205), (0x175d4e067fe5f73b, 104),
/// (0xbf16e81273f32cd2, 101); `GOLDEN_CACHED_13` (0xd2772f426af5e690, 205), (0x8e873ceac5666b80, 104),
/// (0x3db6fffa83186629, 101); `GOLDEN_14` (0x6d326002a02aed13, 205), (0xa44da66e48b2337d, 104),
/// (0xbf16e81273f32cd2, 101); `GOLDEN_CACHED_14` (0x893241c27a705183, 205), (0xa546d423180427a4, 104),
/// (0x3db6fffa83186629, 101); `GOLDEN_15` (0x9d1535ffbf22a585, 205), (0x835b4c6beffb2d47, 104),
/// (0x7363aa9ea7f62971, 101); `GOLDEN_CACHED_15` (0xd4c430cc3a30286d, 205), (0x3459eff266def715, 104),
/// (0xf4dc90a36a9dfd02, 101).
///
/// Every digest here re-pinned with 0.9.0.dev18's belief fixes (other searches, the same decisions; with the
/// evidence and world options off too). 0.9.0.dev17's: `GOLDEN` (0x66a7fb812c0eee97, 191),
/// (0x238e01823632aca5, 114), (0x5d38528378fd7e51, 104); `GOLDEN_CACHED` (0x528819f66b0275c5, 191),
/// (0x9df94e0ca0a7eeeb, 114), (0x9b5d75631e50864e, 104); `WORLDS_OFF_GOLDEN` (0xb3606f01b50970f8, 191),
/// (0x3fb6c6876b515d7d, 114), (0x6c385b83d1191740, 104); `GOLDEN_13` (0xe1b40fafd337bb9d, 191),
/// (0x46af4dacbf133942, 114), as `GOLDEN`; `GOLDEN_CACHED_13` (0xbe8a238f1d39c8a5, 191), (0xef85fd16194f5780,
/// 114), as `GOLDEN_CACHED`; `GOLDEN_14` (0x7a70722768a11b59, 191), (0x4adf4774e2c6f39e, 114), as `GOLDEN`;
/// `GOLDEN_CACHED_14` (0xe17124f8290b72bf, 191), (0x09771459645a2f45, 114), as `GOLDEN_CACHED`; `GOLDEN_15`
/// (0x1f8d7f76681cb7ae, 191), (0x7cfb6168084703d5, 114), (0x67eaee7660a61270, 104); `GOLDEN_CACHED_15`
/// (0xf247c85c1f19307a, 191), (0x8fe38d65f73ac88b, 114), (0x3ad4ed18b2705e02, 104).
///
/// Every digest here re-pinned for 0.9.0.dev21's pool (1,885 teams: 869 plain, 990 pcsa-ladder teams, 26 op.gg
/// teams; other games: 197, 97 and 97 decisions; another build table; every value the same on one thread and on
/// three or four). On it the one-world case digests the same with `DEV14_OFF` and `DEV15_OFF`, not with
/// `DEV13_OFF` (the evidence moves it), as on 0.9.0.dev20's pool (1,550 teams): `GOLDEN` (0x726549f8f3d77030,
/// 228), (0x06c627eab101a69c, 108), (0x99e61c564ab4ab5d, 104); `GOLDEN_CACHED` (0x01072d6726291cf1, 228),
/// (0x36e750ac27644960, 108), (0x1345475ae2cd9891, 104); `WORLDS_OFF_GOLDEN` (0xb3747efbdc8e12cc, 228),
/// (0x68f9778958cf3c15, 108), (0x4dfe95f7e5301710, 104); `GOLDEN_13` (0x7879845d3619be3d, 228),
/// (0x47a308d99745787a, 108), (0x681a3d0465d9df9b, 104); `GOLDEN_CACHED_13` (0xfbe21586173c4e43, 228),
/// (0x819ca5e56668e47f, 108), (0x21d335479c3fef94, 104); `GOLDEN_14` (0x7be09eb709ca14da, 228),
/// (0x4cfd3e5d667b8a36, 108), (0x681a3d0465d9df9b, 104); `GOLDEN_CACHED_14` (0x17b74a256f8f3e5b, 228),
/// (0xc509a4a524ee2cad, 108), (0x21d335479c3fef94, 104); `GOLDEN_15` (0x1e88303792f14813, 228),
/// (0x8b8b1ba1b17330b9, 108), (0xabee4bc48eeaeb5d, 104); `GOLDEN_CACHED_15` (0xc27352dbefc96e02, 228),
/// (0xe08a1894dda16a0a, 108), (0xc49ecd66298630de, 104). On 0.9.0.dev17's pool (1,385 teams), with 0.9.0.dev18's
/// belief fixes: `GOLDEN` (0xcdf3212571625e8a, 191), (0x2237d37b6dbcef0d, 114), (0xcf3acccb4c521b3d, 104);
/// `GOLDEN_CACHED` (0x9b90d13e8b51b61c, 191), (0xc9b92904106e08b7, 114), (0x06828295988bda80, 104);
/// `WORLDS_OFF_GOLDEN` (0x5377e418a98c92a4, 191), (0x591ac5af271468bf, 114), (0xf8d6c95ff8328c56, 104);
/// `GOLDEN_13` (0x533edea4240dd06e, 191), (0xca5a3062eac25c9e, 114), as `GOLDEN`; `GOLDEN_CACHED_13`
/// (0x148feb79a5e58c20, 191), (0x1b7a9098ad7d9d51, 114), as `GOLDEN_CACHED`; `GOLDEN_14` (0x14aec5a5bb683e3a,
/// 191), (0x8913e4f888210414, 114), as `GOLDEN`; `GOLDEN_CACHED_14` (0xbc3503f5c97db2dc, 191),
/// (0x20b9984eaa68ad8e, 114), as `GOLDEN_CACHED`; `GOLDEN_15` (0xc122fca81037f9ec, 191), (0x2f4939f63fefdc6b,
/// 114), (0x77418bfa022328da, 104); `GOLDEN_CACHED_15` (0xf3f78c64e9a6178b, 191), (0xe09bc792ba4a6f2e, 114),
/// (0xe7324fea4fbe3623, 104).
const DEV15_OFF: &str = "rewardmix=0,seenweight=1";
/// The one-world case moves too: its fill reads the one-sided speed facts and puts freed points into HP
/// (on 0.9.0.dev13's pool; on 0.9.0.dev15's it does not move).
const GOLDEN_13: &[(u64, usize)] = &[(0x86e05ecaef57a924, 197), (0xc2b0263215ef136c, 97), (0x0997bf274b238eb3, 97)];
const GOLDEN_CACHED_13: &[(u64, usize)] = &[(0xf0598b11fd7bedd2, 197), (0x2145734b986096dd, 97), (0x41340624da6338a0, 97)];
/// `GOLDEN_13` and `GOLDEN_CACHED_13` with 0.9.0.dev14's default `theirmega` 0.3: the two cases with worlds
/// move (the worlds without exactly one Mega Stone holder weigh less); the one-world case is not weighted.
const GOLDEN_14: &[(u64, usize)] = &[(0xb5dc61929ac34a9e, 197), (0x9a85c1b9c6d0b344, 97), (0x0997bf274b238eb3, 97)];
const GOLDEN_CACHED_14: &[(u64, usize)] = &[(0x23cee726eb0812ee, 197), (0xc57b3c08c14a6f9e, 97), (0x41340624da6338a0, 97)];
/// `GOLDEN_14` and `GOLDEN_CACHED_14` with 0.9.0.dev15's default `rewardmix` 0.1 (each line end's value 10%
/// the line's built-in reward: other scores, other games); with `rewardmix=0` (`DEV15_OFF`) the `*_14` values.
///
/// Every digest in this file re-pinned 7 Dec 2026 to what d96ed56 gives (commit 2af6f4b's code): the
/// values pinned with 0.9.0.dev15 were not what its committed code gives (the same decision counts, other
/// search values, every option set alike; old values in the commit that re-pinned them).
/// The one-world case (`rowsfirst=1`) moved again with the Battle's Emergency Exit / Wimp Out fix (the Ability
/// row takes the holder out; at d96ed56 0xa8c0ab3cbc963d8b in `GOLDEN`, `GOLDEN_13`, `GOLDEN_14`,
/// 0x9582f2a7b541a957 cached, 0xe969255e3a11988a and 0xa79ba4eab9f07b8c with the defaults, 0x97c7cd5f582ed8f7
/// with the world options off): only its search builds its views with the rows first (a replace request sees
/// the rows of its turn), so only it scores Battles between such a row and the replacement's `enter`; the two
/// live-order cases meet the same rows (thousands, in the worlds searched) and do not move.
const GOLDEN_15: &[(u64, usize)] = &[(0xe3aa029aeb7572ab, 197), (0x2b1f9f808365deb5, 97), (0xfa6cb50f5e1b89ce, 97)];
const GOLDEN_CACHED_15: &[(u64, usize)] = &[(0x1903954ad8188d69, 197), (0xcf9d75e1d7119e28, 97), (0xf2102330860ffd5a, 97)];

/// `name` with options added.
fn with(name: &str, extra: &str) -> String {
    format!("{}{}{}", name, if name.contains('@') { "," } else { "@" }, extra)
}

/// Depth 1 is the search of 0.9.0.dev4 bit for bit (with 0.9.0.dev9's draws of the worlds' builds): every batch (its positions' 0.3 fields and arrays), the
/// odds, matrices, scores, values, positions and steps, over three configurations' decisions; since
/// contract 0.7 on one thread or three (`keepswitches` changes nothing at depth 1), and with `cache=1` the
/// digests of `GOLDEN_CACHED`.
#[test]
fn depth_one_is_unchanged() {
    let mut bad = Vec::new();
    let cases = [
        ("threads=1".to_string(), GOLDEN_15),
        ("threads=3".to_string(), GOLDEN_15),
        ("cache=1,threads=1".to_string(), GOLDEN_CACHED_15),
        ("cache=1,threads=4".to_string(), GOLDEN_CACHED_15),
        (format!("{},threads=1", DEV15_OFF), GOLDEN_14),
        (format!("{},cache=1,threads=4", DEV15_OFF), GOLDEN_CACHED_14),
        (format!("{},threads=1", DEV14_OFF), GOLDEN_13),
        (format!("{},cache=1,threads=4", DEV14_OFF), GOLDEN_CACHED_13),
        (format!("{},threads=1", DEV13_OFF), GOLDEN),
        (format!("{},threads=3", DEV13_OFF), GOLDEN),
        (format!("{},cache=1,threads=1", DEV13_OFF), GOLDEN_CACHED),
    ];
    for (extra, want) in cases {
        let got: Vec<(u64, usize)> = GOLDEN_CASES.iter().map(|(name, games, seed)| golden_digest(&with(name, &extra), *games, *seed)).collect();
        for ((name, _, _), got) in GOLDEN_CASES.iter().zip(&got) {
            println!("{} -> {:#018x} over {} decisions", with(name, &extra), got.0, got.1);
        }
        for (((name, _, _), got), want) in GOLDEN_CASES.iter().zip(&got).zip(want) {
            if got != want {
                bad.push(with(name, &extra));
            }
        }
    }
    assert!(bad.is_empty(), "{:?}", bad);
}

/// With the Sitrus Berry and Focus Sash checks and the Item Clause replacement off (and `keepswitches=0`),
/// depth 1 gives the digests without them (on the 874 teams alone 0.9.0.dev10's), on one thread and on
/// three: nothing else changed.
#[test]
fn depth_one_with_the_world_options_off_is_as_before() {
    let mut bad = Vec::new();
    for t in ["threads=1", "threads=3"] {
        for ((name, games, seed), want) in GOLDEN_CASES.iter().zip(WORLDS_OFF_GOLDEN) {
            let off = with(name, &format!("berry=0,sash=0,clause=0,keepswitches=0,{},{}", DEV13_OFF, t));
            let got = golden_digest(&off, *games, *seed);
            println!("{} -> {:#018x} over {} decisions", off, got.0, got.1);
            if &got != want {
                bad.push(off);
            }
        }
    }
    assert!(bad.is_empty(), "{:?}", bad);
}

/// `innerblend`, `rootmargin` and `rootmax` (contract 0.7.2) change nothing at depth 1: nothing is backed up
/// below the root and the root is not pruned. `rewardmix=0` (0.9.0.dev15, with any `rewardscale`) is the
/// search before it bit for bit (`GOLDEN_14`; the default 0.1 gives `GOLDEN_15`).
#[test]
fn depth_one_ignores_the_new_options() {
    let (name, games, seed) = GOLDEN_CASES[1];
    let got = golden_digest(&with(name, "innerblend=0.2,rootmargin=1,rootmax=11,threads=1"), games, seed);
    assert_eq!(got, GOLDEN_15[1]);
    for extra in ["rewardmix=0,seenweight=1,threads=1", "rewardmix=0,rewardscale=3,seenweight=1,threads=1"] {
        assert_eq!(golden_digest(&with(name, extra), games, seed), GOLDEN_14[1], "{}", extra);
    }
}

fn dummy() -> Position {
    Position { world: 0, root: false, root_index: 0, ours: -1, theirs: -1, our_action: -1, their_action: -1, history: false, after: 0, between: false, prev: -1, level: 0, parent: -1 }
}

/// Material's value (NaN when not finite) and odds for one position, its arrays written by `fill`.
fn material_one(fill: impl FnOnce(&mut ObsArrays)) -> (f64, [f32; 14]) {
    let mut o = ObsArrays::new(1);
    fill(&mut o);
    let batch = Batch { battle_key: 0, turn: 0, worlds: vec![], positions: vec![dummy()], obs: o, call: 1, offset: 0, preview: false };
    let (mut v, mut q) = (vec![0f32; 1], [0f32; 14]);
    Material::default().score(&batch, &mut v, &mut q).unwrap();
    let x = v[0] as f64;
    (if x.is_finite() { x } else { f64::NAN }, q)
}

/// A side's choices at a State (the search's rule): `None` alone when it does not choose; with `shown`, no
/// switch to a member not shown unless nothing else is left.
fn choices(st: &State, side: usize, shown: Option<&[bool; 3]>) -> Vec<Option<Choice>> {
    let o = st.options()[side];
    if !matches!(o.kind, Kind::Turn | Kind::Replace) {
        return vec![None];
    }
    let mut v = Vec::new();
    each_turn_action(&o, |a| {
        let ok = match (a, shown) {
            (8..=10, Some(s)) => s[(a - 8) as usize],
            _ => true,
        };
        if ok {
            if let Some(c) = choice_of(&o, a) {
                v.push(Some(c));
            }
        }
    });
    if v.is_empty() {
        each_turn_action(&o, |a| v.extend(choice_of(&o, a).map(Some)));
    }
    if v.is_empty() {
        v.push(None);
    }
    v
}

/// Our actions at a searched position, the Mega variants first; our forced choice where we are not asked.
fn our_choices(st: &State, v: &Views) -> Vec<Option<Choice>> {
    let mut both: Vec<(u16, Option<Choice>)> = Vec::new();
    if v.open[0].is_some() {
        each_turn_action(&v.opts[0], |a| {
            if let Some(c) = choice_of(&v.opts[0], a) {
                both.push((a, Some(c)));
            }
        });
        both.sort_by_key(|&(a, _)| match a {
            4..=7 => 0,
            0..=3 => 1,
            _ => 2,
        });
    }
    if both.is_empty() {
        both.push((0, auto_choice(st, 0, &st.options()[0])));
    }
    both.into_iter().map(|x| x.1).collect()
}

/// The search of depth 2 written out as a plain recursion: every action, every reply, every turn. `blend` at
/// the root (the root's lines, their replacements), `inner` below it (`innerblend`: the positions of ours a
/// turn on, and the lines from them).
///
/// With `rewardmix` (`mix`: W and `rewardscale`, the defaults' `share`, `discount` and `onehit`) each line
/// end's value is mixed with its line's built-in reward from the root, written out here from `position`,
/// `counted` and `one_hit`: `line` is (the position where its turn started, the reward before it, the level).
struct Brute<'a> {
    team: &'a [MonSpec; 6],
    picks: [u8; 3],
    shown: [bool; 3],
    blend: f64,
    inner: f64,
    mix: Option<(f64, f64)>,
    replace: bool,
}

type LineAt = (f64, f64, u8);

impl Brute<'_> {
    /// `rewardmix`: a line end's value `v` mixed with the reward of its line `at` reaching `st` (on Material's
    /// -1..1: mid 0, half 1), and the line's reward without the one hit; else `v`.
    fn mixed(&self, v: f64, st: &State, at: LineAt) -> (f64, f64) {
        use env::lookahead::{counted, one_hit, position};
        let Some((w, scale)) = self.mix else { return (v, 0.0) };
        let (p0, r0, level) = at;
        let t = if self.replace { level.saturating_sub(1).max(1) } else { level } as u32;
        let rl = r0 + counted(position(st, 0, 0.25) - p0, t, 0.9);
        let rleaf = rl - one_hit(st, 0, 0.25);
        let f = 0.0 + 1.0 * (rleaf / scale).tanh();
        ((1.0 - w) * v + w * f, rl)
    }

    /// A line from a step: a finished game, a position of ours, else every pending replacement played on.
    fn line(&self, v: Views, st: State, after: u8, seed: u64, rem: u8, at: LineAt) -> f64 {
        if st.ended {
            return end_value(&st, 0, (-1.0, 1.0));
        }
        let o = st.options();
        let (ours, theirs) = (o[0].kind == Kind::Replace, o[1].kind == Kind::Replace);
        if !ours && !theirs {
            let mut v = v;
            if v.open[0].is_none() {
                v.seats.flush(0);
            }
            return self.value(&v, &st, seed, rem, at);
        }
        if after >= MAX_AFTER {
            return f64::NAN;
        }
        let a_ch = if ours { choices(&st, 0, None) } else { vec![None] };
        let o_ch = if theirs { choices(&st, 1, None) } else { vec![None] };
        let mut best = f64::NAN;
        for (ai, &a) in a_ch.iter().enumerate() {
            let row: Vec<f64> = o_ch
                .iter()
                .enumerate()
                .map(|(oi, &c)| {
                    let s = mix(seed, 0x7e00 + (ai * 16 + oi) as u64);
                    match leaf(&v, &st, [a, c], s, &mut Vec::new()) {
                        Err(_) => f64::NAN,
                        Ok((s1, v1)) => self.line(v1, s1, after + 1, s, rem, at),
                    }
                })
                .collect();
            // the root's lines have a turn left to search (`rem` 1 at depth 2), the lines below it none
            let bl = if rem >= 1 { self.blend } else { self.inner };
            if let Some(x) = blended(&row, &vec![1.0; row.len()], bl) {
                if best.is_nan() || x > best {
                    best = x;
                }
            }
        }
        best
    }

    /// A position of ours: Material's value with `rem` 0, else its best action's blend over every reply.
    fn value(&self, v: &Views, st: &State, seed: u64, rem: u8, at: LineAt) -> f64 {
        let (val, q) = material_one(|o| observe(v, o, 0).unwrap());
        let (val, rl) = self.mixed(val, st, at);
        if rem == 0 {
            return val;
        }
        let next = (env::lookahead::position(st, 0, 0.25), rl, at.2 + 1);
        let ours = our_choices(st, v);
        let theirs = choices(st, 1, Some(&self.shown));
        let entries = env::labels::opp_entries(v.battle(0), st, 0, self.team, self.picks, false, &theirs);
        let p = reply_odds(&q, &entries);
        let nseed = mix(seed, 0xd00);
        let mut best: Option<f64> = None;
        for &a in &ours {
            let row: Vec<f64> = theirs
                .iter()
                .enumerate()
                .map(|(j, &c)| {
                    let s0 = mix(nseed, (j * 64) as u64);
                    let x = match leaf(v, st, [a, c], s0, &mut Vec::new()) {
                        Err(_) => f64::NAN,
                        Ok((s1, v1)) => self.line(v1, s1, 0, s0, rem - 1, next),
                    };
                    if x.is_finite() {
                        x
                    } else {
                        f64::NAN
                    }
                })
                .collect();
            if let Some(s) = blended(&row, &p, self.inner) {
                best = Some(best.map_or(s, |b: f64| b.max(s)));
            }
        }
        best.unwrap_or(val)
    }
}

fn mk(name: &str, s: Box<dyn Scorer>) -> LookaheadPlayer {
    LookaheadPlayer::with_scorer(Config::parse(name).unwrap(), s).unwrap()
}

/// Depth 2 is every root action against every reply, then at every leaf of ours every action against every
/// reply, Material's values at the second turn's leaves, backed up by the blend and the best: the search's
/// scores and pair values equal a plain recursion written here (one world, one draw per pair).
#[test]
fn depth_two_equals_a_brute_force_recursion() {
    let (checked, replace, deep) = brute_check("lookahead@threads=2,depth=2,worlds=1,budget_ms=0", 0.8, 0.8, 70);
    println!("decisions checked {} ({} replace), positions searched a second turn {}", checked, replace, deep);
    assert!(checked >= 60 && replace >= 3 && deep > 500, "{} {} {}", checked, replace, deep);
}

/// `innerblend` (contract 0.7.2): the root keeps `blend` (its lines and their replacements), the values
/// backed up below it take `innerblend` (each position of ours a turn on, its replies and the opponent's
/// replacements in its lines): the search equals the plain recursion with the two blends, both ways round.
#[test]
fn inner_blend_backs_up_below_the_root() {
    for (name, blend, inner) in [("blend=0.5,innerblend=1", 0.5, 1.0), ("innerblend=0", 0.8, 0.0), ("blend=1,innerblend=0.3", 1.0, 0.3)] {
        let (checked, replace, deep) = brute_check(&format!("lookahead@threads=2,depth=2,worlds=1,budget_ms=0,{}", name), blend, inner, 25);
        println!("{}: decisions checked {} ({} replace), positions searched a second turn {}", name, checked, replace, deep);
        assert!(checked >= 20 && deep > 100, "{} {} {}", checked, replace, deep);
    }
    // the notes say which blends were used
    let mut p = mk("lookahead@threads=2,depth=2,worlds=1,budget_ms=0,blend=0.5,innerblend=0.9", Box::new(Material::default()));
    let mut q = mk("lookahead@threads=2,depth=2,worlds=1,budget_ms=0,blend=0.5", Box::new(Material::default()));
    let bs = golden_battles(2, 9);
    let (b, kind, _) = bs.iter().find(|x| x.2).unwrap();
    let mut rng = players::Rng::new(3);
    use players::Player;
    p.choose_move(b, *kind, &mut rng);
    q.choose_move(b, *kind, &mut rng);
    let n = |p: &mut LookaheadPlayer, k: &str| p.search_notes().unwrap().get("scorer").and_then(|s| s.get(k)).and_then(|x| x.as_f64());
    assert_eq!((n(&mut p, "blend"), n(&mut p, "innerblend")), (Some(0.5), Some(0.9)));
    assert_eq!((n(&mut q, "blend"), n(&mut q, "innerblend")), (Some(0.5), Some(0.5)), "innerblend defaults to blend");
}

/// `rewardmix` (pcsa's request Q, 0.9.0.dev15): every line end's value mixed with its line's built-in reward
/// from the root, on Material's scale, at the leaves of both levels and at the positions searched a second
/// turn that no action of theirs scored; finished games at their end values; the blends and the worst term
/// on the mixed values. Depth 1 and 2, turn and replace roots (the replace root's turn rule), with
/// `innerblend`, against the plain recursion: every pair value and score.
#[test]
fn rewardmix_equals_a_brute_force_recursion() {
    for (extra, blend, inner, mix, max) in [("rewardmix=0.3", 0.8, 0.8, (0.3, 11.0), 70), ("rewardmix=1,rewardscale=5,innerblend=0.4", 0.8, 0.4, (1.0, 5.0), 25), ("rewardmix=0.3,blend=0.5,innerblend=1", 0.5, 1.0, (0.3, 11.0), 25)] {
        let (checked, replace, deep) = brute_check_mix(&format!("lookahead@threads=2,depth=2,worlds=1,budget_ms=0,{}", extra), blend, inner, max, Some(mix));
        println!("{}: decisions checked {} ({} replace), positions searched a second turn {}", extra, checked, replace, deep);
        assert!(checked >= 20 && deep > 100, "{} {} {}", checked, replace, deep);
        if max == 70 {
            assert!(checked >= 60 && replace >= 3, "{} {}", checked, replace);
        }
    }
    // depth 1: the leaves of the root's lines alone
    let (checked, replace) = brute_check_depth1(0.3);
    println!("depth 1: decisions checked {} ({} replace)", checked, replace);
    assert!(checked >= 60 && replace >= 3, "{} {}", checked, replace);
}

/// The depth-1 search with `rewardmix` W against the plain recursion's line ends: (decisions, replace).
fn brute_check_depth1(w: f64) -> (usize, usize) {
    let bs = golden_battles(10, 9);
    let mut p = mk(&format!("lookahead@threads=2,depth=1,worlds=1,budget_ms=0,rewardmix={}", w), Box::new(Material::default()));
    let (mut checked, mut replace) = (0usize, 0usize);
    for (k, (b, kind, many)) in bs.iter().enumerate() {
        if !*many || checked >= 70 {
            continue;
        }
        let seed = 1000 + k as u64;
        let Ok(an) = p.analyse(b, *kind, seed) else { continue };
        let r = &an.runs[0];
        let guesses: Vec<_> = r.members.iter().map(|m| m.guess.clone()).collect();
        let (team, picks) = world_team(b, &guesses).unwrap();
        let shown = env::lookahead::opponent_three(b, 2).1;
        let bf = Brute { team: &team, picks, shown, blend: 0.8, inner: 0.8, mix: Some((w, 11.0)), replace: *kind == ReqKind::Replace };
        let st = r.state;
        let at: LineAt = (env::lookahead::position(&st, 0, 0.25), 0.0, 1);
        let theirs = choices(&st, 1, Some(&shown));
        let (_, q) = material_one(|o| observe_request(b, *kind, &team, picks, o, 0));
        let entries = env::labels::opp_entries(b, &st, 0, &team, picks, *kind == ReqKind::Replace, &theirs);
        let pr = reply_odds(&q, &entries);
        let bo = battle_options(b, if *kind == ReqKind::Replace { Kind::Replace } else { Kind::Turn });
        let root = root_views_in(b, *kind, &st, &team, picks, false);
        for (i, &a) in an.actions.iter().enumerate() {
            let ca = choice_of(&bo, a as u16);
            let row: Vec<f64> = (0..theirs.len())
                .map(|j| {
                    let s0 = mix(seed, (j * 64) as u64);
                    let x = match leaf(&root, &st, [ca, theirs[j]], s0, &mut Vec::new()) {
                        Err(_) => f64::NAN,
                        Ok((s1, v1)) => bf.line(v1, s1, 0, s0, 0, at),
                    };
                    if x.is_finite() {
                        x
                    } else {
                        f64::NAN
                    }
                })
                .collect();
            for j in 0..row.len() {
                assert!(row[j] == r.matrix[i][j] || (row[j].is_nan() && r.matrix[i][j].is_nan()), "decision {} action {} reply {}: {} vs {}", k, i, j, row[j], r.matrix[i][j]);
            }
            match (blended(&row, &pr, 0.8), an.scores[i]) {
                (Some(x), Some(y)) => assert!((x - y).abs() < 1e-12, "decision {} action {}: {} vs {}", k, i, x, y),
                (x, y) => assert_eq!(x, y),
            }
        }
        checked += 1;
        replace += (*kind == ReqKind::Replace) as usize;
    }
    (checked, replace)
}

/// The depth-2 search of `name` against the plain recursion with `blend` at the root and `inner` below it,
/// over at most `max` decisions: (decisions checked, of them replace requests, positions searched a second
/// turn).
fn brute_check(name: &str, blend: f64, inner: f64, max: usize) -> (usize, usize, usize) {
    // the plain recursion has no reward mix: `rewardmix=0` (the default is 0.1 since 0.9.0.dev15)
    brute_check_mix(&format!("{},rewardmix=0", name), blend, inner, max, None)
}

/// `brute_check` with `rewardmix` (`rmix`: W and `rewardscale`, as `name` gives them).
fn brute_check_mix(name: &str, blend: f64, inner: f64, max: usize, rmix: Option<(f64, f64)>) -> (usize, usize, usize) {
    let bs = golden_battles(10, 9);
    let mut p = mk(name, Box::new(Material::default()));
    let (mut checked, mut replace, mut deep) = (0usize, 0usize, 0usize);
    for (k, (b, kind, many)) in bs.iter().enumerate() {
        if !*many || checked >= max {
            continue;
        }
        let seed = 1000 + k as u64;
        let Ok(an) = p.analyse(b, *kind, seed) else { continue };
        let sd = an.scored.as_ref().unwrap();
        let r = &an.runs[0];
        let guesses: Vec<_> = r.members.iter().map(|m| m.guess.clone()).collect();
        let (team, picks) = world_team(b, &guesses).unwrap();
        let shown = env::lookahead::opponent_three(b, 2).1;
        let bf = Brute { team: &team, picks, shown, blend, inner, mix: rmix, replace: *kind == ReqKind::Replace };
        let st = r.state;
        let at: LineAt = (env::lookahead::position(&st, 0, 0.25), 0.0, 1);
        let theirs = choices(&st, 1, Some(&shown));
        assert_eq!(theirs, r.theirs);
        let (_, q) = material_one(|o| observe_request(b, *kind, &team, picks, o, 0));
        let entries = env::labels::opp_entries(b, &st, 0, &team, picks, *kind == ReqKind::Replace, &theirs);
        let pr = reply_odds(&q, &entries);
        let bo = battle_options(b, if *kind == ReqKind::Replace { Kind::Replace } else { Kind::Turn });
        let root = root_views_in(b, *kind, &st, &team, picks, false);
        for (i, &a) in an.actions.iter().enumerate() {
            let ca = choice_of(&bo, a as u16);
            let row: Vec<f64> = theirs
                .iter()
                .enumerate()
                .map(|(j, &c)| {
                    let s0 = mix(seed, (j * 64) as u64);
                    let x = match leaf(&root, &st, [ca, c], s0, &mut Vec::new()) {
                        Err(_) => f64::NAN,
                        Ok((s1, v1)) => bf.line(v1, s1, 0, s0, 1, at),
                    };
                    if x.is_finite() {
                        x
                    } else {
                        f64::NAN
                    }
                })
                .collect();
            for j in 0..row.len() {
                assert!(row[j] == r.matrix[i][j] || (row[j].is_nan() && r.matrix[i][j].is_nan()), "decision {} action {} reply {}: {} vs {}", k, i, j, row[j], r.matrix[i][j]);
            }
            let want = blended(&row, &pr, blend);
            match (want, an.scores[i]) {
                (Some(x), Some(y)) => assert!((x - y).abs() < 1e-12, "decision {} action {}: {} vs {}", k, i, x, y),
                (x, y) => assert_eq!(x, y),
            }
        }
        // a second call unless no line from the root reached a position of ours (each ended the game), or
        // every line from them did
        assert!(an.depth == sd.reached && sd.calls <= sd.reached as usize && sd.reached <= 2, "{:?}", (an.depth, sd.reached, sd.calls));
        assert!(sd.kept.iter().all(|&x| x) && sd.guard_added == 0 && sd.pruned_ours == 0 && sd.pruned_theirs == 0 && sd.pruned_root == 0, "no pruning at depth 2");
        checked += 1;
        replace += (*kind == ReqKind::Replace) as usize;
        deep += sd.level_expanded.get(1).copied().unwrap_or(0);
    }
    (checked, replace, deep)
}

/// Keeps every batch it is given; answers as Material, with our odds by `ours` (None: not given).
struct Rec {
    seen: Arc<Mutex<Vec<Batch>>>,
    ours: Option<fn(usize) -> f32>,
    /// the opposing odds only on the lowest action the prior allows
    peaked: bool,
    sleep_ms: u64,
}

impl Scorer for Rec {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn score(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        let mut q = vec![0f32; b.len() * 14];
        self.score_with_ours(b, values, odds, &mut q).map(|_| ())
    }
    fn score_with_ours(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32], ours: &mut [f32]) -> Result<bool, String> {
        Material::default().score(b, values, odds)?;
        if self.peaked {
            for i in 0..b.len() {
                let pr = &b.obs.opp_prior[i * 14..(i + 1) * 14];
                let first = (0..14).find(|&k| pr[k] > 0.0);
                for k in 0..14 {
                    odds[i * 14 + k] = if Some(k) == first { 1.0 } else { 0.0 };
                }
            }
        }
        if let Some(f) = self.ours {
            for i in 0..b.len() {
                for a in 0..14 {
                    ours[i * 14 + a] = f(a);
                }
            }
        }
        if self.sleep_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(self.sleep_ms));
        }
        self.seen.lock().unwrap().push(b.clone());
        Ok(self.ours.is_some())
    }
}

fn rec(ours: Option<fn(usize) -> f32>, peaked: bool, sleep_ms: u64) -> (Box<Rec>, Arc<Mutex<Vec<Batch>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    (Box::new(Rec { seen: seen.clone(), ours, peaked, sleep_ms }), seen)
}

/// What the calls of one decision hold, checked: call c is numbered c, its offset counts the earlier
/// calls' positions; the first holds levels 0 and 1, call c level c; a position of call 2 and up has a
/// parent of the call before, a leaf of ours (not a between position, not a root) of the same world, and
/// its `ours`, `our_action` among that parent's legal actions. Returns per parent (decision index) the
/// kept our actions and per one the kept replies' count, and the parents' level and mask.
#[allow(clippy::type_complexity)]
fn check_calls(batches: &[Batch]) -> std::collections::BTreeMap<i32, (u8, Vec<u8>, std::collections::BTreeMap<i8, std::collections::BTreeSet<i16>>)> {
    let mut groups = std::collections::BTreeMap::new();
    let mut off = 0usize;
    for (c, b) in batches.iter().enumerate() {
        assert_eq!((b.call as usize, b.offset as usize), (c + 1, off));
        for (i, p) in b.positions.iter().enumerate() {
            if c == 0 {
                assert!(p.level == if p.root || p.history { 0 } else { 1 } && p.parent == -1);
                continue;
            }
            assert_eq!(p.level as usize, c + 1);
            assert!(!p.root && !p.history);
            if p.prev >= 0 {
                assert!((p.prev as usize) < i && b.positions[p.prev as usize].between);
            }
            let pg = p.parent as usize;
            let prev = &batches[c - 1];
            assert!(pg >= prev.offset as usize && pg < off, "the parent is in the call before");
            let pp = &prev.positions[pg - prev.offset as usize];
            assert!(!pp.between && !pp.root && !pp.history && pp.world == p.world && pp.level as usize == c);
            assert_eq!(p.root_index, pp.root_index);
            let pi = pg - prev.offset as usize;
            let mask: Vec<u8> = prev.obs.mask[pi * 14..(pi + 1) * 14].to_vec();
            if p.our_action >= 0 {
                assert_eq!(mask[p.our_action as usize], 1, "our action is legal at the parent");
            } else {
                assert!(mask.iter().all(|&m| m == 0), "a forced action where we are not asked");
            }
            if !p.between {
                assert!(prev.obs.kind[pi] == 1 || prev.obs.kind[pi] == 3);
            }
            let e = groups.entry(p.parent).or_insert_with(|| (pp.level, mask, std::collections::BTreeMap::new()));
            e.2.entry(p.our_action).or_insert_with(std::collections::BTreeSet::new).insert(p.theirs);
        }
        off += b.len();
    }
    groups
}

/// Depth d makes at most d calls, one per searched turn, each the positions of one level; the notes and
/// counts say so.
#[test]
fn one_call_per_level() {
    let bs = golden_battles(8, 11);
    for depth in 1..=4u8 {
        let (s, seen) = rec(None, false, 0);
        let mut p = mk(&format!("lookahead@threads=2,depth={},worlds=2,budget_ms=0", depth), s);
        let (mut decisions, mut full) = (0usize, 0usize);
        for (k, (b, kind, many)) in bs.iter().enumerate().filter(|x| x.1 .2).take(if depth >= 3 { 25 } else { 40 }) {
            let _ = many;
            seen.lock().unwrap().clear();
            let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
            let sd = an.scored.as_ref().unwrap();
            let batches = seen.lock().unwrap();
            assert_eq!(batches.len(), sd.calls);
            assert_eq!(sd.level_positions, batches.iter().map(|x| x.len()).collect::<Vec<_>>());
            assert_eq!(sd.positions, batches.iter().map(|x| x.len()).sum::<usize>());
            assert!(sd.calls <= depth as usize && sd.reached <= depth && sd.calls <= sd.reached as usize && an.depth == sd.reached && sd.depth == depth);
            assert!(!sd.budget_stopped);
            check_calls(&batches);
            decisions += 1;
            full += (sd.calls == depth as usize) as usize;
        }
        println!("depth {}: {} decisions, {} with {} calls", depth, decisions, full, depth);
        // most decisions search every level (a line that ends the game ends early): 23 of 25 at depths 3 and
        // 4 with the 874 teams, 21 of 25 with the shipped pool of 0.9.0.dev11
        assert!(decisions >= 20 && full * 5 >= decisions * 4, "{} {}", decisions, full);
        let f: std::collections::BTreeMap<_, _> = players::Player::fired(&p).into_iter().collect();
        assert!(f["scorer_levels"] >= f["scorer_calls"]);
        assert!(f["scorer_calls"] >= f["scorer_decisions"] && f["scorer_calls"] <= depth as u64 * f["scorer_decisions"]);
    }
}

/// Pruning (depth 3 and up): at most `rootkeep` root actions searched deeper and only they can be chosen;
/// at every position below the root at most `keepours` of our actions, the best by our odds; per kept
/// action at most `keeptheirs` replies plus the guard's.
#[test]
fn pruning_bounds_and_our_odds() {
    let bs = golden_battles(8, 13);
    // our odds rise with the action: the highest legal actions are kept
    let (s, seen) = rec(Some(|a| (a + 1) as f32), false, 0);
    // `keepswitches=0`: the bounds of `keeptheirs` and the guard alone (every opposing switch kept besides:
    // `search_speed.rs`)
    let mut p = mk("lookahead@threads=2,depth=3,worlds=2,budget_ms=0,rootkeep=2,keepours=2,keeptheirs=2,keepswitches=0", s);
    let (mut parents, mut checked, mut guard) = (0usize, 0usize, 0usize);
    for (k, (b, kind, _)) in bs.iter().enumerate().filter(|x| x.1 .2).take(40) {
        seen.lock().unwrap().clear();
        let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
        let sd = an.scored.as_ref().unwrap();
        let batches = seen.lock().unwrap();
        let groups = check_calls(&batches);
        if sd.reached < 2 {
            continue;
        }
        checked += 1;
        assert_eq!(sd.ours_missing, 0);
        let kept: Vec<usize> = (0..an.actions.len()).filter(|&i| sd.kept[i]).collect();
        assert!(kept.len() <= 2 && sd.pruned_root == an.actions.len() - kept.len());
        // the kept root actions: the best by their depth-1 score (the call-1 values)
        for (parent, (level, mask, by_ours)) in &groups {
            let _ = parent;
            if *level == 0 {
                continue;
            }
            parents += 1;
            if *level == 1 {
                // a child of the root's lines: its root action was kept
            }
            let legal: Vec<i8> = (0..14).filter(|&a| mask[a] == 1).map(|a| a as i8).collect();
            let want: Vec<i8> = if legal.is_empty() { vec![-1] } else { legal.iter().rev().take(2).rev().copied().collect() };
            let got: Vec<i8> = by_ours.keys().copied().collect();
            // our actions whose every line ended the game ask nothing: a subset
            assert!(got.iter().all(|a| want.contains(a)), "kept ours {:?}, want {:?} (mask {:?})", got, want, legal);
            for ts in by_ours.values() {
                assert!(ts.len() <= 3, "at most keeptheirs + the guard's");
            }
        }
        for r in &an.runs {
            for (i, kj) in r.kept.iter().enumerate() {
                assert_eq!(kj.is_some(), sd.kept[i]);
                if let Some(js) = kj {
                    assert!(js.len() <= 3 && !js.is_empty());
                }
            }
        }
        guard += sd.guard_added;
        // only a kept action can be chosen
        let best = (0..an.actions.len()).filter(|&i| sd.kept[i]).max_by(|&x, &y| an.scores[x].partial_cmp(&an.scores[y]).unwrap().then(y.cmp(&x)));
        assert!(best.is_some());
    }
    println!("decisions {} parents {} replies added by the guard {}", checked, parents, guard);
    assert!(checked >= 25 && parents > 200, "{} {}", checked, parents);
}

/// `rootmargin` and `rootmax` (contract 0.7.2): the best `rootkeep` by their depth-1 scores, then every other
/// within the margin of the best one's, the best first, until `rootmax` are kept in all; with margin 0 the
/// best `rootkeep` alone (the rule before); an action with no score is never kept.
#[test]
fn the_root_margin_rule() {
    use env::lookahead::root_order;
    let s = [Some(0.5), Some(0.1), Some(0.48), None, Some(0.45), Some(0.47), Some(0.2)];
    assert_eq!(root_order(&s, 3, 0.0, 6), vec![0, 2, 5]);
    assert_eq!(root_order(&s, 3, 0.0, 11), vec![0, 2, 5], "rootmax alone changes nothing");
    assert_eq!(root_order(&s, 3, 0.04, 6), vec![0, 2, 5], "0.45 is not within 0.04 of 0.5");
    assert_eq!(root_order(&s, 3, 0.06, 6), vec![0, 2, 5, 4]);
    assert_eq!(root_order(&s, 3, 0.06, 3), vec![0, 2, 5], "rootmax at rootkeep: nothing added");
    assert_eq!(root_order(&s, 3, 0.06, 1), vec![0, 2, 5], "never fewer than rootkeep");
    assert_eq!(root_order(&s, 3, 1.0, 5), vec![0, 2, 5, 4, 6]);
    assert_eq!(root_order(&s, 3, 1.0, 11), vec![0, 2, 5, 4, 6, 1]);
    assert_eq!(root_order(&s, 1, 0.025, 6), vec![0, 2]);
    assert_eq!(root_order(&s, 1, 0.035, 6), vec![0, 2, 5]);
    let t = [Some(0.3), Some(0.3), Some(0.3), Some(0.3)];
    assert_eq!(root_order(&t, 2, 0.0, 4), vec![0, 1], "ties to the lower index");
    assert_eq!(root_order(&t, 2, 0.01, 3), vec![0, 1, 2]);
    assert_eq!(root_order(&[None, None], 3, 1.0, 6), Vec::<usize>::new());
}

/// With a scorer at depth 3: the root actions searched deeper are `root_order` of their depth-1 scores (a
/// depth-1 search of the same decision), `root_margin_added` counts those the margin added, and only the
/// kept actions can be chosen.
#[test]
fn root_margin_keeps_near_ties() {
    let bs = golden_battles(8, 13);
    let (margin, max) = (0.05, 4usize);
    let mut one = mk("lookahead@threads=2,depth=1,worlds=2,budget_ms=0", Box::new(Material::default()));
    let mut deep = mk(&format!("lookahead@threads=2,depth=3,worlds=2,budget_ms=0,rootkeep=1,rootmargin={},rootmax={}", margin, max), Box::new(Material::default()));
    let mut plain = mk("lookahead@threads=2,depth=3,worlds=2,budget_ms=0,rootkeep=1", Box::new(Material::default()));
    let (mut checked, mut added, mut changed) = (0usize, 0usize, 0usize);
    for (k, (b, kind, _)) in bs.iter().enumerate().filter(|x| x.1 .2).take(40) {
        let (Ok(a1), Ok(an), Ok(ap)) = (one.analyse(b, *kind, k as u64), deep.analyse(b, *kind, k as u64), plain.analyse(b, *kind, k as u64)) else { continue };
        let (sd, sp) = (an.scored.as_ref().unwrap(), ap.scored.as_ref().unwrap());
        if sd.reached < 2 {
            continue;
        }
        checked += 1;
        assert_eq!(a1.actions, an.actions);
        let mut want = env::lookahead::root_order(&a1.scores, 1, margin, max);
        want.sort();
        let kept: Vec<usize> = (0..an.actions.len()).filter(|&i| sd.kept[i]).collect();
        assert_eq!(kept, want, "decision {}: depth-1 scores {:?}", k, a1.scores);
        assert_eq!(sd.root_margin_added, kept.len() - 1);
        assert_eq!(sd.pruned_root, an.actions.len() - kept.len());
        // an action not kept keeps its depth-1 score, outside the margin or past `rootmax`
        for i in (0..an.actions.len()).filter(|&i| !sd.kept[i]) {
            assert_eq!(an.scores[i], a1.scores[i]);
        }
        added += sd.root_margin_added;
        // the action searched as rootkeep=1 alone is kept here too, with the same deep score
        let p0 = (0..ap.actions.len()).find(|&i| sp.kept[i]).unwrap();
        assert!(sd.kept[p0]);
        assert_eq!(an.scores[p0], ap.scores[p0]);
        let pick = |a: &env::lookahead::Analysis, kept: &[bool]| (0..a.actions.len()).filter(|&i| kept[i] && a.scores[i].is_some()).max_by(|&x, &y| a.scores[x].partial_cmp(&a.scores[y]).unwrap().then(y.cmp(&x)));
        changed += (pick(&an, &sd.kept) != pick(&ap, &sp.kept)) as usize;
    }
    println!("decisions {} root actions the margin added {} choices changed {}", checked, added, changed);
    assert!(checked >= 25 && added > 0, "{} {}", checked, added);
}

#[test]
fn the_mass_rule() {
    use env::lookahead::{keep_best, keep_replies};
    let p = [0.05, 0.5, 0.3, 0.15];
    assert_eq!(keep_replies(&p, 0.9, 3), vec![1, 2, 3], "0.5 + 0.3 < 0.9: a third");
    assert_eq!(keep_replies(&p, 0.8, 3), vec![1, 2], "0.5 + 0.3 reach 0.8");
    assert_eq!(keep_replies(&p, 1.0, 2), vec![1, 2], "at most two");
    assert_eq!(keep_replies(&p, 0.1, 3), vec![1], "at least one");
    assert_eq!(keep_replies(&[0.25; 4], 0.5, 4), vec![0, 1], "ties to the lower index");
    assert_eq!(keep_best(&[1.0, 3.0, 3.0, f64::NAN, 2.0], 2), vec![1, 2]);
    assert_eq!(keep_best(&[f64::NAN, 0.0], 1), vec![1], "NaN last");
    assert_eq!(keep_best(&[5.0, 5.0, 5.0], 2), vec![0, 1], "ties: the existing order");
}

/// The worst-reply guard: at the root, with the opposing odds on one choice only (so `mass` keeps that
/// one), each kept action also keeps its reply that is worst for us by the built-in position one step
/// ahead.
#[test]
fn the_guard_keeps_the_worst_reply() {
    // 5 games, 60 decisions (3 and 40 before the 144 dated ladder teams of 0.9.0.dev11: 57 kept actions
    // checked, 26 with the guard's reply not the likeliest, on the 874 teams; 45 and 9 with pcsa's 1bfb9a1
    // export of the ladder teams; 76 and 28 now, with its bebd4a0 export)
    let bs = golden_battles(5, 17);
    let (s, _seen) = rec(None, true, 0);
    // `keepswitches=0`: the guard alone beside the likeliest reply
    let mut p = mk("lookahead@threads=2,depth=3,worlds=1,budget_ms=0,keepswitches=0", s);
    let (mut checked, mut added) = (0usize, 0usize);
    for (k, (b, kind, _)) in bs.iter().enumerate().filter(|x| x.1 .2).take(60) {
        let seed = 77 + k as u64;
        let Ok(an) = p.analyse(b, *kind, seed) else { continue };
        let sd = an.scored.as_ref().unwrap();
        if sd.reached < 2 {
            continue;
        }
        let r = &an.runs[0];
        let bo = battle_options(b, if *kind == ReqKind::Replace { Kind::Replace } else { Kind::Turn });
        let top = (0..r.odds.len()).max_by(|&x, &y| r.odds[x].partial_cmp(&r.odds[y]).unwrap().then(y.cmp(&x))).unwrap();
        for (i, kj) in r.kept.iter().enumerate() {
            let Some(js) = kj else { continue };
            let ca = choice_of(&bo, an.actions[i] as u16);
            let pos: Vec<f64> = r
                .theirs
                .iter()
                .enumerate()
                .map(|(j, &c)| {
                    let mut s = r.state;
                    match s.step([ca, c], &mut Seeded::new(mix(seed, (j * 64) as u64))) {
                        Ok(_) => env::lookahead::position(&s, 0, 0.25),
                        Err(_) => f64::NAN,
                    }
                })
                .collect();
            let worst = (0..pos.len()).filter(|&j| !pos[j].is_nan()).min_by(|&x, &y| pos[x].partial_cmp(&pos[y]).unwrap().then(x.cmp(&y)));
            if r.odds[top] > 0.9 {
                assert!(js.contains(&top));
                assert!(js.len() <= 2);
            }
            if let Some(w) = worst {
                assert!(js.contains(&w), "decision {} action {}: the worst reply {} kept {:?}", k, i, w, js);
                added += (w != top) as usize;
            }
            checked += 1;
        }
    }
    println!("kept actions checked {}, of them with the guard's reply not the likeliest {}", checked, added);
    assert!(checked > 50 && added > 10, "{} {}", checked, added);
}

/// A scorer without our odds (Material), or with all of them 0: the built-in one-turn worst case ranks our
/// actions, counted and noted; with them, never.
#[test]
fn missing_our_odds_fall_back() {
    let bs = golden_battles(2, 19);
    for (label, ours) in [("none", None), ("zeros", Some((|_| 0.0) as fn(usize) -> f32)), ("given", Some((|a| (a + 1) as f32) as fn(usize) -> f32))] {
        let (s, seen) = rec(ours, false, 0);
        let mut p = mk("lookahead@threads=2,depth=3,worlds=1,budget_ms=0", s);
        let (mut missing, mut below) = (0usize, 0usize);
        for (k, (b, kind, _)) in bs.iter().enumerate().filter(|x| x.1 .2).take(25) {
            seen.lock().unwrap().clear();
            let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
            let sd = an.scored.as_ref().unwrap();
            missing += sd.ours_missing;
            let groups = check_calls(&seen.lock().unwrap());
            for (_, (level, mask, by_ours)) in groups.iter().filter(|g| g.1 .0 >= 1) {
                let _ = level;
                below += (mask.iter().filter(|&&m| m == 1).count() > 2) as usize;
                assert!(by_ours.len() <= 2);
            }
        }
        let f: std::collections::BTreeMap<_, _> = players::Player::fired(&p).into_iter().collect();
        println!("{}: positions with our odds missing {} (positions with more than 2 actions {})", label, missing, below);
        assert_eq!(f["scorer_ours_missing"], missing as u64);
        if label == "given" {
            assert_eq!(missing, 0);
        } else {
            assert!(missing >= below && missing > 20, "{} {}", missing, below);
        }
    }
}

/// The time budget: a level predicted not to fit is not searched; the depth reached and the cut are noted
/// (the prediction itself: `scorer_budget.rs`).
#[test]
fn the_budget_stops_at_a_level() {
    assert_eq!(Config::default().budget_ms, 7000, "the default is for live play");
    let bs = golden_battles(1, 23);
    let (b, kind) = bs.iter().find(|x| x.2 && x.1 == ReqKind::Turn).map(|x| (x.0, x.1)).unwrap();
    // each call takes 60 ms: a budget of 30 stops after the first, which is always made
    let (s, seen) = rec(None, false, 60);
    let mut p = mk("lookahead@threads=2,depth=4,worlds=1,budget_ms=30", s);
    let an = p.analyse(&b, kind, 1).unwrap();
    let sd = an.scored.as_ref().unwrap();
    assert!(sd.budget_stopped && sd.reached == 1 && sd.calls == 1 && an.depth == 1 && seen.lock().unwrap().len() == 1);
    assert_eq!(sd.budget.cut.as_deref(), Some("dropped_level_2"));
    let f: std::collections::BTreeMap<_, _> = players::Player::fired(&p).into_iter().collect();
    assert_eq!(f["scorer_budget"], 1);
    // the notes say so
    use players::Player;
    p.choose_move(&b, kind, &mut players::Rng::new(3));
    let n = p.search_notes().unwrap();
    let sc = n.get("scorer").unwrap();
    assert_eq!(sc.get("depth").and_then(|x| x.as_f64()), Some(4.0));
    assert_eq!(sc.get("depth_reached").and_then(|x| x.as_f64()), Some(1.0));
    assert_eq!(n.get("depth").and_then(|x| x.as_f64()), Some(1.0));
    assert_eq!(sc.get("budget_stopped").map(|x| x.to_string()), Some("true".into()));
    assert_eq!(n.get("budget").and_then(|x| x.get("cut")).and_then(|x| x.as_str().map(String::from)).as_deref(), Some("dropped_level_2"));
    // no limit: all four turns
    let (s, _) = rec(None, false, 0);
    let mut p = mk("lookahead@threads=2,depth=4,worlds=1,budget_ms=0", s);
    let sd = p.analyse(&b, kind, 1).unwrap().scored.unwrap();
    assert!(!sd.budget_stopped && sd.reached == 4, "{}", sd.reached);
    // a level whose building runs past the budget is dropped: depth 4 (seconds unbounded) stays near it
    let mut p = mk("lookahead@threads=2,depth=4,budget_ms=150", Box::new(Material::default()));
    let (mut stopped, mut slow) = (0, 0);
    for (k, (b, kind, _)) in bs.iter().enumerate().filter(|x| x.1 .2).take(8) {
        let t = std::time::Instant::now();
        let Ok(an) = p.analyse(b, *kind, k as u64) else { continue };
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let sd = an.scored.unwrap();
        stopped += sd.budget_stopped as usize;
        slow += (ms > 150.0 + 400.0) as usize;
        assert!(sd.calls == sd.level_positions.len() && an.depth == sd.reached && sd.calls <= sd.reached as usize);
    }
    println!("depth 4 with budget 150 ms: stopped {}, over 550 ms {}", stopped, slow);
    assert!(stopped >= 3 && slow == 0, "{} {}", stopped, slow);
}

/// Depth 1..4 with a scorer, 5 refused; the new options' ranges.
#[test]
fn depth_and_options() {
    let e = LookaheadPlayer::with_scorer(Config::parse("lookahead@threads=2,depth=5").unwrap(), Box::new(Material::default())).err().unwrap();
    assert!(e.contains("depth=5") && e.contains("depth 1..4"), "{}", e);
    for d in 1..=4 {
        let p = mk(&format!("lookahead@threads=2,depth={}", d), Box::new(Material::default()));
        assert_eq!(p.cfg.depth, d);
    }
    let p = mk("lookahead@threads=2", Box::new(Material::default()));
    assert_eq!((p.cfg.depth, p.cfg.rootkeep, p.cfg.keeptheirs, p.cfg.mass, p.cfg.keepours, p.cfg.budget_ms), (1, 3, 3, 0.9, 2, 7000));
    let c = Config::parse("lookahead@threads=2,rootkeep=11,keeptheirs=14,mass=1,keepours=1,budget_ms=0").unwrap();
    assert_eq!((c.rootkeep, c.keeptheirs, c.mass, c.keepours, c.budget_ms), (11, 14, 1.0, 1, 0));
    let c = Config::parse("lookahead@threads=2").unwrap();
    assert_eq!((c.innerblend, c.rootmargin, c.rootmax), (None, 0.0, 6));
    let c = Config::parse("lookahead@threads=2,innerblend=1,rootmargin=0.05,rootmax=11").unwrap();
    assert_eq!((c.innerblend, c.rootmargin, c.rootmax), (Some(1.0), 0.05, 11));
    for bad in ["innerblend=-0.1", "innerblend=1.5", "innerblend=x", "rootmargin=-1", "rootmargin=x", "rootmargin=1001", "rootmax=0", "rootmax=12", "rootkeep=0", "rootkeep=12", "keeptheirs=0", "keeptheirs=15", "mass=0", "mass=1.5", "mass=x", "keepours=0", "keepours=12", "budget_ms=-1", "budget_ms=x", "budget_ms=3600001"] {
        let e = Config::check(&format!("lookahead@threads=2,{}", bad)).unwrap_err();
        assert!(e.contains(bad.split('=').next().unwrap()), "{}: {}", bad, e);
    }
    // `rewardmix` and `rewardscale` (0.9.0.dev15)
    let c = Config::parse("lookahead@threads=2").unwrap();
    assert_eq!((c.rewardmix, c.rewardscale), (env::lookahead::REWARDMIX_DEFAULT, 11.0));
    assert_eq!(env::lookahead::REWARDMIX_DEFAULT, 0.1);
    let c = Config::parse("lookahead@threads=2,rewardmix=1,rewardscale=1000").unwrap();
    assert_eq!((c.rewardmix, c.rewardscale), (1.0, 1000.0));
    let c = Config::parse("lookahead@threads=2,rewardmix=0.2,rewardscale=0.5").unwrap();
    assert_eq!((c.rewardmix, c.rewardscale), (0.2, 0.5));
    for bad in ["rewardmix=1.1", "rewardmix=-0.1", "rewardmix=x", "rewardscale=0", "rewardscale=1001", "rewardscale=-1", "rewardscale=x"] {
        let e = Config::check(&format!("lookahead@threads=2,{}", bad)).unwrap_err();
        assert!(e.contains(bad.split('=').next().unwrap()), "{}: {}", bad, e);
    }
    // without a scorer the options stay as they are (depth 2 by default)
    assert_eq!(Config::parse("lookahead@threads=2,keepours=3").map(|c| c.depth), Some(2));
}

/// The same seed gives the same search: batches, scores, notes.
#[test]
fn deeper_search_is_deterministic() {
    let bs = golden_battles(3, 29);
    let run = || {
        let h = Arc::new(Mutex::new(0u64));
        let mut p = mk("lookahead@threads=2,depth=3,worlds=3,budget_ms=0", Box::new(GoldenRec { m: Material { history: 2 }, h: h.clone() }));
        let mut out = Vec::new();
        for (k, (b, kind, many)) in bs.iter().enumerate() {
            p.record(b, *kind);
            if !*many {
                continue;
            }
            let an = p.analyse(b, *kind, 5 + k as u64).unwrap();
            out.push((an.scores.clone(), an.steps, an.scored.as_ref().unwrap().level_positions.clone()));
        }
        let d = *h.lock().unwrap();
        (out, d)
    };
    let (a, b) = (run(), run());
    assert!(a.0.len() > 10);
    assert_eq!(format!("{:?}", a.0), format!("{:?}", b.0));
    assert_eq!(a.1, b.1);
}

/// Whole games at depth 3 with Material: legal, no failure, the counters add up.
#[test]
fn depth_three_plays_games() {
    use env::batch::preview_action;
    use env::teams::TeamMode;
    use env::{BatchEnv, EnvConfig, Picker, RequestKind};
    use players::Player;
    let cfg = EnvConfig { games: 1, seed: 31, team_mode: TeamMode::AsGiven, max_steps: 1000, checks: true, keep_records: true, auto_locked: true, replace_before_rows: true, pickers: [Picker::Manual; 2] };
    let mut env = BatchEnv::new(Arc::new(common::pool()), cfg);
    let mut ps: [Box<dyn Player>; 2] = [Box::new(mk("lookahead@threads=2,depth=3,budget_ms=0", Box::new(Material::default()))), env::builtin::by_name("tower").unwrap()];
    let (mut lg, mut outside, mut not_kept) = (Vec::new(), 0, 0);
    while env.games_done < 6 {
        let p = env.pending(0);
        let seat = p.seat as usize;
        let who = (seat + env.games_done as usize) % 2;
        let b = *env.battle(0, seat);
        let mut rng = players::Rng::new(env.decisions);
        let act = match p.kind {
            RequestKind::Preview => preview_action(ps[who].teampreview(&b, &mut rng)).unwrap(),
            k => {
                let rk = if k == RequestKind::Replace { ReqKind::Replace } else { ReqKind::Turn };
                let a = ps[who].choose_move(&b, rk, &mut rng);
                if who == 0 {
                    outside += !battle::legal(&b, rk).mask[a] as usize;
                    if let Some(n) = ps[0].search_notes() {
                        if let (Some(acts), Some(kept)) = (n.get("actions").and_then(|x| x.as_arr()), n.get("scorer").and_then(|s| s.get("kept")).and_then(|x| x.as_arr())) {
                            let i = acts.iter().position(|x| x.get("action").and_then(|v| v.as_f64()) == Some(a as f64));
                            if n.get("answered_by").and_then(|x| x.as_str()) == Some("scorer") {
                                not_kept += i.map_or(0, |i| (kept[i].to_string() != "true") as usize);
                            }
                        }
                    }
                }
                a as u16
            }
        };
        env.legal_actions(0, &mut lg);
        env.act(&[if lg.contains(&act) { act } else { lg[0] }]).unwrap();
    }
    let f: std::collections::BTreeMap<_, _> = ps[0].fired().into_iter().collect();
    println!("{:?}", f);
    assert_eq!((outside, not_kept), (0, 0));
    assert_eq!(f["scorer_errors"], 0);
    assert!(f["scorer_levels"] > 2 * f["scorer_decisions"] && f["scorer_calls"] <= 3 * f["scorer_decisions"] && f["scorer_expanded"] > 0 && f["scorer_ours_missing"] > 0);
    assert!(f["fallback"] * 50 <= f["decisions"], "{:?}", f);
}

/// Measurement, not a check (`cargo test --release -p env --test scorer_depth -- --ignored measure_root_margin
/// --nocapture`; bench/results/2026-12-06-innerblend-rootmargin.md): over the decisions of tower's games against max damage,
/// depth 3 with Material, per `rootmargin` and `rootmax`, the root actions searched, the positions asked, how
/// often the choice differs from `rootmargin=0` and how often it agrees with every root action searched
/// (`rootkeep=11`, the reference where all the root actions' scores are equally deep). `CG_MEASURE` sets
/// "games,worlds,decisions" (default 12,3,200) and `CG_MEASURE_OPTS` options added to every player.
#[test]
#[ignore]
fn measure_root_margin() {
    let conf: Vec<usize> = std::env::var("CG_MEASURE").unwrap_or_else(|_| "12,3,200".into()).split(',').map(|x| x.parse().unwrap()).collect();
    let (games, worlds, max) = (conf[0] as u64, conf[1], conf[2]);
    let extra = std::env::var("CG_MEASURE_OPTS").unwrap_or_default();
    let bs: Vec<_> = golden_battles(games, 41).into_iter().filter(|x| x.2).take(max).collect();
    let base = format!("lookahead@threads=1,depth=3,worlds={},budget_ms=0,keepswitches=0{}", worlds, extra);
    let arms: Vec<(String, String)> = [("0", "6"), ("0.02", "6"), ("0.05", "6"), ("0.1", "6"), ("0.2", "6"), ("0.1", "11")].iter().map(|(m, x)| (format!("rootmargin={},rootmax={}", m, x), format!("{},rootmargin={},rootmax={}", base, m, x))).chain(std::iter::once(("rootkeep=11".to_string(), format!("{},rootkeep=11", base)))).collect();
    let pick = |a: &env::lookahead::Analysis| {
        let k = &a.scored.as_ref().unwrap().kept;
        (0..a.actions.len()).filter(|&i| k[i] && a.scores[i].is_some()).max_by(|&x, &y| a.scores[x].partial_cmp(&a.scores[y]).unwrap().then(y.cmp(&x))).map(|i| a.actions[i])
    };
    let mut res: Vec<Vec<(Option<usize>, usize, usize, usize, f64)>> = Vec::new();
    for (_, name) in &arms {
        let mut p = mk(name, Box::new(Material::default()));
        let mut v = Vec::new();
        for (k, (b, kind, _)) in bs.iter().enumerate() {
            let t = std::time::Instant::now();
            match p.analyse(b, *kind, 7 + k as u64) {
                Ok(a) => {
                    let sd = a.scored.as_ref().unwrap();
                    v.push((pick(&a), sd.kept.iter().filter(|&&x| x).count(), a.actions.len(), sd.positions, t.elapsed().as_secs_f64() * 1000.0));
                }
                Err(_) => v.push((None, 0, 0, 0, 0.0)),
            }
        }
        res.push(v);
    }
    let reference = res.last().unwrap().clone();
    let first = res[0].clone();
    println!("{} decisions ({} games, {} worlds){}", bs.len(), games, worlds, extra);
    println!("| arm | root actions searched (mean) | decisions with an action added | positions (sum) | x rootmargin=0 | ms (sum) | choice differs from rootmargin=0 | agrees with rootkeep=11 |");
    println!("|---|---|---|---|---|---|---|---|");
    let pos0: usize = first.iter().map(|x| x.3).sum();
    for ((label, _), v) in arms.iter().zip(&res) {
        let n = v.len() as f64;
        let kept: f64 = v.iter().map(|x| x.1 as f64).sum::<f64>() / n;
        let added = v.iter().zip(&first).filter(|(a, b)| a.1 > b.1).count();
        let pos: usize = v.iter().map(|x| x.3).sum();
        let ms: f64 = v.iter().map(|x| x.4).sum();
        let differs = v.iter().zip(&first).filter(|(a, b)| a.0 != b.0).count();
        let agrees = v.iter().zip(&reference).filter(|(a, b)| a.0 == b.0).count();
        println!("| {} | {:.2} | {} | {} | {:.2} | {:.0} | {} | {} of {} |", label, kept, added, pos, pos as f64 / pos0 as f64, ms, differs, agrees, v.len());
    }
}
