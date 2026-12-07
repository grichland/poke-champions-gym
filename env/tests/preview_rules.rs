//! The owner's two team preview rules on their worlds (0.9.0.dev14, 7 Dec 2026), at team preview with a
//! scorer only: `theirlead` (default `grimmsnarl+ninetales+ninetalesalola`; when a listed species is among
//! their six only the (world, lead) entries it leads are kept) and then `previewmega` (default 1: the entries
//! whose three holds no Mega Stone holder are left out). Either rule changes nothing where it would leave
//! nothing; the weights kept are not renormalised (the weighted mean divides by their sum) and the worst term
//! sees only the entries kept. `theirlead=none,previewmega=0` is the preview as before (the pinned digest of
//! env/tests/scorer_playouts.rs comes back with it). The six is pcsa's live log of 4 Dec
//! (`env/tests/data/live_meganium_greninja.jsonl`: their six hold Meganium and Greninja), with a member's
//! preview species replaced where a test needs Grimmsnarl or Ninetales.

use battle::json::Json;
use battle::*;
use cg_engine::sim::data::*;
use env::lookahead::{Config, LookaheadPlayer, THEIRLEAD_DEFAULT};
use env::scorer::{Batch, Position, Scorer};
use players::{Player, Rng};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

const FILE: &str = "live_meganium_greninja.jsonl";

/// The Battle after the live messages of `file` up to the first message `stop` names (applied).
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

/// At team preview.
fn preview() -> Battle {
    replay_until(FILE, &|x| matches!(x, Body::PreviewRequest { .. }))
}

/// At decision request `seq`.
fn at(seq: i64) -> Battle {
    replay_until(FILE, &|x| matches!(x, Body::DecisionRequest { seq: q, .. } if *q == seq))
}

/// Every Meganium and Greninja holds its Mega Stone (the others have no build: the fill's, which never
/// gives a Mega Stone): of the 20 threes 4 hold none, 4 hold two.
const STONES: &str = r#"{"Greninja":[{"count":3,"item":"Greninjite","ability":"Protean","moves":["Sludge Wave","Dark Pulse","Hydro Pump","Ice Beam"],"nature":"Timid","evs":{"hp":2,"spa":32,"spe":32}}],
    "Meganium":[{"count":3,"item":"Meganiumite","ability":"Overgrow","moves":["Solar Beam","Giga Drain","Earth Power","Synthesis"],"nature":"Modest","evs":{"hp":2,"spa":32,"spe":32}}]}"#;

/// No Meganium or Greninja holds a Mega Stone: no three holds a holder.
const NO_STONES: &str = r#"{"Greninja":[{"count":3,"item":"Life Orb","ability":"Protean","moves":["Sludge Wave","Dark Pulse","Hydro Pump","Ice Beam"],"nature":"Timid","evs":{"hp":2,"spa":32,"spe":32}}],
    "Meganium":[{"count":3,"item":"Leftovers","ability":"Overgrow","moves":["Solar Beam","Giga Drain","Earth Power","Synthesis"],"nature":"Modest","evs":{"hp":2,"spa":32,"spe":32}}]}"#;

fn path_of(text: &'static str) -> String {
    static P: std::sync::OnceLock<Mutex<Vec<(&'static str, String)>>> = std::sync::OnceLock::new();
    let mut v = P.get_or_init(Default::default).lock().unwrap();
    if let Some((_, p)) = v.iter().find(|x| x.0 == text) {
        return p.clone();
    }
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cg-preview-rules-{}-{}", std::process::id(), n));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("builds.json");
    std::fs::write(&p, text).unwrap();
    let p = p.to_str().unwrap().replace('\\', "/");
    v.push((text, p.clone()));
    p
}

fn species_at(b: &Battle, i: usize) -> SpeciesId {
    let m = &b.sides[1].team[i];
    m.species.or(m.preview).unwrap()
}

fn slot(b: &Battle, sp: &str) -> u8 {
    let id = SpeciesId::from_id(sp).unwrap();
    (0..6u8).find(|&i| species_at(b, i as usize) == id).unwrap()
}

/// Their members that hold no stone in any build here (neither Meganium nor Greninja), in index order.
fn plain_slots(b: &Battle) -> Vec<u8> {
    let (me, gr) = (slot(b, "meganium"), slot(b, "greninja"));
    (0..6u8).filter(|&i| i != me && i != gr).collect()
}

/// `b` with their member `i` shown as `sp` at team preview.
fn shown_as(mut b: Battle, i: u8, sp: &str) -> Battle {
    let m = &mut b.sides[1].team[i as usize];
    assert!(m.species.is_none() || m.species == m.preview);
    m.preview = Some(SpeciesId::from_id(sp).unwrap());
    if m.species.is_some() {
        m.species = m.preview;
    }
    b
}

/// A scorer whose value depends on our option and their world, uniform odds; keeps every batch's world ids.
struct ByWorld {
    seen: Arc<Mutex<Vec<(bool, u8, Vec<String>)>>>,
}

impl Scorer for ByWorld {
    fn scale(&self) -> (f64, f64) {
        (-1.0, 1.0)
    }
    fn score(&mut self, b: &Batch, values: &mut [f32], odds: &mut [f32]) -> Result<(), String> {
        self.seen.lock().unwrap().push((b.preview, b.call, b.worlds.clone()));
        for (i, p) in b.positions.iter().enumerate() {
            values[i] = value(p);
        }
        odds.iter_mut().for_each(|x| *x = 1.0);
        Ok(())
    }
}

fn value(p: &Position) -> f32 {
    ((p.ours as u32 * 7 + p.world as u32 * 13) % 17) as f32 / 17.0 - 0.5
}

/// One team preview of `b` with `opts` (and `builds` from `text` unless empty, no time limit, one thread): the notes,
/// the rule counts and the batches' (preview, call, world ids).
fn run(b: &Battle, text: &'static str, opts: &str) -> (Json, BTreeMap<&'static str, u64>, Vec<(bool, u8, Vec<String>)>) {
    // no builds file with `text` empty (`worlds=1` refuses one): the shipped pool's table
    let builds = if text.is_empty() { String::new() } else { format!(",builds={}", path_of(text)) };
    let name = format!("lookahead@previewms=0,threads=1{}{}{}", builds, if opts.is_empty() { "" } else { "," }, opts);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut p = LookaheadPlayer::with_scorer(Config::check(&name).unwrap(), Box::new(ByWorld { seen: seen.clone() })).unwrap();
    let picks = p.teampreview(b, &mut Rng::new(1));
    let n = Json::parse(&p.search_notes().expect("preview notes").to_string()).unwrap();
    assert_eq!(n.get("answered_by").and_then(|x| x.as_str()), Some("scorer"), "{}", name);
    assert_eq!(picks_of(&n), picks);
    let f: BTreeMap<&'static str, u64> = p.fired().into_iter().collect();
    assert_eq!(f["builds_incomplete"], 0);
    let s = seen.lock().unwrap().clone();
    (n, f, s)
}

fn arr(j: &Json, k: &str) -> Vec<Json> {
    j.get(k).and_then(|x| x.as_arr()).unwrap_or_else(|| panic!("no array {}", k)).to_vec()
}

fn picks_of(j: &Json) -> [u8; 3] {
    let v: Vec<u8> = arr(j, "picks").iter().map(|x| x.as_f64().unwrap() as u8).collect();
    [v[0], v[1], v[2]]
}

/// A preview world of the notes: id, lead's preview index, the three's preview indices, weight, holders
/// (None without `theirmega` below 1).
#[derive(Clone, Debug, PartialEq)]
struct W {
    id: String,
    lead: u8,
    three: Vec<u8>,
    weight: f64,
    holders: Option<i64>,
}

fn worlds(n: &Json) -> Vec<W> {
    arr(n, "worlds")
        .iter()
        .map(|w| {
            let id = w.get("id").unwrap().as_str().unwrap().to_string();
            // `c013-d0-r0-l1`
            let three: Vec<u8> = id[1..4].bytes().map(|c| c - b'0').collect();
            let lead = id.rsplit("-l").next().unwrap().parse::<u8>().unwrap();
            assert!(three.contains(&lead), "{}", id);
            W { id, lead, three, weight: w.get("weight").unwrap().as_f64().unwrap(), holders: w.get("holders").and_then(|x| x.as_i64()) }
        })
        .collect()
}

fn by_id(ws: &[W]) -> BTreeMap<String, W> {
    ws.iter().map(|w| (w.id.clone(), w.clone())).collect()
}

/// Every option's `mean` and `worst` in the notes are the weighted mean over the worlds kept, divided by
/// their weights' sum, and the worst over them alone (`scorer::blended`); the batch holds those worlds only.
fn check_blend(n: &Json, batches: &[(bool, u8, Vec<String>)]) {
    let ws = worlds(n);
    let used = n.get("world_count").unwrap().as_i64().unwrap() as usize;
    assert_eq!(used, ws.len(), "previewms=0: every world kept is used");
    let first = batches.iter().find(|x| x.0 && x.1 == 1).unwrap();
    assert_eq!(first.2, ws.iter().map(|w| w.id.clone()).collect::<Vec<_>>());
    let matrix = arr(n, "matrix");
    let total: f64 = ws.iter().map(|w| w.weight).sum();
    for (o, (opt, row)) in arr(n, "options").iter().zip(&matrix).enumerate() {
        // null: a position not built (left out of the mean and the worst)
        let row: Vec<Option<f64>> = row.as_arr().unwrap().iter().map(|x| x.as_f64()).collect();
        assert_eq!(row.len(), ws.len());
        let ok: Vec<(f64, f64)> = row.iter().zip(&ws).filter_map(|(v, w)| v.map(|v| (v, w.weight))).collect();
        assert!(ok.len() * 10 >= ws.len() * 9, "most positions built");
        let total: f64 = if ok.len() == ws.len() { total } else { ok.iter().map(|x| x.1).sum() };
        let mean: f64 = ok.iter().map(|(v, w)| v * w).sum::<f64>() / total;
        let worst = ok.iter().map(|x| x.0).fold(f64::INFINITY, f64::min);
        let got = |k: &str| opt.get(k).unwrap().as_f64().unwrap();
        assert!((got("mean") - mean).abs() < 1e-9 && (got("worst") - worst).abs() < 1e-12, "option {}", o);
    }
}

/// Notes without the times (and, with `rules`, without the rules' keys).
fn timeless(j: &Json, rules: bool) -> Json {
    match j {
        Json::Obj(m) => {
            let mut o = Json::obj();
            for (k, v) in m {
                if ["ms", "obs_ms", "scorer_ms"].contains(&k.as_str()) || (rules && ["theirlead", "previewmega"].contains(&k.as_str())) {
                    continue;
                }
                o.set(k, timeless(v, rules));
            }
            o
        }
        Json::Arr(v) => Json::from(v.iter().map(|x| timeless(x, rules)).collect::<Vec<_>>()),
        x => x.clone(),
    }
}

/// (1) `previewmega=1` (the default) leaves out the (world, lead) entries whose three holds no Mega Stone
/// holder and keeps those holding one or two, at their weights (not renormalised); the blend is over the
/// entries kept; noted and counted.
#[test]
fn previewmega_leaves_out_the_threes_without_a_holder() {
    let b = preview();
    let (off, f_off, _) = run(&b, STONES, "theirlead=none,previewmega=0");
    let (on, f_on, batches) = run(&b, STONES, "theirlead=none");
    let (w_off, w_on) = (worlds(&off), worlds(&on));
    assert_eq!(w_off.len(), 60);
    // 4 of the 20 threes hold neither Meganium nor Greninja: 12 entries
    assert_eq!(w_off.iter().filter(|w| w.holders == Some(0)).count(), 12);
    assert_eq!(w_on.len(), 48);
    let keep: Vec<&W> = w_off.iter().filter(|w| w.holders.unwrap() >= 1).collect();
    assert_eq!(w_on.iter().map(|w| &w.id).collect::<Vec<_>>(), keep.iter().map(|w| &w.id).collect::<Vec<_>>(), "the same order");
    for (a, x) in w_on.iter().zip(&keep) {
        assert_eq!(a, *x, "the same weight");
    }
    assert!(w_on.iter().any(|w| w.holders == Some(1)) && w_on.iter().any(|w| w.holders == Some(2)), "one and two holders stay");
    assert_eq!(on.get("previewmega").and_then(|x| x.as_i64()), Some(12));
    assert!(on.get("theirlead").is_none() && off.get("previewmega").is_none() && off.get("theirlead").is_none());
    assert_eq!((f_on["previewmega"], f_off["previewmega"], f_on["theirlead"]), (1, 0, 0));
    let sc = on.get("scorer").unwrap();
    assert_eq!(sc.get("worlds_available").and_then(|x| x.as_i64()), Some(48));
    check_blend(&on, &batches);
    // the weights kept sum to less than 1: not renormalised
    let total: f64 = w_on.iter().map(|w| w.weight).sum();
    assert!(total < 1.0 - 1e-6 && total > 0.5, "{}", total);
    // with the same draws `theirmega=1` (its weights alone, so another order) keeps the same entries
    let (on1, _, _) = run(&b, STONES, "theirlead=none,theirmega=1");
    let ids = |ws: &[W]| ws.iter().map(|w| w.id.clone()).collect::<BTreeSet<_>>();
    assert_eq!(ids(&worlds(&on1)), ids(&w_on));
    // `previewdraws`: every draw is cut alike
    let (d2, _, _) = run(&b, STONES, "theirlead=none,previewdraws=2");
    assert!(worlds(&d2).iter().all(|w| w.holders.unwrap() >= 1));
    assert!(worlds(&d2).len() >= 48 * 2 - 12 && d2.get("previewmega").and_then(|x| x.as_i64()).unwrap() > 0);
}

/// (2) Where no three can hold a holder, `previewmega` would leave nothing: nothing changes (noted null,
/// not counted), the preview as with `previewmega=0` but the key.
#[test]
fn previewmega_without_a_holder_changes_nothing() {
    let b = preview();
    let (off, _, _) = run(&b, NO_STONES, "theirlead=none,previewmega=0");
    let (on, f, _) = run(&b, NO_STONES, "theirlead=none");
    assert_eq!(worlds(&on).len(), 60);
    assert!(worlds(&on).iter().all(|w| w.holders == Some(0)));
    assert!(matches!(on.get("previewmega"), Some(Json::Null)));
    assert_eq!(f["previewmega"], 0);
    assert_eq!(timeless(&on, true).to_string(), timeless(&off, true).to_string());
}

/// With `worlds=1` (the fill's builds per three, on the shipped pool's table) the rule acts on the same
/// entries: those kept are the entries of `previewmega=0` in order, at their weights, fewer by the number
/// noted (or all of them, noted null).
#[test]
fn previewmega_with_one_world() {
    let b = preview();
    let (off, _, _) = run(&b, "", "worlds=1,theirlead=none,previewmega=0");
    let (on, f, batches) = run(&b, "", "worlds=1,theirlead=none");
    let (w_off, w_on) = (worlds(&off), worlds(&on));
    assert_eq!(w_off.len(), 60);
    let all = by_id(&w_off);
    assert!(w_on.iter().all(|w| all[&w.id] == *w));
    match on.get("previewmega").unwrap() {
        Json::Null => assert!(w_on.len() == 60 && f["previewmega"] == 0),
        n => assert!(n.as_i64() == Some((60 - w_on.len()) as i64) && f["previewmega"] == 1),
    }
    check_blend(&on, &batches);
}

/// (3, 4) A listed species among their six (Grimmsnarl, Ninetales, Ninetales-Alola) leads every entry kept:
/// the 10 threes holding it, each with it as lead, at their weights; with `previewmega` too, those of them
/// holding a holder. Noted and counted; a species not listed (`theirlead=grimmsnarl` against Ninetales)
/// changes nothing.
#[test]
fn theirlead_keeps_the_entries_it_leads() {
    let base = preview();
    for (k, sp) in ["grimmsnarl", "ninetales", "ninetalesalola"].into_iter().enumerate() {
        let s = plain_slots(&base)[k];
        let b = shown_as(base.clone(), s, sp);
        let (off, _, _) = run(&b, STONES, "theirlead=none,previewmega=0");
        let (lead, f, batches) = run(&b, STONES, "previewmega=0");
        let all = by_id(&worlds(&off));
        let ws = worlds(&lead);
        assert_eq!(ws.len(), 10, "{}", sp);
        assert!(ws.iter().all(|w| w.lead == s && all[&w.id] == *w), "{}", sp);
        let threes: BTreeSet<Vec<u8>> = ws.iter().map(|w| w.three.clone()).collect();
        assert_eq!(threes.len(), 10);
        let t = lead.get("theirlead").unwrap();
        assert_eq!(arr(t, "leads").iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>(), vec![sp.to_string()]);
        assert_eq!(t.get("removed").and_then(|x| x.as_i64()), Some(50));
        assert!(lead.get("previewmega").is_none());
        assert_eq!((f["theirlead"], f["previewmega"]), (1, 0));
        check_blend(&lead, &batches);
        // both rules (the defaults): theirlead first, then previewmega on what is left
        let (both, f, _) = run(&b, STONES, "");
        let wb = worlds(&both);
        let want: Vec<&W> = ws.iter().filter(|w| w.holders.unwrap() >= 1).collect();
        assert!(!want.is_empty() && want.len() < ws.len());
        assert_eq!(wb.iter().collect::<Vec<_>>(), want);
        assert_eq!(both.get("theirlead").unwrap().get("removed").and_then(|x| x.as_i64()), Some(50));
        assert_eq!(both.get("previewmega").and_then(|x| x.as_i64()), Some((ws.len() - want.len()) as i64));
        assert_eq!((f["theirlead"], f["previewmega"]), (1, 1));
        // a species not listed changes nothing
        if sp != "grimmsnarl" {
            let (other, f, _) = run(&b, STONES, "theirlead=grimmsnarl,previewmega=0");
            assert_eq!(worlds(&other).len(), 60);
            assert!(matches!(other.get("theirlead"), Some(Json::Null)));
            assert_eq!(f["theirlead"], 0);
        }
    }
}

/// (5) Grimmsnarl and Ninetales-Alola both among their six: either may lead; every three holding one of
/// them is kept once per listed member it holds (10 + 10 entries, the 4 threes with both twice).
#[test]
fn theirlead_with_two_present_lets_either_lead() {
    let base = preview();
    let ps = plain_slots(&base);
    let (g, n) = (ps[0], ps[1]);
    let b = shown_as(shown_as(base, g, "grimmsnarl"), n, "ninetalesalola");
    let (off, _, _) = run(&b, STONES, "theirlead=none,previewmega=0");
    let (on, f, batches) = run(&b, STONES, "previewmega=0");
    let all = by_id(&worlds(&off));
    let ws = worlds(&on);
    assert_eq!(ws.len(), 20);
    assert!(ws.iter().all(|w| (w.lead == g || w.lead == n) && all[&w.id] == *w));
    assert_eq!(ws.iter().filter(|w| w.lead == g).count(), 10);
    assert_eq!(ws.iter().filter(|w| w.three.contains(&g) && w.three.contains(&n)).count(), 8);
    let want: BTreeSet<String> = all.values().filter(|w| w.lead == g || w.lead == n).map(|w| w.id.clone()).collect();
    assert_eq!(ws.iter().map(|w| w.id.clone()).collect::<BTreeSet<_>>(), want);
    let t = on.get("theirlead").unwrap();
    // the listed species present, in the option's order (the default lists Grimmsnarl first)
    assert_eq!(arr(t, "leads").iter().map(|x| x.as_str().unwrap()).collect::<Vec<_>>(), vec!["grimmsnarl", "ninetalesalola"]);
    assert_eq!(t.get("removed").and_then(|x| x.as_i64()), Some(40));
    assert_eq!(f["theirlead"], 1);
    check_blend(&on, &batches);
}

/// (6) `theirlead=none,previewmega=0` is the preview as before: every entry, no key added, nothing
/// counted, with Grimmsnarl and stone holders in their six; where neither rule can act the default's
/// preview equals it but the two keys (null). That this is 0.9.0.dev14's preview before the rules bit
/// for bit is held by env/tests/scorer_playouts.rs (`DIGEST_DEV14` with them off).
#[test]
fn both_off_is_the_preview_as_before() {
    let base = preview();
    let b = shown_as(base.clone(), plain_slots(&base)[0], "grimmsnarl");
    let (off, f, _) = run(&b, STONES, "theirlead=none,previewmega=0");
    assert_eq!(worlds(&off).len(), 60);
    assert!(off.get("theirlead").is_none() && off.get("previewmega").is_none());
    assert_eq!((f["theirlead"], f["previewmega"]), (0, 0));
    let (a, _, _) = run(&base, NO_STONES, "theirlead=none,previewmega=0");
    let (d, f, _) = run(&base, NO_STONES, "");
    assert!(matches!(d.get("theirlead"), Some(Json::Null)) && matches!(d.get("previewmega"), Some(Json::Null)));
    assert_eq!((f["theirlead"], f["previewmega"]), (0, 0));
    assert_eq!(timeless(&d, true).to_string(), timeless(&a, false).to_string());
}

/// The turn search is not touched: in a battle with Grimmsnarl shown and stone holders, its worlds and
/// choice are the same with the rules on and off.
#[test]
fn the_turn_search_is_unchanged() {
    let base = at(2);
    let s = plain_slots(&base).into_iter().find(|&i| !base.sides[1].team[i as usize].seen).unwrap();
    let b = shown_as(base, s, "grimmsnarl");
    let go = |opts: &str| {
        let mut p = LookaheadPlayer::new(Config::check(&format!("lookahead@depth=1,builds={},{}", path_of(STONES), opts)).unwrap());
        let a = p.choose_move(&b, ReqKind::Turn, &mut Rng::new(1));
        let n = p.search_notes().unwrap();
        let ws: Vec<(String, f64)> = n.get("worlds").and_then(|x| x.as_arr()).unwrap().iter().map(|w| (w.get("id").unwrap().as_str().unwrap().to_string(), w.get("weight").unwrap().as_f64().unwrap())).collect();
        let f: BTreeMap<&'static str, u64> = p.fired().into_iter().collect();
        assert_eq!((f["theirlead"], f["previewmega"]), (0, 0));
        (a, ws)
    };
    assert_eq!(go("theirlead=grimmsnarl,previewmega=1"), go("theirlead=none,previewmega=0"));
}

/// The playouts (`previewplayouts=1`) start from the entries kept: every batch's worlds are among them.
#[test]
fn the_playouts_use_the_entries_kept() {
    let base = preview();
    let s = plain_slots(&base)[0];
    let b = shown_as(base, s, "grimmsnarl");
    let (n, _, batches) = run(&b, STONES, "previewplayouts=1,previewturns=3");
    let kept: BTreeSet<String> = worlds(&n).iter().map(|w| w.id.clone()).collect();
    assert!(!kept.is_empty() && kept.len() < 10);
    assert!(n.get("playouts").is_some());
    let later: Vec<&(bool, u8, Vec<String>)> = batches.iter().filter(|x| x.0 && x.1 >= 2).collect();
    assert!(!later.is_empty(), "the playouts called the scorer");
    for (_, _, ids) in later {
        assert!(ids.iter().all(|id| kept.contains(id)), "{:?}", ids);
    }
}

/// (7) The options: `theirlead` species ids joined by `+` or `none`, an unknown id refused; `previewmega`
/// 0 or 1, 2 refused; the defaults.
#[test]
fn the_options_parse() {
    let d = Config::default();
    assert_eq!(d.theirlead, THEIRLEAD_DEFAULT.to_vec());
    assert_eq!(THEIRLEAD_DEFAULT.iter().map(|s| s.id()).collect::<Vec<_>>(), vec!["grimmsnarl", "ninetales", "ninetalesalola"]);
    assert!(d.previewmega);
    assert_eq!(Config::check("lookahead").unwrap().theirlead, THEIRLEAD_DEFAULT.to_vec());
    let c = Config::check("lookahead@theirlead=none").unwrap();
    assert!(c.theirlead.is_empty() && c.given.iter().any(|k| k == "theirlead"));
    assert_eq!(Config::check("lookahead@theirlead=grimmsnarl").unwrap().theirlead, vec![species::GRIMMSNARL]);
    assert_eq!(Config::check("lookahead@theirlead=ninetalesalola+grimmsnarl").unwrap().theirlead, vec![species::NINETALESALOLA, species::GRIMMSNARL]);
    assert!(!Config::check("lookahead@previewmega=0").unwrap().previewmega);
    assert!(Config::check("lookahead@previewmega=1").unwrap().previewmega);
    for bad in ["theirlead=notamon", "theirlead=", "theirlead=grimmsnarl+", "previewmega=2", "previewmega=x", "previewmega=-1"] {
        let e = Config::check(&format!("lookahead@{}", bad)).unwrap_err();
        assert!(e.contains(bad.split('=').next().unwrap()), "{}: {}", bad, e);
    }
    assert!(env::lookahead::OPTIONS.contains("theirlead=SPECIES[+SPECIES...]|none") && env::lookahead::OPTIONS.contains("previewmega 0|1"));
    assert!(env::lookahead::RULES.ends_with(&["theirmega", "theirlead", "previewmega"]));
}

/// A cut that would keep only entries of weight 0 (a brings rate of 0 gives its threes weight 0) changes
/// nothing, for either rule, so the weighted mean and the playouts' draw keep weight to work with; with
/// every weight 0 the cut goes ahead as by count.
#[test]
fn a_cut_to_weight_zero_changes_nothing() {
    use env::lookahead::{preview_rules, PreviewCut};
    use env::worlds::World;
    let base = preview();
    let (g, o) = (plain_slots(&base)[0], plain_slots(&base)[1]);
    let b = shown_as(base, g, "grimmsnarl");
    let w = |three: &str, holders: u8| World { completion: 0, three: three.to_string(), draw: 0, weight: 0.0, members: Vec::new(), holders, theirmega: None };
    let ids = |es: &[(World, u8, f64)]| es.iter().map(|e| (e.0.three.clone(), e.1, e.2)).collect::<Vec<_>>();
    let gs = vec![species::GRIMMSNARL];
    // theirlead: only the Grimmsnarl-led entry, of weight 0, would be left
    let mut es = vec![(w("012", 1), o, 0.5), (w("012", 1), g, 0.0)];
    let before = ids(&es);
    let cut = preview_rules(&b, &mut es, &gs, false);
    assert_eq!(ids(&es), before);
    assert_eq!(cut, PreviewCut { theirlead: Some((gs.clone(), 0)), previewmega: None });
    // previewmega: only the holder's entry, of weight 0, would be left
    let mut es = vec![(w("012", 0), o, 0.5), (w("013", 1), o, 0.0)];
    let before = ids(&es);
    let cut = preview_rules(&b, &mut es, &[], true);
    assert_eq!(ids(&es), before);
    assert_eq!(cut, PreviewCut { theirlead: None, previewmega: Some(0) });
    // with weight left, both cut
    let mut es = vec![(w("012", 0), g, 0.4), (w("013", 1), g, 0.2), (w("013", 1), o, 0.3)];
    let cut = preview_rules(&b, &mut es, &gs, true);
    assert_eq!(ids(&es), vec![("013".to_string(), g, 0.2)]);
    assert_eq!(cut, PreviewCut { theirlead: Some((gs.clone(), 1)), previewmega: Some(1) });
    // every weight 0: the cut goes by count
    let mut es = vec![(w("012", 0), g, 0.0), (w("013", 1), o, 0.0)];
    let cut = preview_rules(&b, &mut es, &gs, false);
    assert_eq!(ids(&es), vec![("012".to_string(), g, 0.0)]);
    assert_eq!(cut, PreviewCut { theirlead: Some((gs, 1)), previewmega: None });
}
