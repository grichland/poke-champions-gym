//! Doubles: the start with four brought and two leads, the choices and options per position (the rig
//! contract, tools/rig/CONTRACT.md section 11; PROJECT.md DD3), and the labels doubles draws carry.
//! "Contract 11.n" below means that file's section 11.n. The turn itself runs through the same
//! resolver as singles (`battle.rs`), which branches on `State::active_n` where Showdown's doubles
//! differ.

use super::battle::{order, Sim, STRUGGLE};
use super::data::*;
use super::log::Row;
use super::options::{build_mon_under, Kind, MonSpec};
use super::outcome::{mon_id, Outcomes};
use super::state::*;

/// Brought Pokémon per side in doubles.
pub const DOUBLES_TEAM: usize = 4;

/// The choice of one position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosChoice {
    /// a move by position in the move list (or STRUGGLE), at a target location (0 = none)
    Move { index: u8, mega: bool, target: i8 },
    /// a brought slot comes in
    Switch(u8),
    Pass,
}

/// What one position is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PosKind {
    /// Nothing: the position passes (empty, or nothing to decide).
    #[default]
    Pass,
    /// A move or a switch at a turn.
    Move,
    /// A switch at a replace.
    Switch,
}

/// What one position may choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct PosOptions {
    /// What the position is asked for.
    pub kind: PosKind,
    /// Move positions that may be chosen.
    pub moves: [bool; 4],
    /// the only move is Struggle
    pub struggle: bool,
    /// the only choice is a move outside the slots (recharge, a locked move the slots lack)
    pub forced: Option<&'static str>,
    /// per move, the target locations accepted: bit i = location LOCS[i]; 0 = the move takes no target
    pub targets: [u8; 4],
    /// Mega Evolution may be chosen with a move.
    pub mega: bool,
    /// Team slots that may be switched in.
    pub switches: [bool; MAX_TEAM],
    /// The request shows the position as trapped.
    pub trapped: bool,
    /// Switches the request offers but the game refuses (a trap not yet revealed).
    pub hidden_switches: [bool; MAX_TEAM],
    /// Moves the request offers but the game refuses (disabled by an Imprison not yet revealed).
    pub hidden_moves: [bool; 4],
    /// a switch position that may pass (more positions flagged than Pokémon to send in)
    pub pass: bool,
}

/// Target locations in the order of `PosOptions::targets` bits.
pub const LOCS: [i8; 4] = [-2, -1, 1, 2];

impl PosOptions {
    /// the target locations of move position `i`, ascending; [0] for a move without a target
    pub fn target_list(&self, i: usize) -> Vec<i8> {
        let b = self.targets[i];
        if b == 0 {
            return vec![0];
        }
        (0..4).filter(|k| b & (1 << k) != 0).map(|k| LOCS[k]).collect()
    }
}

/// One side's legal choices now, per position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct DSideOptions {
    /// The decision asked of the side.
    pub kind: Kind,
    /// replace: how many positions must switch
    pub need: u8,
    /// Each position's options, left first.
    pub pos: [PosOptions; MAX_ACTIVE],
}

/// Whether a target type lets the player choose a location (Showdown's targetTypeChoices).
pub fn chooses_target(t: Target) -> bool {
    matches!(t, Target::Normal | Target::Any | Target::AdjacentAlly | Target::AdjacentAllyOrSelf | Target::AdjacentFoe)
}

impl State {
    /// battle.validTargetLoc with two positions per side, for the Pokémon at position `pos` of `side`.
    pub fn valid_target_loc(&self, pos: usize, loc: i8, t: Target) -> bool {
        if loc == 0 {
            return true;
        }
        let n = self.active_n as i8;
        let source_loc = -(pos as i8 + 1);
        if loc.abs() > n {
            return false;
        }
        let is_self = source_loc == loc;
        let is_foe = loc > 0;
        let across = -(n + 1 - loc);
        let adjacent = if loc > 0 { (across - source_loc).abs() <= 1 } else { (loc - source_loc).abs() == 1 };
        match t {
            Target::RandomNormal | Target::Scripted | Target::Normal => adjacent,
            Target::AdjacentAlly => adjacent && !is_foe,
            Target::AdjacentAllyOrSelf => (adjacent && !is_foe) || is_self,
            Target::AdjacentFoe => adjacent && is_foe,
            Target::Any => !is_self,
            _ => false,
        }
    }

    /// battle.validTarget: `target` is a valid target of a move of target type `t` used by `source`.
    pub fn valid_target(&self, target: (usize, usize), source: (usize, usize), t: Target) -> bool {
        match (self.loc_of(source, target), self.pos_of(source)) {
            (Some(loc), Some(pos)) => self.valid_target_loc(pos, loc, t),
            _ => false,
        }
    }

    /// The legal choices of each side's positions now (doubles).
    pub fn doubles_options(&self) -> [DSideOptions; SIDES] {
        let mut out = [DSideOptions::default(); SIDES];
        for side in 0..SIDES {
            out[side] = self.doubles_side_options(side);
        }
        out
    }

    fn doubles_bench(&self, side: usize) -> [bool; MAX_TEAM] {
        let sd = &self.sides[side];
        let mut b = [false; MAX_TEAM];
        for i in 0..self.team_n as usize {
            b[i] = !sd.mons[i].fainted && sd.pos_of_slot(i).is_none();
        }
        b
    }

    fn doubles_side_options(&self, side: usize) -> DSideOptions {
        if self.ended {
            return DSideOptions { kind: Kind::Done, ..Default::default() };
        }
        let sd = &self.sides[side];
        let bench = self.doubles_bench(side);
        match sd.request {
            Request::Wait | Request::TeamPreview => DSideOptions::default(),
            Request::Switch => {
                let mut o = DSideOptions { kind: Kind::Replace, ..Default::default() };
                let mut flagged = [false; MAX_ACTIVE];
                let mut revive = [false; MAX_ACTIVE];
                for pos in 0..self.active_n as usize {
                    if let Some(slot) = sd.slot_at(pos) {
                        flagged[pos] = sd.mons[slot].switch_flag;
                        revive[pos] = flagged[pos] && sd.pos[pos].slot_cond(conds::REVIVALBLESSING).is_some();
                    }
                }
                let n_revive = revive.iter().filter(|x| **x).count();
                let n_flag = flagged.iter().filter(|x| **x).count() - n_revive;
                let can = bench.iter().filter(|x| **x).count();
                o.need = (n_flag.min(can) + n_revive) as u8;
                for pos in 0..self.active_n as usize {
                    let po = &mut o.pos[pos];
                    if !flagged[pos] {
                        continue;
                    }
                    po.kind = PosKind::Switch;
                    if revive[pos] {
                        for i in 0..self.team_n as usize {
                            po.switches[i] = sd.mons[i].fainted;
                        }
                        continue;
                    }
                    po.switches = bench;
                    po.pass = (o.need as usize - n_revive) < n_flag;
                }
                o
            }
            Request::Move => {
                let mut o = DSideOptions { kind: Kind::Turn, ..Default::default() };
                // Showdown tells the truth about traps and Imprison to every position but the last one in play
                let last = (0..self.active_n as usize).rev().find(|&i| sd.slot_at(i).map_or(false, |s| !sd.mons[s].fainted));
                for pos in 0..self.active_n as usize {
                    let Some(slot) = sd.slot_at(pos) else { continue };
                    let m = &sd.mons[slot];
                    // a commanding Tatsugiri passes (Showdown's auto-pass in getChoiceIndex)
                    if m.fainted || sd.pos[pos].has_vol(conds::COMMANDING) {
                        continue;
                    }
                    let p = (side, slot);
                    let told = last != Some(pos);
                    let po = &mut o.pos[pos];
                    po.kind = PosKind::Move;
                    let locked = self.locked_move(p);
                    match locked {
                        Some(mv) if mv.is_none() => po.forced = Some("recharge"),
                        Some(mv) => match m.moves().iter().position(|ms| ms.id == mv) {
                            Some(i) => po.moves[i] = true,
                            None => po.forced = Some(mv.id()),
                        },
                        None => {
                            for (i, ms) in m.moves().iter().enumerate() {
                                let hidden = ms.disabled && ms.disabled_hidden && ms.pp > 0 && sd.revealed & (2 << i) == 0;
                                po.moves[i] = !ms.disabled && ms.pp > 0;
                                po.hidden_moves[i] = hidden && !told;
                            }
                            if !po.moves.iter().any(|x| *x) {
                                po.struggle = true;
                                po.hidden_moves = [false; 4];
                            } else {
                                po.mega = m.can_mega.is_some();
                            }
                            for i in 0..m.nmoves as usize {
                                if po.moves[i] {
                                    let hb = sd.pos[pos].has_vol(conds::HEALBLOCK);
                                    po.targets[i] = self.target_bits(pos, m.moves[i].id, m.has_type(Type::Ghost) || m.added_type == Type::Ghost, hb);
                                }
                            }
                        }
                    }
                    // getMoveRequestData: the trap shows only when a Pokémon could come in; a trap by an ability
                    // not yet revealed is hidden from the last position in play (its switches are offered)
                    let can = bench.iter().any(|x| *x);
                    let hidden = m.trap_hidden && sd.revealed & 1 == 0;
                    if !m.trapped {
                        po.switches = bench;
                    }
                    if locked.is_some() {
                        po.trapped = m.trapped;
                    } else if told {
                        po.trapped = m.trapped && can;
                    } else {
                        po.trapped = m.trapped && !hidden && can;
                        if m.trapped && hidden {
                            po.hidden_switches = bench;
                        }
                    }
                }
                o
            }
        }
    }

    /// The target locations a move accepts from position `pos`, as `PosOptions::targets` bits.
    fn target_bits(&self, pos: usize, mv: MoveId, ghost: bool, heal_block: bool) -> u8 {
        let mut t = mv.data().target;
        // getMoves: under Heal Block, Pollen Puff is offered at foes only
        if mv == moves::POLLENPUFF && heal_block {
            t = Target::AdjacentFoe;
        }
        // Curse's request target: the user's own for a non-Ghost (nonGhostTarget)
        if mv == moves::CURSE && !ghost {
            return 0;
        }
        if !chooses_target(t) {
            return 0;
        }
        let mut b = 0u8;
        for (k, &loc) in LOCS.iter().enumerate() {
            if self.valid_target_loc(pos, loc, t) {
                b |= 1 << k;
            }
        }
        b
    }

    /// A doubles battle at the first decision of turn 1: teams of six, four picks each (the first two lead).
    pub fn start_doubles<O: Outcomes>(teams: [&[MonSpec]; SIDES], picks: [[u8; DOUBLES_TEAM]; SIDES], o: &mut O, log: Option<&mut Vec<Row>>) -> Result<State, String> {
        State::start_doubles_under(teams, picks, o, log, &NO_OVERRIDES)
    }

    /// `start_doubles` under a ruleset's table overrides (move PP).
    pub fn start_doubles_under<O: Outcomes>(teams: [&[MonSpec]; SIDES], picks: [[u8; DOUBLES_TEAM]; SIDES], o: &mut O, log: Option<&mut Vec<Row>>, ov: &Overrides) -> Result<State, String> {
        let mut s = State::default();
        s.active_n = 2;
        s.team_n = DOUBLES_TEAM as u8;
        for side in 0..SIDES {
            let p = picks[side];
            for (i, &x) in p.iter().enumerate() {
                if x as usize >= teams[side].len() || p[..i].contains(&x) {
                    return Err(format!("bad picks for p{}", side + 1));
                }
            }
            for (slot, &i) in p.iter().enumerate() {
                s.sides[side].mons[slot] = build_mon_under(&teams[side][i as usize], ov);
            }
            s.sides[side].pokemon_left = s.team_n;
            for i in 0..DOUBLES_TEAM {
                s.sides[side].order[i] = i as u8;
            }
        }
        s.prepare_start();
        let mut sim = Sim::with_log(&mut s, o, log);
        sim.run_start();
        Ok(s)
    }

    /// One decision step of a doubles battle: the choice of every position (None for a side with no decision).
    pub fn step_doubles<O: Outcomes>(&mut self, choices: [Option<[PosChoice; MAX_ACTIVE]>; SIDES], o: &mut O, log: Option<&mut Vec<Row>>) -> Result<(), String> {
        if self.ended {
            return Err("battle has ended".into());
        }
        let opts = self.doubles_options();
        for side in 0..SIDES {
            let op = &opts[side];
            match (op.kind, choices[side]) {
                (Kind::Turn | Kind::Replace, None) => return Err(format!("p{} must choose", side + 1)),
                (Kind::Wait | Kind::Done, Some(_)) => return Err(format!("p{} has no decision", side + 1)),
                (_, None) => {}
                (_, Some(cs)) => check_side(side, op, &cs, self.active_n as usize)?,
            }
        }
        Sim::with_log(self, o, log).commit_positions(choices);
        Ok(())
    }

    /// Whether `step_doubles` would take these choices for `side` (None: the side gives none). Changes nothing.
    pub fn accepts_doubles(&self, side: usize, choices: Option<&[PosChoice; MAX_ACTIVE]>) -> Result<(), String> {
        let op = self.doubles_side_options(side);
        match (op.kind, choices) {
            (Kind::Turn | Kind::Replace, None) => Err(format!("p{} must choose", side + 1)),
            (Kind::Wait | Kind::Done, Some(_)) => Err(format!("p{} has no decision", side + 1)),
            (_, None) => Ok(()),
            (_, Some(cs)) => check_side(side, &op, cs, self.active_n as usize),
        }
    }
}

/// Why Showdown refuses a choice its request offers at one position: "trapped" (a trap not yet revealed) or
/// "disabled" (a disabled move not yet revealed); None when it accepts it.
pub fn pos_refusal(po: &PosOptions, c: PosChoice) -> Option<&'static str> {
    match c {
        PosChoice::Switch(s) if (s as usize) < MAX_TEAM && po.hidden_switches[s as usize] && !po.switches[s as usize] => Some("trapped"),
        PosChoice::Move { index, .. } if (index as usize) < 4 && po.hidden_moves[index as usize] && !po.moves[index as usize] => Some("disabled"),
        _ => None,
    }
}

impl State {
    /// A side's choices refused as Showdown refuses them (contract 11.8): positions are checked in order and the
    /// first refused one refuses the whole side, which learns what its request hid: the trap, or every move it
    /// cannot use. Returns the reason, or None when the choices are accepted (nothing changes then).
    pub fn refuse_doubles(&mut self, side: usize, cs: &[PosChoice; MAX_ACTIVE]) -> Option<&'static str> {
        let op = self.doubles_options()[side];
        let why = (0..self.active_n as usize).find_map(|pos| pos_refusal(&op.pos[pos], cs[pos]))?;
        self.sides[side].revealed |= if why == "trapped" { 1 } else { 0x1e };
        Some(why)
    }
}

/// The rules of one side's choices (contract 11.3).
fn check_side(side: usize, op: &DSideOptions, cs: &[PosChoice; MAX_ACTIVE], n: usize) -> Result<(), String> {
    let mut used = [false; MAX_TEAM];
    let mut megas = 0;
    let mut switches = 0;
    for pos in 0..n {
        let po = &op.pos[pos];
        let where_ = format!("p{} position {}", side + 1, pos);
        match cs[pos] {
            PosChoice::Pass => {
                if !(po.kind == PosKind::Pass || (po.kind == PosKind::Switch && po.pass)) {
                    return Err(format!("{}: cannot pass", where_));
                }
            }
            PosChoice::Switch(s) => {
                if po.kind == PosKind::Pass || (s as usize) >= MAX_TEAM || !po.switches[s as usize] {
                    return Err(format!("{}: switch {} not allowed", where_, s));
                }
                if used[s as usize] {
                    return Err(format!("p{}: slot {} chosen twice", side + 1, s));
                }
                used[s as usize] = true;
                switches += 1;
            }
            PosChoice::Move { index, mega, target } => {
                if po.kind != PosKind::Move {
                    return Err(format!("{}: must {}", where_, if po.kind == PosKind::Pass { "pass" } else { "switch" }));
                }
                if mega && (!po.mega || megas > 0) {
                    return Err(format!("{}: cannot Mega Evolve", where_));
                }
                megas += mega as u8;
                if index == STRUGGLE || po.struggle || po.forced.is_some() {
                    if !(po.struggle || po.forced.is_some() || (index as usize) < 4 && po.moves[index as usize]) || target != 0 {
                        return Err(format!("{}: move not allowed", where_));
                    }
                    continue;
                }
                if (index as usize) >= 4 || !po.moves[index as usize] {
                    return Err(format!("{}: move {} not allowed", where_, index));
                }
                if !po.target_list(index as usize).contains(&target) {
                    return Err(format!("{}: target {} not allowed for move {}", where_, target, index));
                }
            }
        }
    }
    if op.kind == Kind::Replace && switches != op.need {
        return Err(format!("p{}: {} switches needed, {} given", side + 1, op.need, switches));
    }
    Ok(())
}

// --------------------------------------------------------------------------------------------- labels

/// The contract's name of an action's choice.
pub fn action_choice(a: &Action) -> &'static str {
    match a.kind {
        ActionKind::Start => {
            if a.has_pokemon() {
                "team"
            } else {
                "start"
            }
        }
        ActionKind::InstaSwitch => "instaswitch",
        ActionKind::BeforeTurn => "beforeTurn",
        ActionKind::RunSwitch => "runSwitch",
        ActionKind::Switch => "switch",
        ActionKind::MegaEvo => "megaEvo",
        ActionKind::Move => "move",
        ActionKind::Residual => "residual",
        ActionKind::BeforeTurnMove => "beforeTurnMove",
        ActionKind::PriorityChargeMove => "priorityChargeMove",
        ActionKind::RevivalBlessing => "revivalblessing",
    }
}

/// An action as the contract names it: "p1:0:move", or the choice alone without a Pokémon.
pub fn action_label(a: &Action) -> String {
    if a.has_pokemon() {
        format!("{}:{}", mon_id(a.side, a.slot), action_choice(a))
    } else {
        action_choice(a).to_string()
    }
}

impl State {
    /// The battle's set-up before the team actions (shared by singles' start and doubles').
    pub(crate) fn prepare_start(&mut self) {
        let s = self;
        s.active_pokemon = NO_MON;
        let mk = super::hooks::masks();
        let tn = s.team_n as usize;
        s.no_holder_fx = s.sides.iter().flat_map(|sd| sd.mons[..tn].iter()).all(|m| {
            mk.abilities_unimpl[m.ability.0 as usize] == 0 && mk.items_unimpl[m.item.0 as usize] == 0
        });
        let mut union = 0u128;
        for side in 0..SIDES {
            for slot in 0..tn {
                let m = &s.sides[side].mons[slot];
                union |= super::events::ability_evmask(m.ability);
                if let Some(mega) = m.can_mega {
                    union |= super::events::ability_evmask(mega.data().abilities[0]);
                }
                for ms in m.moves() {
                    if ms.id == moves::SIMPLEBEAM {
                        union |= super::events::ability_evmask(abilities::SIMPLE);
                    } else if ms.id == moves::WORRYSEED {
                        union |= super::events::ability_evmask(abilities::INSOMNIA);
                    }
                }
            }
        }
        s.ab_union = union;
        let mut iu = 0u128;
        for sd in &s.sides {
            for m in &sd.mons[..tn] {
                iu |= super::events::item_evmask(m.item);
            }
        }
        s.it_union = iu;
        for side in 0..SIDES {
            for slot in 0..tn {
                let a = s.sides[side].mons[slot].ability;
                if !super::abilities::ability_implemented(a) {
                    s.unimpl.note(super::outcome::EffectRef::Ability(a), super::hooks::Hook::Start);
                }
                let i = s.sides[side].mons[slot].item;
                if !i.is_none() && !super::items::item_implemented(i.data()) {
                    s.unimpl.note(super::outcome::EffectRef::Item(i), super::hooks::Hook::Start);
                }
            }
        }
    }
}

impl<'a, O: Outcomes> Sim<'a, O> {
    /// The team actions of team preview (order 1, priority -index, speed; ties drawn), then the start.
    pub(crate) fn run_start(&mut self) {
        for side in 0..SIDES {
            for slot in 0..self.s.team_n as usize {
                let speed = self.action_speed(side, slot);
                self.s.queue.push(Action {
                    kind: ActionKind::Start,
                    order: order::TEAM,
                    priority: -(slot as i16) * 10,
                    speed,
                    side: side as u8,
                    slot: slot as u8,
                    ..Default::default()
                });
            }
        }
        self.sort_queue();
        self.s.queue.clear();
        self.s.queue.push(Action { kind: ActionKind::Start, order: order::START, side: super::battle::NO_SIDE, speed: 1, ..Default::default() });
        self.s.mid_turn = true;
        self.turn_loop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::data::{abilities, nature_from_id, AbilityId, ItemId, MoveId, SpeciesId};
    use crate::sim::outcome::Seeded;

    fn spec(species: &str, ability: &str, moves: &[&str]) -> MonSpec {
        let mut m = [MoveId::NONE; 4];
        for (i, x) in moves.iter().enumerate() {
            m[i] = MoveId::from_id(x).unwrap();
        }
        MonSpec {
            species: SpeciesId::from_id(species).unwrap(),
            ability: AbilityId::from_id(ability).unwrap_or(abilities::NOABILITY),
            item: ItemId::NONE,
            moves: m,
            nmoves: moves.len() as u8,
            nature: nature_from_id("serious").unwrap(),
            evs: [0; 6],
            gender: 1,
        }
    }

    #[test]
    fn refusing_a_hidden_trap_reveals_it() {
        let mine: Vec<MonSpec> = ["garchomp", "dragonite", "metagross", "tyranitar", "snorlax", "salamence"]
            .iter().map(|s| spec(s, "pressure", &["protect", "bodyslam"])).collect();
        let mut theirs: Vec<MonSpec> = ["clefable", "gardevoir", "corviknight", "toxapex", "skarmory", "hippowdon"]
            .iter().map(|s| spec(s, "pressure", &["protect", "bodyslam"])).collect();
        theirs[0] = spec("gengarmega", "shadowtag", &["protect", "shadowball"]);
        let mut o = Seeded::new(7);
        let mut s = State::start_doubles([&mine, &theirs], [[0, 1, 2, 3], [0, 1, 2, 3]], &mut o, None).unwrap();
        let before = s.doubles_options()[0];
        // the trap is told at the first position and hidden from the last one in play
        assert!(before.pos[1].hidden_switches[2] && !before.pos[1].switches[2], "the trap is hidden: {:?}", before.pos[1]);
        let mut legacy = s.clone();
        let ok = [PosChoice::Move { index: 0, mega: false, target: 0 }, PosChoice::Move { index: 0, mega: false, target: 0 }];
        assert_eq!(s.refuse_doubles(0, &ok), None);
        assert_eq!(s.sides[0].revealed, 0);
        let cs = [PosChoice::Move { index: 0, mega: false, target: 0 }, PosChoice::Switch(2)];
        assert_eq!(s.refuse_doubles(0, &cs), Some("trapped"));
        let after = s.doubles_options()[0];
        assert!(after.pos[1].trapped && !after.pos[1].hidden_switches[2], "the trap shows: {:?}", after.pos[1]);
        // the gym's own marking gives the same options
        legacy.sides[0].revealed |= 1;
        assert_eq!(legacy.doubles_options()[0], after);
    }

    #[test]
    fn after_move_secondary_of_a_spread_hit_runs_in_speed_order() {
        // runEvent('AfterMoveSecondary', targets) is speedSorted (only Invulnerability, TryHit, DamagingHit and
        // EntryHazard keep left-to-right order): the faster Color Change acts first, whatever its position
        // (found in the rig's rows on the Reg M-D doubles pool).
        let mine: Vec<MonSpec> = ["garchomp", "dragonite", "metagross", "tyranitar", "snorlax", "salamence"]
            .iter().map(|s| spec(s, "pressure", &["dazzlinggleam", "swordsdance"])).collect();
        let theirs: Vec<MonSpec> = ["snorlax", "jolteon", "corviknight", "toxapex", "skarmory", "hippowdon"]
            .iter().map(|s| spec(s, "colorchange", &["swordsdance"])).collect();
        let mut o = Seeded::new(3);
        let mut s = State::start_doubles([&mine, &theirs], [[0, 1, 2, 3], [0, 1, 2, 3]], &mut o, None).unwrap();
        let gleam = PosChoice::Move { index: 0, mega: false, target: 0 };
        let dance = PosChoice::Move { index: 1, mega: false, target: 0 };
        let wait = PosChoice::Move { index: 0, mega: false, target: 0 };
        let mut rows = Vec::new();
        s.step_doubles([Some([gleam, dance]), Some([wait, wait])], &mut o, Some(&mut rows)).unwrap();
        let cc: Vec<(u8, u8)> = rows.iter().filter_map(|r| match r {
            Row::Types { p, by: crate::sim::log::Fx::Ability(ab), .. } if *ab == abilities::COLORCHANGE => Some(*p),
            _ => None,
        }).collect();
        assert_eq!(cc, vec![(1, 1), (1, 0)], "Jolteon (position 1) before Snorlax (position 0)");
    }
}

