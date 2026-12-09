//! The preview pickers of the doubles live session: the built-in players answer as the environment's seat
//! pickers do on the same view and seed, leads and bench in roster order; given picks are answered as given; a
//! name that is not built in is the caller's. Teams are made up.

use battle::json::Json;
use env::doubles::live::board::{cg_order, TestOfferBoard};
use env::doubles::live::message::read_json;
use env::doubles::live::reply::{check_reply, ReplyKind};
use env::doubles::live::session::{episode_of, LiveConfig, LiveCore, Step};
use env::doubles::seat_picks;
use env::ruleset::DEFAULT_DOUBLES;
use env::teams::{mon_spec, Json as SetJson};
use players::doubles::view::DView;

const TEAM: &str = r#"[
 {"species":"incineroar","item":"sitrusberry","ability":"intimidate","moves":["fakeout","flareblitz","throatchop","partingshot"],"nature":"impish","points":{"hp":32,"atk":0,"def":32,"spa":0,"spd":2,"spe":0},"stats":{"hp":202,"atk":135,"def":156,"spa":90,"spd":112,"spe":80},"gender":"M"},
 {"species":"rillaboom","item":"miracleseed","ability":"grassysurge","moves":["grassyglide","fakeout","woodhammer","highhorsepower"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":194,"def":110,"spa":72,"spd":92,"spe":105},"gender":"M"},
 {"species":"sinistcha","item":"kasibberry","ability":"hospitality","moves":["matchagotcha","lifedew","ragepowder","shadowball"],"nature":"bold","points":{"hp":29,"atk":0,"def":14,"spa":0,"spd":23,"spe":0},"stats":{"hp":175,"atk":72,"def":154,"spa":141,"spd":123,"spe":90}},
 {"species":"whimsicott","item":"focussash","ability":"prankster","moves":["moonblast","tailwind","encore","protect"],"nature":"timid","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":78,"def":105,"spa":129,"spd":95,"spe":184},"gender":"M"},
 {"species":"kingambit","item":"lifeorb","ability":"defiant","moves":["kowtowcleave","suckerpunch","swordsdance","protect"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":205,"def":140,"spa":72,"spd":107,"spe":70},"gender":"F"},
 {"species":"gengar","item":"gengarite","ability":"cursedbody","moves":["protect","perishsong","shadowball","sludgebomb"],"nature":"modest","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":76,"def":80,"spa":200,"spd":95,"spe":162},"gender":"F"}]"#;

const PREVIEW: [&str; 6] = ["garchomp", "ninetalesalola", "excadrill", "corviknight", "arcaninehisui", "glimmora"];

fn j(t: &str) -> Json {
    read_json(t).unwrap_or_else(|e| panic!("{} in {}", e, t))
}

fn start(tag: &str, seat: u8, picks: Option<[u8; 4]>) -> Json {
    let p = picks.map_or(String::new(), |p| format!(r#","picks":[{},{},{},{}]"#, p[0], p[1], p[2], p[3]));
    let prev: Vec<String> = PREVIEW.iter().map(|s| format!("{:?}", s)).collect();
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"battle_start","seat":{},"own_team":{},"opp_preview":[{}]{}}}"#, tag, seat, TEAM, prev.join(","), p))
}

fn preview(tag: &str, replay: bool) -> Json {
    let r = if replay { r#","replay":true"# } else { "" };
    j(&format!(r#"{{"v":"0.1","battle":"{}","type":"preview_request"{}}}"#, tag, r))
}

fn core(picker: &str, seed: u64) -> LiveCore {
    let mut cfg = LiveConfig::new(DEFAULT_DOUBLES);
    cfg.seed = seed;
    cfg.picker = picker.into();
    LiveCore::new(cfg, Box::new(TestOfferBoard)).unwrap()
}

fn picks_of(s: Step) -> ([u8; 4], Json) {
    let r = match s {
        Step::Reply(r) => r,
        s => panic!("not a reply: {:?}", s),
    };
    assert_eq!(check_reply(&r).unwrap(), ReplyKind::Picks);
    let a = r.get("picks").unwrap().as_arr().unwrap();
    let p = [0, 1, 2, 3].map(|k| a[k].as_i64().unwrap() as u8);
    (p, r.get("notes").cloned().expect("notes"))
}

/// The environment's preview views of a battle: our six as the engine reads them, their six as species only.
fn views(seat: usize) -> [DView; 2] {
    let ours: Vec<_> = j(TEAM)
        .as_arr()
        .unwrap()
        .iter()
        .map(|s| {
            let mut s = s.clone();
            let p = s.get("points").unwrap().clone();
            s.set("evs", p);
            mon_spec(&SetJson::parse(&s.to_string()).unwrap()).unwrap()
        })
        .collect();
    let ours: [_; 6] = ours.try_into().unwrap();
    let theirs = PREVIEW.map(|s| cg_engine::sim::MonSpec { species: cg_engine::sim::data::SpeciesId::from_id(s).unwrap(), ability: cg_engine::sim::data::abilities::NOABILITY, ..Default::default() });
    let (a, b) = if seat == 0 { (&ours, &theirs) } else { (&theirs, &ours) };
    [DView::preview(0, a, b), DView::preview(1, b, a)]
}

#[test]
fn the_built_in_pickers_answer_as_the_environment_in_roster_order() {
    for name in ["tower", "max_damage"] {
        for seat in 0..2u8 {
            for (seed, tag) in [(1u64, "k-1"), (7, "k-2"), (31, "k-3")] {
                let mut c = core(name, seed);
                assert!(matches!(c.handle(&start(tag, seat, None)), Step::None));
                let (p, notes) = picks_of(c.handle(&preview(tag, false)));
                assert!(p[0] < p[1] && p[2] < p[3], "{} {:?}", name, p);
                assert!(notes.get("given").and_then(|g| g.as_bool()) != Some(true));
                let e = seat_picks([name, name], &views(seat as usize), episode_of(seed, tag))[seat as usize];
                assert_eq!(cg_order(e), p, "{} seat {} seed {}", name, seat, seed);
                // a second session of the same seed and tag, and a replayed request: the same four
                let mut c2 = core(name, seed);
                let _ = c2.handle(&start(tag, seat, None));
                assert_eq!(picks_of(c2.handle(&preview(tag, true))).0, p);
                assert_eq!(picks_of(c.handle(&preview(tag, false))).0, p);
                assert!(c.anomalies().is_empty(), "{:?}", c.anomalies());
            }
        }
    }
}

#[test]
fn given_picks_are_answered_as_given_by_every_picker() {
    for name in ["random", "tower", "max_damage"] {
        let mut c = core(name, 3);
        let _ = c.handle(&start("k-4", 0, Some([4, 1, 5, 0])));
        let (p, notes) = picks_of(c.handle(&preview("k-4", false)));
        assert_eq!(p, [4, 1, 5, 0]);
        assert_eq!(notes.get("given").and_then(|g| g.as_bool()), Some(true));
    }
}

#[test]
fn a_picker_that_is_not_built_in_is_the_callers() {
    let mut c = core("mypkg:Picker", 3);
    let _ = c.handle(&start("k-5", 0, None));
    match c.handle(&preview("k-5", false)) {
        Step::AskPicks { battle, .. } => assert_eq!(battle, "k-5"),
        s => panic!("not asked: {:?}", s),
    }
    let (p, _) = picks_of(c.answer_picks([5, 2, 4, 0], Json::obj()));
    assert_eq!(p, [2, 5, 0, 4]);
}
