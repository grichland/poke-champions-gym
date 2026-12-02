//! What a doubles seat is told and refused on `DSlot`: the left position's choice as the right position sees
//! it when the environment filled it (a locked move, a two-turn move, recharge), and the refusals of a hidden
//! trap and of a move disabled by an Imprison not yet shown (the engine's `refuse_doubles`, contract 11.8);
//! the PP fraction of the observation against the slot's real maximum, with and without a ruleset's PP change.

use cg_engine::sim::data::{conds, MoveId};
use env::doubles::layout::{decode, move_action, TurnAction, PASS, SWITCH0};
use env::doubles::{DConfig, DCounters, DCtx, DKind, DSlot};
use env::ruleset::{Ruleset, EMBEDDED};
use env::teams::TeamPool;
use obs::doubles::layout::{C_FIRST_FILLED, C_FIRST_KIND, C_FIRST_LOC, C_FIRST_SLOT, R_MOVES, SLOT_W, S_PP};
use obs::doubles::{observe_doubles, DObs};
use std::sync::Arc;

/// A team of six from (species, ability, moves); the same filler fills the rest.
fn team(sets: &[(&str, &str, &[&str])]) -> String {
    let mut v: Vec<String> = sets
        .iter()
        .map(|(sp, ab, mv)| {
            let moves: Vec<String> = mv.iter().map(|m| format!("{:?}", m)).collect();
            format!(r#"{{"species":"{}","ability":"{}","moves":[{}],"nature":"Serious","gender":"M"}}"#, sp, ab, moves.join(","))
        })
        .collect();
    let fill = ["Toxapex", "Hippowdon", "Snorlax", "Clefable", "Corviknight", "Audino"];
    for sp in fill.iter().take(6 - v.len()) {
        v.push(format!(r#"{{"species":"{}","ability":"Pressure","moves":["Iron Defense"],"nature":"Serious","gender":"F"}}"#, sp));
    }
    format!("[{}]", v.join(","))
}

struct Game {
    slot: DSlot,
    pool: TeamPool,
    cfg: DConfig,
    c: DCounters,
}

impl Game {
    /// Both seats lead their first two and bring the next two.
    fn new(a: &str, b: &str, seed: u64) -> Game {
        Game::under(a, b, seed, None)
    }

    /// `new`, the battle started under a ruleset's overrides (the teams are not checked against it).
    fn under(a: &str, b: &str, seed: u64, rs: Option<Ruleset>) -> Game {
        let mut pool = TeamPool::read(&format!("[{},{}]", a, b)).expect("teams");
        assert!(pool.errors.is_empty(), "{:?}", pool.errors);
        pool.ruleset = rs.map(Arc::new);
        let mut slot = DSlot::with_teams(0, [pool.teams[0], pool.teams[1]], [0, 1], seed);
        slot.keep_end = true;
        let mut g = Game { slot, pool, cfg: DConfig { games: 1, seed, max_steps: 200, stop_on_unimplemented: true }, c: DCounters::default() };
        g.act(0);
        g.act(0);
        g
    }

    fn act(&mut self, a: u16) -> bool {
        assert!(self.slot.mask[a as usize], "action {} outside the mask at {:?}", a, self.slot.pending);
        let mut cx = DCtx { cfg: &self.cfg, pool: &self.pool, c: &mut self.c };
        self.slot.act(&mut cx, a).is_some()
    }

    fn first_legal(&self) -> u16 {
        (0..45).find(|&a| self.slot.mask[a as usize]).unwrap() as u16
    }

    fn context(&self) -> DObs {
        let s = &self.slot;
        let mut o = DObs::default();
        observe_doubles(&s.views[s.pending.seat as usize], &s.decision_view(), s.first_choice(), &mut o);
        o
    }
}

#[test]
fn filled_left_choices_are_told_as_the_engine_plays_them() {
    // Dragonite: Fly (slot 0), Hyper Beam (1), Outrage (2); the rest only Iron Defense
    let mine = team(&[("Dragonite", "Inner Focus", &["Fly", "Hyper Beam", "Outrage", "Iron Defense"]), ("Snorlax", "Thick Fat", &["Iron Defense"])]);
    let theirs = team(&[("Umbreon", "Synchronize", &["Iron Defense"]), ("Toxapex", "Regenerator", &["Iron Defense"])]);
    let fly = MoveId::from_id("fly").unwrap();
    let outrage = MoveId::from_id("outrage").unwrap();
    let (mut two_turn, mut recharge, mut locked) = (0, 0, 0);
    for seed in 0..20u64 {
        let mut g = Game::new(&mine, &theirs, seed);
        let mut fly_loc = 0i8;
        for _ in 0..80 {
            let s = &g.slot;
            let p = s.pending;
            let a = if p.seat == 0 && p.kind == DKind::Turn && p.pos == 0 {
                // turn 1 Fly, turn 3 Hyper Beam, then Outrage; at the foe's right position when it stands
                let at = if s.mask[move_action(0, 2, false) as usize] { 2 } else { 1 };
                let want = match s.state.turn {
                    1 => move_action(0, at, false),
                    3 => move_action(1, at, false),
                    _ => move_action(2, 0, false),
                };
                if want == move_action(0, at, false) {
                    fly_loc = at;
                }
                if s.mask[want as usize] { want } else { g.first_legal() }
            } else if p.seat == 0 && p.kind == DKind::Turn && p.pos == 1 {
                let partner = s.partner();
                let pos0 = &s.state.sides[0].pos[0];
                let o = g.context();
                let ctx = &o.context;
                if pos0.has_vol(conds::MUSTRECHARGE) {
                    recharge += 1;
                    assert_eq!(partner, Some(PASS), "recharge is told as pass");
                    assert_eq!(decode(PASS), Some(TurnAction::Pass));
                    assert!(ctx[C_FIRST_KIND + 2] == 1.0 && ctx[C_FIRST_FILLED] == 1.0 && ctx[C_FIRST_SLOT] == 0.0, "recharge in the context: {:?}", &ctx[5..24]);
                    assert_eq!(o.context_ids[1], 0);
                } else if pos0.has_vol(conds::TWOTURNMOVE) {
                    two_turn += 1;
                    assert_eq!(partner, Some(move_action(0, fly_loc, false)), "Fly's second turn: slot 0 at the location chosen on the first");
                    assert!(ctx[C_FIRST_KIND] == 1.0 && ctx[C_FIRST_SLOT] == 1.0 && ctx[C_FIRST_LOC + (fly_loc + 2) as usize] == 1.0 && ctx[C_FIRST_FILLED] == 1.0);
                    assert_eq!(o.context_ids[1], obs::vocab::mv(Some(fly)));
                } else if pos0.has_vol(conds::LOCKEDMOVE) {
                    locked += 1;
                    assert_eq!(partner, Some(move_action(2, 0, false)), "Outrage locked: slot 2, no target chosen");
                    assert!(ctx[C_FIRST_KIND] == 1.0 && ctx[C_FIRST_SLOT + 2] == 1.0 && ctx[C_FIRST_LOC + 2] == 1.0 && ctx[C_FIRST_FILLED] == 1.0);
                    assert_eq!(o.context_ids[1], obs::vocab::mv(Some(outrage)));
                }
                g.first_legal()
            } else {
                g.first_legal()
            };
            if g.act(a) {
                break;
            }
        }
    }
    eprintln!("told: two-turn {}, recharge {}, locked {}", two_turn, recharge, locked);
    assert!(two_turn > 0 && recharge > 0 && locked > 0, "every case seen: two-turn {}, recharge {}, locked {}", two_turn, recharge, locked);
}

#[test]
fn a_hidden_trap_is_refused_and_then_shown() {
    let mine = team(&[("Garchomp", "Rough Skin", &["Iron Defense", "Protect"]), ("Dragonite", "Inner Focus", &["Iron Defense", "Protect"])]);
    let theirs = team(&[("Gengar-Mega", "Shadow Tag", &["Iron Defense"])]);
    let mut g = Game::new(&mine, &theirs, 3);
    assert_eq!((g.slot.pending.seat, g.slot.pending.pos), (0, 0));
    // the left position is told the truth, the last one in play is offered its switches
    assert!(!g.slot.mask[SWITCH0 as usize + 2], "the left position is told it is trapped");
    g.act(move_action(0, 0, false));
    assert_eq!(g.slot.pending.pos, 1);
    assert!(g.slot.mask[SWITCH0 as usize + 2], "the trap is hidden from the right position");
    g.act(SWITCH0 + 2);
    assert_eq!(g.c.refusals, 1);
    assert_eq!(g.slot.state.sides[0].revealed & 1, 1, "the side learned of the trap");
    assert_eq!((g.slot.pending.seat, g.slot.pending.pos), (0, 0), "asked again from the left position");
    g.act(move_action(0, 0, false));
    assert!(!g.slot.mask[SWITCH0 as usize + 2] && !g.slot.mask[SWITCH0 as usize + 3], "the trap now shows");
}

#[test]
fn a_move_disabled_by_a_hidden_imprison_is_refused_and_then_shown() {
    let mine = team(&[("Garchomp", "Rough Skin", &["Protect", "Iron Defense"]), ("Dragonite", "Inner Focus", &["Protect", "Iron Defense"])]);
    let theirs = team(&[("Snorlax", "Thick Fat", &["Imprison", "Protect"]), ("Umbreon", "Synchronize", &["Iron Defense"])]);
    let mut g = Game::new(&mine, &theirs, 5);
    // turn 1: we Iron Defense, they Imprison
    g.act(move_action(1, 0, false));
    g.act(move_action(1, 0, false));
    g.act(move_action(0, 0, false));
    g.act(move_action(0, 0, false));
    assert_eq!((g.slot.state.turn, g.slot.pending.seat, g.slot.pending.pos), (2, 0, 0));
    assert!(g.slot.state.sides[1].pos[0].has_vol(conds::IMPRISON), "Imprison is up");
    let protect = move_action(0, 0, false);
    assert!(!g.slot.mask[protect as usize], "the left position is told Protect is disabled");
    g.act(move_action(1, 0, false));
    assert!(g.slot.mask[protect as usize], "Imprison is hidden from the right position");
    g.act(protect);
    assert_eq!(g.c.refusals, 1);
    assert_eq!(g.slot.state.sides[0].revealed & 0x1e, 0x1e, "the side learned what it cannot use");
    assert_eq!((g.slot.pending.seat, g.slot.pending.pos), (0, 0), "asked again from the left position");
    g.act(move_action(1, 0, false));
    assert!(!g.slot.mask[protect as usize], "Protect now shows as disabled");
    assert!(g.slot.mask[move_action(1, 0, false) as usize]);
}

/// Our left Pokémon's PP fraction of move slot 0 after it used that move once.
fn pp_after_one_use(rs: Option<Ruleset>) -> (f32, u8) {
    let mine = team(&[("Garchomp", "Rough Skin", &["Iron Defense", "Protect"]), ("Dragonite", "Inner Focus", &["Protect"])]);
    let theirs = team(&[("Umbreon", "Synchronize", &["Protect"])]);
    let mut g = Game::under(&mine, &theirs, 9, rs);
    let fresh = g.context().rows[0][R_MOVES + S_PP];
    assert_eq!(fresh, 1.0, "full PP reads 1");
    g.act(move_action(0, 0, false));
    while !(g.slot.pending.seat == 0 && g.slot.pending.pos == 0) {
        let a = g.first_legal();
        g.act(a);
    }
    let max = g.slot.views[0].sides[0].mons[0].max_pp[0];
    let pp = g.context().rows[0][R_MOVES + SLOT_W * 0 + S_PP];
    (pp, max)
}

/// The built-in doubles ruleset with one move's maximum PP changed.
fn max_pp_ruleset(mv: MoveId, value: u8) -> Ruleset {
    let text = EMBEDDED.iter().find(|x| x.0 == "regmd-doubles").unwrap().1;
    let ov = format!(
        r#""overrides": [{{"table": "moves", "id": {}, "key": "{}", "field": "max_pp", "base": {}, "value": {}}}],"#,
        mv.0,
        mv.id(),
        mv.data().max_pp,
        value
    );
    assert_eq!(text.matches("\"overrides\": [],").count(), 1);
    Ruleset::from_json(&text.replace("\"overrides\": [],", &ov)).expect("the PP ruleset")
}

#[test]
fn pp_fraction_is_against_the_slots_maximum() {
    let iron = MoveId::from_id("irondefense").unwrap();
    let (pp, max) = pp_after_one_use(None);
    assert_eq!(max, iron.data().max_pp);
    assert!(max > iron.data().pp, "the battle starts with more than the table's pp");
    assert_eq!(pp, (max - 1) as f32 / max as f32);
    // a ruleset that changes Iron Defense's maximum PP
    let (pp, max) = pp_after_one_use(Some(max_pp_ruleset(iron, 12)));
    assert_eq!(max, 12);
    assert_eq!(pp, 11.0 / 12.0);
}

#[test]
fn struggle_is_told_by_the_engines_options() {
    // Iron Defense with one PP: the second turn is Struggle (action 2 alone, its row and id zero)
    let iron = MoveId::from_id("irondefense").unwrap();
    let mine = team(&[("Garchomp", "Rough Skin", &["Iron Defense"]), ("Dragonite", "Inner Focus", &["Protect"])]);
    let theirs = team(&[("Umbreon", "Synchronize", &["Protect"])]);
    let mut g = Game::under(&mine, &theirs, 4, Some(max_pp_ruleset(iron, 1)));
    let d = g.slot.decision_view();
    assert!(!d.forced && d.mask[2]);
    let o = g.context();
    assert_eq!(o.action_ids[2], obs::vocab::mv(Some(iron)));
    assert!(o.actions[2].iter().any(|x| *x != 0.0), "Iron Defense's row is filled");
    g.act(2);
    while !(g.slot.pending.seat == 0 && g.slot.pending.pos == 0) {
        let a = g.first_legal();
        g.act(a);
    }
    let s = &g.slot;
    assert!(s.opts[0].pos[0].struggle, "out of PP: Struggle");
    let d = s.decision_view();
    assert!(d.forced && d.mask[2] && (0..40).filter(|&a| d.mask[a]).count() == 1);
    let o = g.context();
    assert_eq!(o.action_ids[2], 0);
    assert!(o.actions[2].iter().all(|x| *x == 0.0), "Struggle's row is zero");
}
