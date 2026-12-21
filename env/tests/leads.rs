//! `lookahead@leads=FILE`: the item odds of the opposing Pokemon that led. The battle is a live log
//! from the live-play client (`env/tests/data/live_meganium_greninja.jsonl`) with a member of
//! their six shown as Charizard.

use battle::json::Json;
use battle::*;
use cg_engine::sim::data::*;
use env::lookahead::{Config, LookaheadPlayer};
use env::scorer::Material;
use env::worlds::{worlds, worlds_led, Checks, Leads, World};
use players::{Player, Rng};

/// 26 of 30 leads Y, as many X as Y over every sighting.
const Y_LEADS: &str = r#"{"charizard": {"all": {"charizarditex": 30, "charizarditey": 30}, "lead": {"charizarditex": 4, "charizarditey": 26}}}"#;

fn item(s: &str) -> ItemId {
    ItemId::from_id(s).unwrap()
}

/// At team preview, their member `i` a Charizard.
fn preview(i: usize) -> Battle {
    let path = format!("{}/tests/data/live_meganium_greninja.jsonl", env!("CARGO_MANIFEST_DIR"));
    let mut b = Builder::new();
    for line in std::fs::read_to_string(path).unwrap().lines().filter(|l| !l.trim().is_empty()) {
        let j = Json::parse(line).unwrap();
        if j.get("type").is_none() {
            b.apply(&Input::Picks(Picks::from_json(&j).unwrap()));
            continue;
        }
        let m = Message::from_json(&j).unwrap();
        let done = matches!(m.body, Body::PreviewRequest { .. });
        b.apply(&Input::Msg(m));
        if done {
            break;
        }
    }
    let mut b = b.battle;
    let m = &mut b.sides[1].team[i];
    m.preview = SpeciesId::from_id("charizard");
    if m.species.is_some() {
        m.species = m.preview;
    }
    b
}

/// The battle with member `lead` in first, then `later`.
fn entered(mut b: Battle, lead: usize, later: &[usize]) -> Battle {
    for &i in std::iter::once(&lead).chain(later) {
        let m = &mut b.sides[1].team[i];
        m.seen = true;
        m.species = m.preview;
        m.was_lead = i == lead;
    }
    b
}

fn draw(b: &Battle, leads: Option<&Leads>) -> Vec<World> {
    worlds_led(b, &env::sets::default_builds(), 64, None, leads, 7, 2, &|_| false, Checks { theirmega: 1.0, ..Checks::default() })
}

/// The weight share of the worlds holding member `slot` that give it `it`.
fn share(ws: &[World], slot: u8, it: &str) -> f64 {
    let (mut x, mut all) = (0.0, 0.0);
    for w in ws {
        for m in w.members.iter().filter(|m| m.slot == slot) {
            all += w.weight;
            if m.guess.item == Some(item(it)) {
                x += w.weight;
            }
        }
    }
    x / all
}

#[test]
fn the_factor_is_the_rule() {
    let l = Leads::from_json(Y_LEADS).unwrap();
    let t = env::sets::default_builds();
    let sp = SpeciesId::from_id("charizard").unwrap();
    // 30 leads, 15 of each expected
    assert!((l.factor(sp, item("charizarditex")) - 7.0 / 18.0).abs() < 1e-12);
    assert!((l.factor(sp, item("charizarditey")) - 29.0 / 18.0).abs() < 1e-12);
    // in neither count: exactly 1; so too a species the file lacks, and one never seen to lead
    assert_eq!(l.factor(sp, item("leftovers")), 1.0);
    assert_eq!(l.factor(SpeciesId::from_id("garchomp").unwrap(), item("focussash")), 1.0);
    let none = Leads::from_json(r#"{"charizard": {"all": {"charizarditex": 9}, "lead": {}}}"#).unwrap();
    assert_eq!(none.factor(sp, item("charizarditex")), 1.0);
    // the bounds
    let far = Leads::from_json(r#"{"charizard": {"all": {"charizarditex": 400, "charizarditey": 4}, "lead": {"charizarditey": 400}}}"#).unwrap();
    assert_eq!((far.factor(sp, item("charizarditex")), far.factor(sp, item("charizarditey"))), (0.25, 4.0));
    // over its mean, the table's mean stays at 1
    let cs = t.get(sp);
    let total: f64 = cs.iter().map(|c| c.count as f64).sum();
    let mean: f64 = cs.iter().map(|c| c.count as f64 / total * l.relative(sp, cs, c.spec.item)).sum();
    assert!((mean - 1.0).abs() < 1e-9, "{}", mean);
}

/// A live case (turn 9 of a ladder battle): Golisopite in all 140 sightings of Golisopod, its leads
/// included. Its leads say nothing new, and an item never confirmed (Assault Vest) loses nothing for it: the
/// worlds are the same to the last bit.
#[test]
fn a_lead_golisopod_keeps_its_hidden_items() {
    let l = Leads::from_json(r#"{"golisopod": {"all": {"golisopite": 140}, "lead": {"golisopite": 90}}}"#).unwrap();
    let mut b = preview(0);
    b.sides[1].team[0].preview = SpeciesId::from_id("golisopod");
    let b = entered(b, 0, &[]);
    let t = env::sets::default_builds();
    let sp = SpeciesId::from_id("golisopod").unwrap();
    assert!(t.get(sp).iter().any(|c| c.spec.item != item("golisopite")), "the table has another item");
    assert!(t.get(sp).iter().all(|c| l.factor(sp, c.spec.item) == 1.0));
    assert_eq!(format!("{:?}", draw(&b, None)), format!("{:?}", draw(&b, Some(&l))));
}

#[test]
fn a_lead_charizard_moves_towards_y_and_a_later_one_does_not() {
    let l = Leads::from_json(Y_LEADS).unwrap();
    let led = entered(preview(0), 0, &[]);
    let (off, on) = (draw(&led, None), draw(&led, Some(&l)));
    let (x0, y0, x1, y1) = (share(&off, 0, "charizarditex"), share(&off, 0, "charizarditey"), share(&on, 0, "charizarditex"), share(&on, 0, "charizarditey"));
    println!("lead Charizard: X {:.3} -> {:.3}, Y {:.3} -> {:.3}", x0, x1, y0, y1);
    assert!(x0 > 0.1 && y0 > 0.1 && x1 < x0 - 0.05 && y1 > y0 + 0.05);
    // still the lead after another came in
    let after = entered(preview(0), 0, &[1]);
    assert!(share(&draw(&after, Some(&l)), 0, "charizarditey") > share(&draw(&after, None), 0, "charizarditey") + 0.05);
    // it came in later, or has not come in: the worlds are the same to the last bit
    for b in [entered(preview(0), 1, &[0]), entered(preview(0), 1, &[]), preview(0)] {
        assert_eq!(format!("{:?}", draw(&b, None)), format!("{:?}", draw(&b, Some(&l))));
    }
}

#[test]
fn a_shown_stone_wins() {
    let l = Leads::from_json(Y_LEADS).unwrap();
    let mut b = entered(preview(0), 0, &[]);
    b.sides[1].team[0].item = ItemState::Held(item("charizarditex"));
    assert_eq!(share(&draw(&b, Some(&l)), 0, "charizarditex"), 1.0);
}

#[test]
fn without_the_option_nothing_changes() {
    let empty = Leads::from_json("{}").unwrap();
    let t = env::sets::default_builds();
    for b in [preview(0), entered(preview(0), 0, &[]), entered(preview(0), 1, &[0])] {
        let plain = format!("{:?}", worlds(&b, &t, 24, None, 3, 2, &|_| false, Checks::default()));
        for l in [None, Some(&empty)] {
            assert_eq!(plain, format!("{:?}", worlds_led(&b, &t, 24, None, l, 3, 2, &|_| false, Checks::default())));
        }
    }
}

#[test]
fn at_preview_the_lead_of_each_world() {
    let dir = std::env::temp_dir().join(format!("cg-leads-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("leads.json");
    std::fs::write(&path, Y_LEADS).unwrap();
    let path = path.to_str().unwrap().replace('\\', "/");
    let b = preview(0);
    let run = |opt: &str| {
        let c = Config::check(&format!("lookahead@worlds=40,previewms=0,threads=1,previewdraws=4,theirlead=none,previewmega=0,theirmega=1{}", opt)).unwrap();
        let mut p = LookaheadPlayer::with_scorer(c, Box::new(Material::default())).unwrap();
        p.teampreview(&b, &mut Rng::new(1));
        let n = Json::parse(&p.search_notes().unwrap().to_string()).unwrap();
        // (all the weight, that of entries Charizard leads, of those it leads with Y, and the same with Y where it does not lead)
        let (mut all, mut lead, mut lead_y, mut rest, mut rest_y) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for w in n.get("worlds").unwrap().as_arr().unwrap() {
            let x = w.get("weight").unwrap().as_f64().unwrap();
            all += x;
            for (k, m) in w.get("three").unwrap().as_arr().unwrap().iter().enumerate() {
                if m.get("mon").and_then(|s| s.as_str()) == Some("charizard") {
                    let y = m.get("item").and_then(|s| s.as_str()) == Some("charizarditey");
                    let (a, c) = if k == 0 { (&mut lead, &mut lead_y) } else { (&mut rest, &mut rest_y) };
                    *a += x;
                    *c += if y { x } else { 0.0 };
                }
            }
        }
        (all, lead, lead_y / lead, rest_y / rest)
    };
    let (off, on) = (run(""), run(&format!(",leads={}", path)));
    println!("preview (weight, Charizard leads, Y when it leads, Y when not): {:?} -> {:?}", off, on);
    assert!((off.0 - on.0).abs() < 1e-9, "the weights sum as before");
    assert!(on.2 > off.2 + 0.05 && (on.3 - off.3).abs() < 0.03);
    assert!((on.1 / off.1 - 1.0).abs() < 0.15, "the lead's own odds hardly move");
    // the option: a file, worlds
    assert_eq!(Config::check(&format!("lookahead@leads={}", path)).unwrap().leads.as_deref(), Some(path.as_str()));
    assert!(env::builtin::unknown_name(&format!("lookahead@worlds=1,leads={}", path)).contains("worlds=2 or more"));
    assert!(env::builtin::unknown_name("lookahead@leads=no-such-file.json").contains("leads"));
    assert!(Leads::from_json(r#"{"nosuchmon": {"all": {}, "lead": {}}}"#).unwrap_err().contains("unknown species"));
    assert!(Leads::from_json(r#"{"charizard": {"all": {"nosuchitem": 1}, "lead": {}}}"#).unwrap_err().contains("unknown item"));
    assert!(Leads::from_json(r#"{"charizard": {"all": {}}}"#).unwrap_err().contains("lead"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The live-play client's own leads file reads, when `CG_LEADS` names it.
#[test]
fn a_given_file_reads() {
    if let Ok(p) = std::env::var("CG_LEADS") {
        env::worlds::leads_file(&p).unwrap();
    }
}
