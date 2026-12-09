//! The writer on made-up rows.

use super::*;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::Volatile;

fn spec(species: &str, ability: &str, item: &str, moves: &[&str]) -> MonSpec {
    let mut m = [MoveId::NONE; 4];
    for (i, x) in moves.iter().enumerate() {
        m[i] = MoveId::from_id(x).unwrap();
    }
    MonSpec {
        species: SpeciesId::from_id(species).unwrap(),
        ability: AbilityId::from_id(ability).unwrap(),
        item: ItemId::from_id(item).unwrap_or(ItemId::NONE),
        moves: m,
        nmoves: moves.len() as u8,
        nature: nature_from_id("serious").unwrap(),
        evs: [0; 6],
        gender: 1,
    }
}

fn sheets() -> [[MonSpec; 6]; 2] {
    let a = ["garchomp", "kingambit", "gholdengo", "primarina", "dondozo", "tatsugiri"].map(|n| spec(n, "innerfocus", "", &["protect", "acidspray"]));
    let b = ["incineroar", "gengar", "dragonite", "sinistcha", "talonflame", "pelipper"].map(|n| spec(n, "innerfocus", "", &["protect"]));
    [a, b]
}

const PICKS: [[u8; 4]; 2] = [[0, 1, 2, 3], [0, 1, 2, 3]];

/// A writer after the start, with the State `st` as the one before the next step.
fn writer_at(t: &[[MonSpec; 6]; 2], st: &State) -> Writer {
    let mut rows = Vec::new();
    let mut rng = Seeded::new(1);
    let s0 = State::start_doubles([&t[0], &t[1]], PICKS, &mut rng, Some(&mut rows)).unwrap();
    let mut w = Writer::new([&t[0], &t[1]], PICKS, HpMode::Exact);
    w.start(&s0, &rows);
    w.prev = Some(*st);
    w
}

fn started() -> (State, [[MonSpec; 6]; 2]) {
    let t = sheets();
    let mut rng = Seeded::new(1);
    let st = State::start_doubles([&t[0], &t[1]], PICKS, &mut rng, None).unwrap();
    (st, t)
}

#[test]
fn a_revival_blessing_heal_line_shows_no_status() {
    let (mut st, t) = started();
    // the bench member at slot 2 fell paralysed
    let m = &mut st.sides[0].mons[2];
    m.hp = 0;
    m.fainted = true;
    m.status = Status::Par;
    let mut w = writer_at(&t, &st);
    let mut after = st;
    after.sides[0].mons[2].fainted = false;
    after.sides[0].mons[2].status = Status::None;
    after.sides[0].mons[2].hp = after.sides[0].mons[2].maxhp / 2;
    let out = w.step(&[None, None], &[Row::Revive { p: (0, 2) }], &after);
    let heal = out.iter().find_map(|l| if let Line::Heal(h) = l { Some(h.clone()) } else { None }).expect("the heal line");
    assert_eq!(heal.hp.status, Status::None);
    assert_eq!(heal.tags.from(), Some("move: Revival Blessing"));
}

#[test]
fn a_healing_wish_heal_line_shows_no_status_and_is_written_at_full_hp() {
    for before in [40u16, 0] {
        let (mut st, t) = started();
        let slot = st.sides[0].slot_at(0).unwrap();
        let max = st.sides[0].mons[slot].maxhp;
        let before = if before == 0 { max } else { before };
        st.sides[0].mons[slot].hp = before;
        st.sides[0].mons[slot].status = Status::Tox;
        let mut w = writer_at(&t, &st);
        let mut after = st;
        after.sides[0].mons[slot].hp = max;
        after.sides[0].mons[slot].status = Status::None;
        let rows = [Row::Hp { p: (0, slot as u8), before, after: max, cause: Fx::Cond(conds::HEALINGWISH), of: None }];
        let out = w.step(&[None, None], &rows, &after);
        let heal = out.iter().find_map(|l| if let Line::Heal(h) = l { Some(h.clone()) } else { None }).expect("the heal line");
        assert_eq!(heal.hp.status, Status::None);
        assert_eq!(heal.tags.from(), Some("move: Healing Wish"));
    }
}

#[test]
fn charge_ends_after_a_move_electrify_made_electric() {
    let (mut st, t) = started();
    let slot = st.sides[0].slot_at(1).unwrap() as u8;
    let pos = &mut st.sides[0].pos[1];
    pos.volatiles[pos.nvolatiles as usize] = Volatile { id: conds::CHARGE, ..Default::default() };
    pos.nvolatiles += 1;
    let mut w = writer_at(&t, &st);
    let mut after = st;
    after.sides[0].pos[1].delete_vol(conds::CHARGE);
    let acid = MoveId::from_id("acidspray").unwrap();
    let foe = (1u8, st.sides[1].slot_at(0).unwrap() as u8);
    let used = |electrify: bool| {
        let mut rows = vec![];
        if electrify {
            // the engine logs Electrify as a one-turn row
            rows.push(Row::Once { p: Some((0, slot)), fx: Fx::Cond(conds::ELECTRIFY), of: None });
        }
        rows.push(Row::Move { p: (0, slot), mv: acid, target: Some(foe), called_by: Fx::None, priority: 0 });
        rows
    };
    let ends = |out: &[Line]| out.iter().any(|l| matches!(l, Line::EffectEnd(e) if e.effect == "Charge"));
    let out = w.step(&[None, None], &used(true), &after);
    assert!(ends(&out), "{:?}", out);
    // a Poison move stays Poison with no Electrify: Charge holds
    let mut w = writer_at(&t, &st);
    let out = w.step(&[None, None], &used(false), &st);
    assert!(!ends(&out), "{:?}", out);
}

#[test]
fn symbiosis_names_the_item_it_passes() {
    let (mut st, t) = started();
    let holder = st.sides[0].slot_at(0).unwrap();
    let ally = st.sides[0].slot_at(1).unwrap();
    st.sides[0].mons[holder].item = ItemId::from_id("wiseglasses").unwrap();
    st.sides[0].mons[ally].item = ItemId::from_id("whiteherb").unwrap();
    let mut w = writer_at(&t, &st);
    let mut after = st;
    after.sides[0].mons[holder].item = ItemId::NONE;
    after.sides[0].mons[ally].item = ItemId::from_id("wiseglasses").unwrap();
    let rows = [
        Row::Item { p: (0, ally as u8), item: ItemId::from_id("whiteherb").unwrap(), what: ItemWhat::Used, of: None, by: Fx::None },
        Row::Ability { p: (0, holder as u8), ab: abilities::SYMBIOSIS, of: Some((0, ally as u8)) },
    ];
    let out = w.step(&[None, None], &rows, &after);
    let line = out
        .iter()
        .find_map(|l| match l {
            Line::Activate(e) if e.effect == "ability: Symbiosis" => Some(e.clone()),
            _ => None,
        })
        .expect("the Symbiosis line");
    assert_eq!(line.args, vec!["Wise Glasses".to_string()]);
}

#[test]
fn a_protection_broken_by_the_users_ability_is_written_as_zbroken() {
    let (st, t) = started();
    let user = (0u8, st.sides[0].slot_at(0).unwrap() as u8);
    let foe = (1u8, st.sides[1].slot_at(0).unwrap() as u8);
    let mut w = writer_at(&t, &st);
    let fist = AbilityId::from_id("piercingdrill").unwrap();
    let rows = [
        Row::Move { p: user, mv: MoveId::from_id("acidspray").unwrap(), target: Some(foe), called_by: Fx::None, priority: 0 },
        Row::Ability { p: user, ab: fist, of: None },
        Row::Once { p: Some(foe), fx: Fx::Ability(fist), of: Some(user) },
    ];
    let out = w.step(&[None, None], &rows, &st);
    assert!(out.iter().any(|l| matches!(l, Line::ZBroken(_))), "{:?}", out);
    assert!(!out.iter().any(|l| matches!(l, Line::Activate(e) if e.effect.starts_with("ability: "))), "{:?}", out);
}
