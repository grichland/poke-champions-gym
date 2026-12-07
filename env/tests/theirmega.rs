//! `theirmega` (0.9.0.dev14, pcsa request P of 7 Dec 2026): the opponent's worlds whose three does not hold
//! exactly one Mega Stone holder weigh W times as much, the weights renormalised to their sum; W = 0 leaves
//! them out; W = 1 changes nothing; the default is 0.3 (`THEIRMEGA_DEFAULT`). Cases from pcsa's live log of 4 Dec
//! (`env/tests/data/live_meganium_greninja.jsonl`: their six hold Meganium and Greninja, a Runerigus lead,
//! Meganium enters on turn 2 and Mega Evolves on turn 3, Greninja enters on turn 5).

use battle::json::Json;
use battle::*;
use cg_engine::sim::data::*;
use env::lookahead::{Config, LookaheadPlayer};
use env::worlds::{one_mega, stone_holder, Checks, World, THEIRMEGA_DEFAULT};
use players::{Player, Rng};

const FILE: &str = "live_meganium_greninja.jsonl";

/// The Battle after the live messages of `file` up to the first message `stop` names (applied; None: all).
fn replay_until(file: &str, stop: &dyn Fn(&Body) -> bool) -> Battle {
    let path = format!("{}/tests/data/{}", env!("CARGO_MANIFEST_DIR"), file);
    let text = std::fs::read_to_string(&path).unwrap();
    let mut b = Builder::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let j = Json::parse(line).unwrap();
        if j.get("type").is_none() {
            b.apply(&Input::Picks(Picks::from_json(&j).unwrap()));
            continue;
        }
        let m = Message::from_json(&j).unwrap();
        let done = stop(&m.body);
        b.apply(&Input::Msg(m));
        if done {
            break;
        }
    }
    assert!(b.anomalies.is_empty(), "{:?}", b.anomalies);
    b.battle
}

/// At decision request `seq`.
fn at(seq: i64) -> Battle {
    replay_until(FILE, &|x| matches!(x, Body::DecisionRequest { seq: q, .. } if *q == seq))
}

/// At team preview.
fn preview() -> Battle {
    replay_until(FILE, &|x| matches!(x, Body::PreviewRequest { .. }))
}

/// A builds file in a fresh temporary directory.
fn builds_file(text: &str) -> String {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cg-theirmega-{}-{}", std::process::id(), n));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("builds.json");
    std::fs::write(&p, text).unwrap();
    p.to_str().unwrap().replace('\\', "/")
}

/// Every Meganium and Greninja holds its Mega Stone (their six's other four have no build: the fill's, which
/// never gives a Mega Stone).
const STONES: &str = r#"{"Greninja":[{"count":3,"item":"Greninjite","ability":"Protean","moves":["Sludge Wave","Dark Pulse","Hydro Pump","Ice Beam"],"nature":"Timid","evs":{"hp":2,"spa":32,"spe":32}}],
    "Meganium":[{"count":3,"item":"Meganiumite","ability":"Overgrow","moves":["Solar Beam","Giga Drain","Earth Power","Synthesis"],"nature":"Modest","evs":{"hp":2,"spa":32,"spe":32}}]}"#;

/// No Meganium or Greninja holds a Mega Stone.
const NO_STONES: &str = r#"{"Greninja":[{"count":3,"item":"Life Orb","ability":"Protean","moves":["Sludge Wave","Dark Pulse","Hydro Pump","Ice Beam"],"nature":"Timid","evs":{"hp":2,"spa":32,"spe":32}}],
    "Meganium":[{"count":3,"item":"Leftovers","ability":"Overgrow","moves":["Solar Beam","Giga Drain","Earth Power","Synthesis"],"nature":"Modest","evs":{"hp":2,"spa":32,"spe":32}}]}"#;

fn path_of(text: &'static str) -> String {
    static P: std::sync::OnceLock<std::sync::Mutex<Vec<(&'static str, String)>>> = std::sync::OnceLock::new();
    let mut v = P.get_or_init(Default::default).lock().unwrap();
    if let Some((_, p)) = v.iter().find(|x| x.0 == text) {
        return p.clone();
    }
    let p = builds_file(text);
    v.push((text, p.clone()));
    p
}

fn table(text: &'static str) -> std::sync::Arc<env::sets::BuildTable> {
    env::sets::builds_file(&path_of(text)).unwrap()
}

/// 24 worlds of `b` with `theirmega` `w`.
fn worlds(b: &Battle, text: &'static str, w: f64) -> Vec<World> {
    let ws = env::lookahead::opponent_worlds_with(b, 2, &table(text), 24, None, b.key, Checks { theirmega: w, ..Checks::default() });
    for x in &ws {
        assert!(env::lookahead::world_problems(b, x).is_empty());
        // the holders as counted by hand: a member that Mega Evolved, or a build holding its own stone
        let n = x.members.iter().filter(|m| {
            let mon = &b.sides[1].team[m.slot as usize];
            let sp = mon.species.or(mon.preview).unwrap();
            mon.mega || m.guess.item.map_or(false, |i| i.data().mega_stone.iter().any(|(from, _)| *from == sp))
        });
        assert_eq!(x.holders as usize, n.count(), "{}", x.id());
    }
    ws
}

fn slot(b: &Battle, sp: &str) -> u8 {
    let id = SpeciesId::from_id(sp).unwrap();
    (0..6u8).find(|&i| b.sides[1].team[i as usize].species.or(b.sides[1].team[i as usize].preview) == Some(id)).unwrap()
}

fn total(ws: &[World]) -> f64 {
    ws.iter().map(|w| w.weight).sum()
}

/// The worlds as drawn (ids and builds), without the weights.
fn drawn(ws: &[World]) -> Vec<String> {
    ws.iter().map(|w| format!("{} {:?}", w.id(), w.members)).collect()
}

/// The default is 0.3 (fitted on pcsa's battles, 7 Dec 2026), everywhere but the presets of older
/// versions; off (W = 1) changes nothing: no world is marked, the weights are the completions' shares as
/// before, and `one_mega` with 1 (or above) leaves a list as it is. (That W = 1 gives the worlds of
/// 0.9.0.dev13 bit for bit is shown by the pinned digests: env/tests/scorer_budget.rs and
/// scorer_playouts.rs with `theirmega=1` give dev13's.)
#[test]
fn off_changes_nothing() {
    assert_eq!(THEIRMEGA_DEFAULT, 0.3);
    assert_eq!(Checks::default().theirmega, THEIRMEGA_DEFAULT);
    assert_eq!(Checks::NONE.theirmega, THEIRMEGA_DEFAULT);
    assert_eq!(Checks::ALL.theirmega, THEIRMEGA_DEFAULT);
    assert_eq!(Checks::DEV12.theirmega, 1.0);
    assert_eq!(Checks::DEV10.theirmega, 1.0);
    assert_eq!(Config::default().checks.theirmega, THEIRMEGA_DEFAULT);
    for b in [preview(), at(2), at(4)] {
        for text in [STONES, NO_STONES] {
            let ws = worlds(&b, text, 1.0);
            // the default acts where a world holds exactly one and another does not
            let dflt = env::lookahead::opponent_worlds_with(&b, 2, &table(text), 24, None, b.key, Checks::default());
            assert_eq!(drawn(&dflt), drawn(&ws));
            let mixed = ws.iter().any(|w| w.holders == 1) && ws.iter().any(|w| w.holders != 1);
            assert_eq!(dflt.iter().any(|w| w.theirmega.is_some()), mixed);
            assert!(ws.iter().all(|w| w.theirmega.is_none()));
            assert!((total(&ws) - 1.0).abs() < 1e-12);
            let comps = env::worlds::completions(&b, None);
            for c in 0..comps.len() {
                let mine: Vec<&World> = ws.iter().filter(|w| w.completion == c).collect();
                for w in &mine {
                    assert_eq!(w.weight, comps[c].weight / mine.len() as f64);
                }
            }
            for x in [1.0, 1.5, f64::NAN] {
                let mut v = ws.clone();
                assert_eq!(one_mega(&mut v, x), 0);
                assert_eq!(format!("{:?}", v), format!("{:?}", ws));
            }
        }
    }
}

/// With two stone holders in their six, W below 1 multiplies the summed weight of the worlds holding 0 or
/// 2 by W against those holding exactly one, the total unchanged; the draws (ids, builds) are the same
/// for every W. At team preview (20 threes) and in a battle (Runerigus and Meganium entered: Greninja's
/// worlds hold two).
#[test]
fn worlds_without_exactly_one_holder_weigh_w() {
    for (b, want_counts) in [(preview(), [true, true, true]), (at(2), [false, true, true])] {
        let off = worlds(&b, STONES, 1.0);
        let mut seen = [false; 3];
        for w in &off {
            seen[(w.holders as usize).min(2)] = true;
        }
        assert_eq!(seen, want_counts, "holders 0, 1, 2 among the worlds");
        if b.sides[1].team.iter().any(|m| m.seen) {
            let gr = slot(&b, "greninja");
            for w in &off {
                assert_eq!(w.holders, 1 + w.members.iter().any(|m| m.slot == gr) as u8, "{}", w.id());
            }
        }
        let split = |ws: &[World]| -> (f64, f64) {
            (ws.iter().filter(|w| w.holders != 1).map(|w| w.weight).sum(), ws.iter().filter(|w| w.holders == 1).map(|w| w.weight).sum())
        };
        let (hit0, one0) = split(&off);
        assert!(hit0 > 0.0 && one0 > 0.0);
        for w in [0.25, 0.5, 0.9] {
            let on = worlds(&b, STONES, w);
            assert_eq!(drawn(&on), drawn(&off), "the draws do not depend on W");
            assert!((total(&on) - total(&off)).abs() < 1e-12);
            let (hit, one) = split(&on);
            // both renormalised by the same factor k = total / (W hit0 + one0)
            let k = total(&off) / (w * hit0 + one0);
            assert!((hit - w * k * hit0).abs() < 1e-12 && (one - k * one0).abs() < 1e-12, "{} {} {} {}", hit, one, hit0, one0);
            assert!(((hit / one) / (hit0 / one0) - w).abs() < 1e-9);
            for (a, x) in on.iter().zip(&off) {
                let f = if x.holders != 1 { w * k } else { k };
                assert!((a.weight - f * x.weight).abs() < 1e-15);
                assert_eq!(a.theirmega, Some(x.holders != 1));
            }
        }
    }
}

/// W = 0 leaves out the worlds without exactly one holder; the others keep their draws and order and
/// share the whole weight.
#[test]
fn zero_leaves_them_out() {
    for b in [preview(), at(2)] {
        let off = worlds(&b, STONES, 1.0);
        let on = worlds(&b, STONES, 0.0);
        assert!(!on.is_empty() && on.len() < off.len());
        assert!(on.iter().all(|w| w.holders == 1 && w.theirmega == Some(false)));
        let kept: Vec<&World> = off.iter().filter(|w| w.holders == 1).collect();
        assert_eq!(drawn(&on), drawn(&kept.iter().map(|w| (*w).clone()).collect::<Vec<_>>()));
        assert!((total(&on) - total(&off)).abs() < 1e-12);
        let one0: f64 = kept.iter().map(|w| w.weight).sum();
        for (a, x) in on.iter().zip(&kept) {
            assert!((a.weight - x.weight * total(&off) / one0).abs() < 1e-15);
        }
    }
}

/// When no world can hold exactly one, nothing changes, W = 0 included: no stone in any build (0
/// holders everywhere), and both holders entered (2 everywhere, Greninja on the field from turn 5).
#[test]
fn nothing_changes_without_a_world_of_one() {
    let late = at(5);
    assert!(late.sides[1].team[slot(&late, "greninja") as usize].seen && late.sides[1].team[slot(&late, "meganium") as usize].seen);
    for (b, text, holders) in [(preview(), NO_STONES, 0), (at(2), NO_STONES, 0), (late, STONES, 2)] {
        let off = worlds(&b, text, 1.0);
        assert!(off.iter().all(|w| w.holders == holders), "{:?}", off.iter().map(|w| w.holders).collect::<Vec<_>>());
        for w in [0.0, 0.5] {
            assert_eq!(format!("{:?}", worlds(&b, text, w)), format!("{:?}", off));
        }
    }
}

/// A Meganium that Mega Evolved counts as one holder (as brought it is Meganium, its form Mega Meganium,
/// its item Meganiumite), also where the table gives it no stone; Greninja's worlds then hold two.
#[test]
fn a_revealed_mega_counts_once() {
    let b = at(4);
    let (me, gr) = (slot(&b, "meganium"), slot(&b, "greninja"));
    let m = &b.sides[1].team[me as usize];
    assert!(m.mega && m.form.map_or(false, |f| f.data().is_mega) && m.species == SpeciesId::from_id("meganium"));
    for text in [STONES, NO_STONES] {
        let ws = worlds(&b, text, 1.0);
        for w in &ws {
            let mg = w.members.iter().find(|x| x.slot == me).unwrap();
            assert_eq!(mg.guess.item, ItemId::from_id("meganiumite"), "{}", w.id());
            assert!(stone_holder(m, &mg.guess));
            let with_gr = w.members.iter().any(|x| x.slot == gr);
            assert_eq!(w.holders, 1 + (with_gr && text == STONES) as u8, "{}", w.id());
        }
        // it counts even when a build would not show its stone
        assert!(stone_holder(m, &env::from_battle::OppGuess { slot: me, ..Default::default() }));
        let on = worlds(&b, text, 0.0);
        if text == STONES {
            assert!(on.len() < ws.len() && on.iter().all(|w| !w.members.iter().any(|x| x.slot == gr)));
        } else {
            assert_eq!(format!("{:?}", on), format!("{:?}", ws));
        }
    }
}

/// The item the Battle shows wins over the build: another item shown, or the item gone, is no stone
/// (a Mega Stone cannot be taken from a Pokemon that can use it, so this holds also while items may have
/// changed hands, where the draws keep a build against the item shown), and its own stone shown is one.
#[test]
fn the_item_shown_wins_over_the_build() {
    let b = preview();
    let me = slot(&b, "meganium");
    let base = b.sides[1].team[me as usize];
    assert!(!base.mega && base.item == ItemState::Unknown);
    let stone = ItemId::from_id("meganiumite").unwrap();
    let (lefties, greninjite) = (ItemId::from_id("leftovers").unwrap(), ItemId::from_id("greninjite").unwrap());
    let with = env::from_battle::OppGuess { slot: me, item: Some(stone), ..Default::default() };
    let without = env::from_battle::OppGuess { slot: me, item: Some(lefties), ..Default::default() };
    let none = env::from_battle::OppGuess { slot: me, ..Default::default() };
    let shown = |item: ItemState| MonState { item, ..base };
    // nothing shown: the build decides
    assert!(stone_holder(&base, &with) && !stone_holder(&base, &without) && !stone_holder(&base, &none));
    for g in [&with, &without, &none] {
        assert!(!stone_holder(&shown(ItemState::Held(lefties)), g));
        assert!(!stone_holder(&shown(ItemState::Gone(Some(lefties))), g));
        assert!(!stone_holder(&shown(ItemState::Gone(None)), g));
        // another species' stone is not its own
        assert!(!stone_holder(&shown(ItemState::Held(greninjite)), g));
        assert!(stone_holder(&shown(ItemState::Held(stone)), g));
    }
}

/// `theirmega` parses as a number 0..1, `checks` leaves it, and it is refused outside 0..1.
#[test]
fn the_option_parses() {
    let c = Config::check("lookahead@theirmega=0.25").unwrap();
    assert_eq!(c.checks.theirmega, 0.25);
    assert!(c.given.iter().any(|k| k == "theirmega"));
    assert_eq!(Config::check("lookahead@theirmega=0").unwrap().checks.theirmega, 0.0);
    assert_eq!(Config::check("lookahead@theirmega=1").unwrap().checks.theirmega, 1.0);
    assert_eq!(Config::check("lookahead@checks=0,theirmega=0.5").unwrap().checks.theirmega, 0.5);
    assert_eq!(Config::check("lookahead@theirmega=0.5,checks=1").unwrap().checks.theirmega, 0.5);
    assert_eq!(Config::check("lookahead@checks=0").unwrap().checks.theirmega, THEIRMEGA_DEFAULT);
    for bad in ["1.5", "-0.1", "x", "nan", "inf"] {
        let e = Config::check(&format!("lookahead@theirmega={}", bad)).unwrap_err();
        assert!(e.contains("theirmega"), "{}", e);
    }
    assert!(env::lookahead::OPTIONS.contains("theirmega 0..1"));
}

/// The player: its turn search and its team preview with a scorer use the weighted worlds, the notes give
/// each world's holders and whether it was weighted (only with the option below 1, so the notes at the
/// default are as before), and the rule count `theirmega` counts the decisions where it acted.
#[test]
fn the_player_notes_and_counts_it() {
    let builds = path_of(STONES);
    let count = |p: &LookaheadPlayer| p.fired().into_iter().find(|x| x.0 == "theirmega").map_or(0, |x| x.1);
    // the turn search, Runerigus and Meganium entered
    let b = at(2);
    for (w, n) in [("1", 0), ("0.25", 1), ("0", 1)] {
        let cfg = Config::check(&format!("lookahead@depth=1,builds={},theirmega={}", builds, w)).unwrap();
        let mut p = LookaheadPlayer::new(cfg);
        p.choose_move(&b, ReqKind::Turn, &mut Rng::new(1));
        let notes = p.search_notes().unwrap();
        let ws = notes.get("worlds").and_then(|x| x.as_arr()).unwrap();
        assert_eq!(count(&p), n, "theirmega={}", w);
        let total: f64 = ws.iter().map(|x| x.get("weight").and_then(|v| v.as_f64()).unwrap()).sum();
        assert!((total - 1.0).abs() < 1e-9);
        for x in ws {
            let holders = x.get("holders").and_then(|v| v.as_i64());
            match w {
                "1" => assert!(holders.is_none() && x.get("theirmega").is_none()),
                "0" => assert!(holders == Some(1) && x.get("theirmega").and_then(|v| v.as_bool()) == Some(false)),
                _ => assert_eq!(x.get("theirmega").and_then(|v| v.as_bool()), Some(holders.unwrap() != 1)),
            }
        }
        if w == "0.25" {
            assert!(ws.iter().any(|x| x.get("holders").and_then(|v| v.as_i64()) == Some(2)));
        }
    }
    // team preview with a scorer: their 20 threes, 8 without exactly one holder (4 with both, 4 with
    // neither), each with each lead
    let b = preview();
    for (w, worlds_n, n) in [("1", 60, 0), ("0", 36, 1)] {
        // the owner's preview rules off (`previewmega` would leave out the 4 threes with neither holder)
        let cfg = Config::check(&format!("lookahead@previewms=0,threads=1,builds={},theirmega={},previewmega=0,theirlead=none", builds, w)).unwrap();
        let mut p = LookaheadPlayer::with_scorer(cfg, Box::new(env::scorer::Material::default())).unwrap();
        p.teampreview(&b, &mut Rng::new(1));
        let notes = p.search_notes().unwrap();
        assert_eq!(notes.get("answered_by").and_then(|x| x.as_str()), Some("scorer"));
        let ws = notes.get("worlds").and_then(|x| x.as_arr()).unwrap();
        assert_eq!(ws.len(), worlds_n, "theirmega={}", w);
        assert_eq!(count(&p), n);
        for x in ws {
            let holders = x.get("holders").and_then(|v| v.as_i64());
            assert!(if w == "1" { holders.is_none() } else { holders == Some(1) });
        }
    }
}
