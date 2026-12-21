//! The Follower: Showdown doubles lines in, one at a time; out come the public record of the game
//! (`DBattle`), the engine rows of every step (the kinds a doubles view reads, in the engine's order) and the
//! decisions with what the log shows of each position's choice.
//!
//! Inside the Follower a Pokémon is (side, roster index); the brought slot goes into rows from the picks.
//! A step's lines open with the blank marker. A step closes at `turn` (a turn decision follows), and at a
//! blank followed by a `switch` or a Revival Blessing heal: a replace in the middle of the turn before
//! `upkeep`, at the end of the turn after it. A decision is given out only once the lines that settle it
//! have been read: a turn's choices are known when its residual starts.

use crate::line::*;
use cg_engine::sim::data::*;
use cg_engine::sim::doubles::chooses_target;
use cg_engine::sim::log::{vol_end_shown, vol_start_show, Detail, Fx, ItemWhat, Row, SideWhat, VolShow, Who};
use cg_engine::sim::state::Winner;
use std::collections::VecDeque;

/// The online reading: lines fed as the game shows them, with requests opened on the way.
pub mod online;
mod rows;
mod shown;
/// What the engine keeps of each Pokémon, side and battle, as the lines show it.
pub mod track;

/// Members of a roster at team preview.
pub const ROSTER: usize = 6;
/// Members brought per side.
pub const BROUGHT: usize = 4;
/// Positions per side.
pub const POSITIONS: usize = 2;

/// Each side's roster index by brought slot (the leads first: slots 0 and 1 at positions a and b).
pub type Picks = [[u8; BROUGHT]; 2];

/// Why a game is not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Refusal {
    /// An Illusion user (Zoroark, Zorua and their Hisuian forms) on either roster of six.
    Illusion,
    /// Ally Switch was used
    AllySwitch,
}

impl Refusal {
    /// The reason as printed.
    pub fn text(self) -> &'static str {
        match self {
            Refusal::Illusion => "an Illusion user on a roster",
            Refusal::AllySwitch => "Ally Switch used",
        }
    }
}

/// Why the Follower stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    Refused(Refusal),
    /// A line the reader cannot place; nothing after the last turn read in full is given. `why` is a fixed
    /// phrase with numbers and the line's kind word, never text of the line.
    Unplaced { turn: u32, why: String },
}

// --------------------------------------------------------------------------------------------- record

/// An item as the log has shown it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemState {
    #[default]
    Unknown,
    Held(ItemId),
    /// Used up, eaten, knocked off or given away (the last item when known).
    Gone(ItemId),
}

/// One roster member as the log has shown it. Nothing here depends on a build the log did not show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MonRecord {
    /// As at team preview.
    pub species: SpeciesId,
    /// As shown now (Mega, other forms).
    pub form: SpeciesId,
    pub seen: bool,
    pub position: Option<u8>,
    /// HP as shown, with its scale (`hp/max`, `max` 100 in a public log); `None` before it is seen
    pub hp: Option<(u16, u16)>,
    /// The colour letter shown with the HP (a public log's 20 and 50).
    pub hp_color: Option<char>,
    pub fainted: bool,
    pub status: Status,
    /// The turn the status was shown to start (0 when it came with the Pokémon).
    pub status_turn: u32,
    pub boosts: [i8; 7],
    /// Conditions on the field, in the order they started (left behind when it leaves the field).
    pub volatiles: Vec<VolRecord>,
    pub item: ItemState,
    pub ability: Option<AbilityId>,
    /// Its own moves used, with the number of uses (called and locked repeats not counted).
    pub moves: Vec<(MoveId, u16)>,
    /// The last move it used as an action.
    pub last_move: Option<MoveId>,
    pub mega: bool,
    /// The Pokémon it transformed into (side, roster index), while on the field.
    pub transformed: Option<(u8, u8)>,
    /// The turn it last came in.
    pub entered: u32,
    /// Commanding from inside its ally (Commander), with that ally's roster index.
    pub commanding: Option<u8>,
    /// What the engine keeps of it, read from the lines (see `track`).
    pub t: track::MonTrack,
    /// What the lines showed of its brought build (see `crate::reveal`).
    pub shown: crate::reveal::Shown,
}

/// A volatile condition as the engine keeps it, with what the lines show of its state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VolRecord {
    pub c: Cond,
    /// The turn it started.
    pub since: u32,
    /// The Pokémon that caused it (None: itself).
    pub source: Option<(u8, u8)>,
    /// Turns left as the engine counts them; for a drawn length, less the drawn number.
    pub dur: i8,
    pub mv: MoveId,
    pub data: i8,
    pub data2: i8,
    pub data3: i8,
    pub counter: i16,
    /// Residual phases run since it started.
    pub res: i8,
    /// What the lines counted of it: confusion's attempts, a locked move's uses.
    pub n: i8,
    /// The smallest drawn number its source allows.
    pub lo: i8,
    /// Numbered for the look-ahead of a drawn length.
    pub ep: u32,
    /// Kept only when the holder's ability is this one (none: always).
    pub if_ability: AbilityId,
    /// Kept only when the holder's item is this one (none: always).
    pub if_item: ItemId,
    /// A charging move's first turn: who stood at each position of each side then (roster index): on the
    /// foe side only the living, and with no foe alive both entries hold the foe the engine falls back to.
    pub stood: [[Option<u8>; 2]; 2],
    /// A Choice lock whose holder lost its item: the turn of the loss and the item it held before (none:
    /// the sheet's); the lock stays until the next turn start or move.
    pub lost: Option<(u32, ItemId)>,
    /// A locked move's last use ended with its user confused: an end then shows no line.
    pub quiet: bool,
    /// A charging move's first turn with a foe's Follow Me or Rage Powder of this turn standing: that foe, and
    /// whether it is Rage Powder (a powder).
    pub redirect: Option<((u8, u8), bool)>,
}

/// A side condition with its layers and the turn it started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CondRecord {
    pub c: Cond,
    pub layers: u8,
    pub since: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
/// One side of the public record.
pub struct SideRecord {
    pub mons: Vec<MonRecord>,
    /// The roster index at each position (a fainted Pokémon keeps its position until replaced).
    pub at: [Option<u8>; POSITIONS],
    pub conds: Vec<CondRecord>,
    pub mega_spent: bool,
    /// What the engine keeps of the side, read from the lines.
    pub t: track::SideTrack,
}

/// The public record of a doubles game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DBattle {
    pub sides: [SideRecord; 2],
    pub turn: u32,
    /// Weather, terrain and rooms with the turn each started.
    pub weather: Option<(Cond, u32)>,
    pub terrain: Option<(Cond, u32)>,
    pub rooms: Vec<(Cond, u32)>,
    pub ended: bool,
    pub winner: Option<u8>,
    /// What the engine keeps of the battle, read from the lines.
    pub t: track::BattleTrack,
    /// At a replace: for each Pokémon on the field, the record at the last turn start it stood on the field
    /// (its turn-start flags were set then).
    pub starts: Vec<((u8, u8), std::sync::Arc<DBattle>)>,
    /// Each side read mirrored: its positions a and b exchanged from the log's own (the rules that pick a
    /// position by its place, such as the first foe, follow the log's frame).
    pub mirror: [bool; 2],
    /// An item line that moves an item or brings one back was read (items may have changed hands).
    pub items_moved: bool,
    /// `-item` and `-enditem` lines whose cause is not on the reader's table, by kind and cause, with counts
    pub unlisted_item_lines: Vec<(String, u32)>,
}

impl DBattle {
    /// The record of `side`'s roster member `r`.
    pub fn mon(&self, side: usize, r: usize) -> &MonRecord {
        &self.sides[side].mons[r]
    }
    /// The roster index standing at a position, alive.
    pub fn alive_at(&self, side: usize, pos: usize) -> Option<u8> {
        self.sides[side].at[pos].filter(|&r| !self.sides[side].mons[r as usize].fainted)
    }
    /// The position the log calls `p` on a side (positions exchanged on a side read mirrored).
    pub fn log_pos(&self, side: usize, p: usize) -> usize {
        if self.mirror[side] {
            1 - p
        } else {
            p
        }
    }
}

// --------------------------------------------------------------------------------------------- decisions

/// The three kinds of decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Turn,
    /// A replace after `upkeep`.
    EndReplace,
    /// A replace while the turn is still being played (a pivot move, Eject Button, Revival Blessing, ...).
    MidReplace,
}

/// The target location of a move choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    /// This location: +1 and +2 the foes at positions a and b, -1 and -2 the own side's, 0 none.
    At(i8),
    /// Any location the move could have been aimed at.
    Any,
}

/// What the log allows of one position's choice. The allowed set is this intersected with what is legal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Move { mv: MoveId, aim: Aim, mega: bool },
    /// Every move action, with Mega Evolution as seen (`None`: either), and no switch.
    AnyMove { mega: Option<bool> },
    /// The member at this roster index comes in (or is revived).
    Switch(u8),
    Pass,
    /// Every action.
    Any,
}

/// The rule that gave a choice (spec rules of what a move line, a switch and silence say).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Why {
    /// A move with its target as named, a switch, a pass the State fixes.
    Shown,
    /// A move whose target type takes no chosen target.
    NoTargetChoice,
    /// The named target drew the move (Follow Me, Rage Powder earlier in the turn).
    Redirected,
    /// Lightning Rod or Storm Drain took the move
    Absorbed,
    /// A position the move could have been aimed at held no Pokémon able to be hit.
    Retargeted,
    /// `[notarget]`, or `[still]` with no target
    NoTarget,
    /// Asked and showed no line (flinch, sleep, paralysis, confusion, fainted first, dragged out).
    NotActed,
    /// A `cant` line that names the move.
    CantNamesMove,
    /// Encore took hold before it acted: the encored move ran in place of its choice
    Encored,
    /// A move that takes a target hit as a spread move (Expanding Force in Psychic Terrain).
    Spread,
    /// A Ghost's Curse at a foe: aimed there or at its ally (Showdown then picks a foe at random).
    CurseAtAlly,
    /// A locked move or a recharge (`[from]lockedmove`): the State fixes the choice.
    Locked,
    /// Commanding from inside its ally (Commander): the forced pass; or it went in before it acted (its
    /// Mega Evolution, if chosen, did not happen).
    Commander,
    /// Dragon Darts: it may go at the other foe when the one aimed at cannot be hit
    SmartTarget,
    /// No Pokémon able to act at the position.
    Empty,
    /// A Revival Blessing replace: the revived member.
    Revived,
    /// The game ended before the decision was played.
    NeverPlayed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// One position's label: the choice it took and why it is known.
pub struct Label {
    pub choice: Choice,
    pub why: Why,
}

impl Label {
    fn new(choice: Choice, why: Why) -> Label {
        Label { choice, why }
    }
}

const PASS: Label = Label { choice: Choice::Pass, why: Why::Shown };

#[derive(Clone, Debug, PartialEq)]
/// One decision of the game, with each asked position's label.
pub struct Decision {
    pub kind: Kind,
    /// The turn it belongs to.
    pub turn: u32,
    pub asked: [bool; 2],
    /// Per side and position (meaningful for the sides asked).
    pub labels: [[Label; POSITIONS]; 2],
    /// false for a decision asked and never played (the log ended first)
    pub played: bool,
    /// The lines fed when the decision is asked: after the `turn` line of a turn, before the blank line that
    /// opens a replace step, all of them for a replace still owed when the log ends.
    pub at_line: usize,
}

/// One step: the decision that starts it (none for the game's start) and the rows of its lines.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub decision: Option<Decision>,
    /// The public record at the decision.
    pub record: Option<DBattle>,
    pub rows: Vec<Row>,
    /// Encore rows whose move was filled from the target's last move in the record
    pub encore_filled: usize,
}

// --------------------------------------------------------------------------------------------- follower

/// A turn decision being settled: per side and position, the Pokémon asked and what is known so far.
#[derive(Clone, Copy, Debug, Default)]
struct TurnAsk {
    mon: [[Option<u8>; POSITIONS]; 2],
    label: [[Option<Label>; POSITIONS]; 2],
    mega: [[bool; POSITIONS]; 2],
    /// A charging move's first line gave the choice: a later line of the same move with no tag refines it.
    charging: [[bool; POSITIONS]; 2],
}

/// A closed step waiting for its decision to be settled.
struct Closed {
    decision: Option<usize>,
    rows: Vec<Row>,
    encore_filled: usize,
}

/// The current move's user and target, for the lines inside it.
#[derive(Clone, Copy, Debug)]
struct CurMove {
    user: (u8, u8),
    mv: MoveId,
    target: Option<(u8, u8)>,
    /// The turn choice of the user this line made (side, position), for Lightning Rod.
    choice: Option<(u8, u8)>,
}

/// The reader: Showdown doubles lines in, the record, rows and decisions out.
pub struct Follower {
    picks: Picks,
    /// The sides whose lines are read with positions a and b exchanged.
    swap: [bool; 2],
    slot_of: [[Option<u8>; ROSTER]; 2],
    pub battle: DBattle,
    stopped: Option<Stop>,
    // structure
    opened: bool,
    held_blank: bool,
    residual: bool,
    moved: bool,
    upkeep: bool,
    step_lines: usize,
    /// `-message` lines of the step (a forfeit or a timer: no action)
    msg_lines: usize,
    rows: Vec<Row>,
    encore_filled: usize,
    closed: VecDeque<Closed>,
    decisions: Vec<Decision>,
    /// The record at each decision.
    records: Vec<DBattle>,
    settled: Vec<bool>,
    /// The decision whose step is being read.
    open: Option<usize>,
    /// The turn decision whose choices are still being settled.
    turn_dec: Option<usize>,
    ask: TurnAsk,
    /// A replace decision still taking its leading switch lines.
    replace_dec: Option<usize>,
    out: VecDeque<Step>,
    // context of the lines
    cur: Option<CurMove>,
    /// Pokémon that drew moves this turn (Follow Me, Rage Powder)
    redirectors: Vec<(u8, u8)>,
    /// A Berry just eaten (a cure that follows is its).
    eaten: Option<((u8, u8), ItemId)>,
    /// An item used up during a Trick or Switcheroo, before the line that hands it over.
    swap_used: Option<((u8, u8), ItemId)>,
    /// The last Revival Blessing user (side, position).
    reviver: Option<(u8, u8)>,
    /// The member a Revival Blessing heal of this replace step revived (side, roster index): its switch back
    /// into the position it fell at comes with the revival and is no choice.
    revived_now: Option<(u8, u8)>,
    /// Per Pokémon, the record at the last turn start it stood on the field.
    last_start: Vec<((u8, u8), std::sync::Arc<DBattle>)>,
    /// The turn line was read and its decision not yet played.
    fresh_turn: bool,
    /// The Pokémon an Instruct makes move now (that move is not its choice).
    instructed: Option<(u8, u8)>,
    /// Silent lines of a Pokémon on its way out read after a held blank (they do not tell a replace).
    held_lines: Vec<Line>,
    /// The Pokémon Leech Seed just drained (the silent heal that follows is from it).
    seeded: Option<(u8, u8)>,
    /// Future Sight and Doom Desire waiting: the user, and the side and position aimed at
    future: Vec<((u8, u8), (u8, Option<u8>))>,
    /// The Pokémon a foreseen attack just ended on, its user and the move (the damage that follows is it).
    future_hit: Option<((u8, u8), (u8, u8), MoveId)>,
    /// What the reveals keep between lines.
    watch: shown::Watch,
    /// Lines fed so far.
    fed: usize,
    /// The lines fed before the blank line now held.
    held_at: usize,
    /// The online reading (`Follower::online`).
    online: Option<Box<online::Online>>,
    /// The Pokémon whose move actions began this turn, in order.
    turn_acts: Vec<(u8, u8)>,
    /// Each replace in the middle of this turn: its number, the Pokémon asked at the turn start that had not
    /// acted then (side, roster index, position), and how many actions had begun.
    mid_open: Vec<(u32, Vec<(u8, u8, u8)>, usize)>,
    /// The Pokémon at each position at the turn start.
    turn_at: [[Option<u8>; POSITIONS]; 2],
    /// Quick Claw or Quick Draw shown at this turn's start
    turn_quick: Vec<(u8, u8)>,
}

/// The base species name a line's ident shows for a species (`Slowking` for `Slowking-Galar`).
pub fn base_name(s: SpeciesId) -> &'static str {
    crate::write::base_name(s)
}

fn root(s: SpeciesId) -> SpeciesId {
    let d = s.data();
    match d.mega_from {
        Some(m) => m.data().base_species,
        None => d.base_species,
    }
}

/// The species a details or ident name names.
pub fn species_named(name: &str) -> Option<SpeciesId> {
    SpeciesId::from_id(&to_id(name))
}

/// The part of an effect after `move: `, `ability: ` or `item: `.
pub fn effect_name(s: &str) -> &str {
    for p in ["move: ", "ability: ", "item: ", "pokemon: "] {
        if let Some(x) = s.strip_prefix(p) {
            return x;
        }
    }
    s
}

/// The move an effect name names (`move: ` prefix allowed).
pub fn move_named(s: &str) -> Option<MoveId> {
    MoveId::from_id(&to_id(effect_name(s)))
}
/// The item an effect name names (`item: ` prefix allowed).
pub fn item_named(s: &str) -> Option<ItemId> {
    ItemId::from_id(&to_id(effect_name(s)))
}
/// The ability an effect name names (`ability: ` prefix allowed).
pub fn ability_named(s: &str) -> Option<AbilityId> {
    AbilityId::from_id(&to_id(effect_name(s)))
}
/// The condition an effect name names.
pub fn cond_named(s: &str) -> Option<Cond> {
    Cond::from_id(&to_id(effect_name(s)))
}
/// A type as a line names it (`???` is no type).
pub fn type_named(s: &str) -> Option<Type> {
    if s == "???" {
        Some(Type::Typeless)
    } else {
        type_from_id(&to_id(s))
    }
}

fn is_rb_heal(l: &Line) -> bool {
    matches!(l, Line::Heal(h) if h.tags.from() == Some("move: Revival Blessing"))
}

/// Regenerator's heal and Natural Cure's cure, written silently as a Pokémon leaves.
fn is_way_out(l: &Line) -> bool {
    let silent = |t: &Tags, ab: &str| t.has(&TagKind::Silent) && t.from() == Some(ab);
    match l {
        Line::Heal(h) => silent(&h.tags, "ability: Regenerator"),
        Line::CureStatus { tags, .. } => silent(tags, "ability: Natural Cure"),
        // Zero to Hero changes form as the Pokémon leaves
        Line::DetailsChange { details, .. } => to_id(&details.species) == "palafinhero",
        _ => false,
    }
}

impl Follower {
    /// A Follower for a game whose picks are known (roster index by brought slot, per side).
    pub fn new(picks: Picks) -> Follower {
        Follower::new_mirrored(picks, [false; 2])
    }

    /// A Follower fed the lines of a log as played, for a game whose brought order is `order` (the leads in
    /// roster order at positions a and b): a side with `mirror` set stood the other way round, and every ident,
    /// target and `[spread]` entry of that side is read with positions a and b exchanged, so that the steps,
    /// labels and records come out in the game's order.
    pub fn new_mirrored(order: Picks, mirror: [bool; 2]) -> Follower {
        let picks = order;
        let mut slot_of = [[None; ROSTER]; 2];
        for side in 0..2 {
            for (slot, &r) in picks[side].iter().enumerate() {
                if (r as usize) < ROSTER {
                    slot_of[side][r as usize] = Some(slot as u8);
                }
            }
        }
        Follower {
            picks,
            swap: mirror,
            slot_of,
            battle: DBattle { mirror, ..DBattle::default() },
            stopped: None,
            opened: true,
            held_blank: false,
            residual: false,
            moved: false,
            upkeep: false,
            step_lines: 0,
            msg_lines: 0,
            rows: Vec::new(),
            encore_filled: 0,
            closed: VecDeque::new(),
            decisions: Vec::new(),
            records: Vec::new(),
            settled: Vec::new(),
            open: None,
            turn_dec: None,
            ask: TurnAsk::default(),
            replace_dec: None,
            out: VecDeque::new(),
            cur: None,
            redirectors: Vec::new(),
            eaten: None,
            swap_used: None,
            reviver: None,
            revived_now: None,
            last_start: Vec::new(),
            fresh_turn: false,
            instructed: None,
            held_lines: Vec::new(),
            seeded: None,
            future: Vec::new(),
            future_hit: None,
            watch: shown::Watch::default(),
            fed: 0,
            held_at: 0,
            online: None,
            turn_acts: Vec::new(),
            mid_open: Vec::new(),
            turn_at: [[None; POSITIONS]; 2],
            turn_quick: Vec::new(),
        }
    }

    /// The picks the reader follows the game with.
    pub fn picks(&self) -> &Picks {
        &self.picks
    }

    /// The sides whose positions the read exchanged from the log's own (before the first line).
    pub fn set_mirror(&mut self, mirror: [bool; 2]) {
        self.battle.mirror = mirror;
    }

    /// Why the Follower stopped, if it did.
    pub fn stopped(&self) -> Option<&Stop> {
        self.stopped.as_ref()
    }

    /// The steps settled so far, in order.
    /// The steps released so far, each record told how the sleeps seen so far ended.
    pub fn take_steps(&mut self) -> Vec<Step> {
        let mut v: Vec<Step> = self.out.drain(..).collect();
        track::settle_steps(&mut v, &self.battle);
        v
    }

    /// The steps released so far with no look-ahead: each record as it stood at its decision.
    pub fn take_steps_unsettled(&mut self) -> Vec<Step> {
        self.out.drain(..).collect()
    }

    /// One line. After a stop every line is refused with the same reason.
    pub fn feed(&mut self, l: &Line) -> Result<(), Stop> {
        if let Some(s) = &self.stopped {
            return Err(s.clone());
        }
        self.fed += 1;
        if self.online.is_some() {
            match self.online_before(l) {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                Err(s) => {
                    self.stopped = Some(s.clone());
                    return Err(s);
                }
            }
        }
        let m;
        let l = if self.swap[0] || self.swap[1] {
            m = l.mirrored(self.swap);
            &m
        } else {
            l
        };
        let mut r = self.feed_inner(l);
        if let Err(Stop::Unplaced { why, .. }) = &mut r {
            // the kind word of the line, never its text
            why.push_str(&format!(" ({})", l.kind()));
        }
        if r.is_ok() && self.online.is_some() {
            self.online_after(l);
        }
        if let Err(s) = &r {
            self.stopped = Some(s.clone());
        }
        r
    }

    /// The log ended: the last step is closed, and a decision asked and never played is kept with every
    /// action allowed.
    pub fn finish(&mut self) -> Result<(), Stop> {
        if let Some(s) = &self.stopped {
            return Err(s.clone());
        }
        if self.held_blank {
            self.held_blank = false;
            self.residual_starts();
            for h in std::mem::take(&mut self.held_lines) {
                self.feed_inner(&h)?;
            }
        }
        if self.battle.ended {
            self.close_step();
            self.settle_all();
            // a game that ended with no side out of Pokémon (a forfeit) keeps a replace it still owed
            if !self.wiped_out() {
                self.owed_replace(false);
            }
            return Ok(());
        }
        if self.fresh_turn && self.step_lines == self.msg_lines {
            // the turn decision was asked and never played
            if let Some(d) = self.open {
                self.never_played(d);
            }
            self.close_step();
            self.settle_all();
            return Ok(());
        }
        // a log cut where a replace in the middle of a turn is asked: the move before it is over
        if !self.upkeep && self.mid_owed().iter().any(|x| *x) {
            self.t_end_move();
        }
        self.close_step();
        self.settle_all();
        self.owed_replace(true);
        Ok(())
    }

    /// The sides a replace in the middle of a turn is owed to: a Pokémon leaving that still stands, and one
    /// left to send.
    fn mid_owed(&self) -> [bool; 2] {
        let mut a = [false; 2];
        for &((s, r), mv) in &self.battle.t.leaving {
            let sd = &self.battle.sides[s as usize];
            // Revival Blessing asks for a fainted member, not one on the bench
            let more = if mv == moves::REVIVALBLESSING {
                self.picks[s as usize].iter().any(|&x| sd.mons.get(x as usize).map_or(false, |m| m.fainted))
            } else {
                self.bench(s as usize) > 0
            };
            if !sd.mons[r as usize].fainted && more {
                a[s as usize] = true;
            }
        }
        a
    }

    /// A side whose brought members have all fainted.
    fn wiped_out(&self) -> bool {
        (0..2).any(|side| {
            let sd = &self.battle.sides[side];
            // a member not yet seen (online, their side) is standing
            let unseen = |r: u8| self.online.is_some() && r == online::UNSEEN;
            self.picks[side].iter().all(|&r| !unseen(r) && sd.mons.get(r as usize).map_or(true, |m| m.fainted))
        })
    }

    /// A replace still owed when the log ends: kept with every action allowed. `cut`: the log stops where the
    /// replace is asked, and one leaving after the residual (Emergency Exit) is owed one too.
    fn owed_replace(&mut self, cut: bool) {
        let kind = if self.upkeep { Kind::EndReplace } else { Kind::MidReplace };
        let asked = match kind {
            Kind::EndReplace if cut => {
                let (e, m) = (self.end_replace_sides(), self.mid_owed());
                [e[0] || m[0], e[1] || m[1]]
            }
            Kind::EndReplace => self.end_replace_sides(),
            _ => self.mid_owed(),
        };
        if asked.iter().any(|x| *x) {
            self.held_at = self.fed;
            let d = self.new_decision(kind, asked);
            self.never_played(d);
            self.closed.push_back(Closed { decision: Some(d), rows: vec![], encore_filled: 0 });
            self.release();
        }
    }

    fn unplaced(&self, why: String) -> Stop {
        Stop::Unplaced { turn: self.battle.turn, why }
    }

    // ----------------------------------------------------------------------------------------- structure

    fn feed_inner(&mut self, l: &Line) -> Result<(), Stop> {
        if l.is_ignored() {
            return Ok(());
        }
        match l {
            Line::Swap { .. } => return Err(Stop::Refused(Refusal::AllySwitch)),
            Line::Switch { kind: SwitchKind::Replace, .. } => return Err(Stop::Refused(Refusal::Illusion)),
            Line::Poke { side, details, .. } => {
                let sp = species_named(&details.species).ok_or_else(|| self.unplaced("an unknown species".into()))?;
                let side = *side as usize;
                if side < 2 {
                    if is_illusion_user(sp) {
                        return Err(Stop::Refused(Refusal::Illusion));
                    }
                    if self.battle.sides[side].mons.len() < ROSTER {
                        self.battle.sides[side].mons.push(MonRecord { species: sp, form: sp, ..Default::default() });
                        if let Some(m) = self.battle.sides[side].mons.last_mut() {
                            m.shown.gender = Some(match details.gender {
                                Some('M') => 1,
                                Some('F') => 2,
                                _ => 0,
                            });
                        }
                    }
                }
                return Ok(());
            }
            _ => {}
        }
        // a result or a forfeit after a turn line with no action: that turn's decision was never played
        let ends = matches!(l, Line::Win(_) | Line::Tie | Line::Message { kind: MessageKind::Forfeit | MessageKind::Inactive, .. });
        if ends && self.fresh_turn && self.step_lines == self.msg_lines {
            if let Some(d) = self.open.filter(|&d| self.turn_dec == Some(d)) {
                self.never_played(d);
            }
        }
        if self.held_blank {
            if is_way_out(l) {
                self.held_lines.push(l.clone());
                return Ok(());
            }
            self.held_blank = false;
            if matches!(l, Line::Switch { kind: SwitchKind::Switch, .. }) || is_rb_heal(l) {
                self.replace_starts();
            } else {
                self.residual_starts();
            }
            for h in std::mem::take(&mut self.held_lines) {
                self.feed_inner(&h)?;
            }
        }
        if let Line::Blank = l {
            if self.online.as_mut().map_or(false, |o| std::mem::take(&mut o.swallow_blank)) {
                // the blank of a replace that a request opened already
                return Ok(());
            }
            if !self.opened {
                self.opened = true;
            } else {
                self.held_blank = true;
                self.held_at = self.fed.saturating_sub(1);
            }
            return Ok(());
        }
        if let Some(o) = self.online.as_mut() {
            o.swallow_blank = false;
        }
        self.step_lines += 1;
        if matches!(l, Line::Message { .. }) {
            self.msg_lines += 1;
        }
        // a replace decision takes its leading switch lines
        if let Some(d) = self.replace_dec {
            let leading = matches!(l, Line::Switch { kind: SwitchKind::Switch, .. }) || is_rb_heal(l) || is_way_out(l);
            if leading {
                self.replace_line(d, l)?;
            } else {
                self.replace_dec = None;
                self.revived_now = None;
                self.settle(d);
            }
        }
        if !matches!(l, Line::CureStatus { .. }) {
            // an eaten Berry's cure follows it at once
            let keep = matches!(l, Line::EndItem(_));
            if !keep {
                self.eaten = None;
            }
        }
        match l {
            Line::Turn(n) => {
                self.t_turn(*n);
                self.settle_turn();
                self.rows.push(Row::Turn(*n as u16));
                self.battle.turn = *n;
                self.close_step();
                self.new_turn(*n);
                return Ok(());
            }
            Line::Upkeep => {
                self.t_no_actor();
                self.t_upkeep();
                self.settle_turn();
                self.upkeep = true;
                self.cur = None;
                return Ok(());
            }
            Line::Win(w) => {
                self.settle_turn();
                self.battle.ended = true;
                self.battle.winner = match w.as_str() {
                    "p1" => Some(0),
                    "p2" => Some(1),
                    _ => None,
                };
                let winner = self.battle.winner.map_or(Winner::default(), Winner::Side);
                self.rows.push(Row::End { winner });
                return Ok(());
            }
            Line::Tie => {
                self.settle_turn();
                self.battle.ended = true;
                self.rows.push(Row::End { winner: Winner::Tie });
                return Ok(());
            }
            _ => {}
        }
        // a foreseen attack's end and a Leech Seed drain speak only for the line right after them
        // (a resist Berry eaten and an Endure that holds come between the end and its damage)
        let between = match l {
            Line::EndItem(_) => true,
            Line::Activate(e) => matches!(e.effect.as_str(), "move: Endure" | "ability: Sturdy" | "item: Focus Band"),
            _ => false,
        };
        if !between && !matches!(l, Line::Damage(_) | Line::Crit(_) | Line::SuperEffective { .. } | Line::Resisted { .. }) {
            self.future_hit = None;
        }
        if !matches!(l, Line::Heal(_)) {
            self.seeded = None;
        }
        self.rows_of(l)
    }

    fn new_decision(&mut self, kind: Kind, asked: [bool; 2]) -> usize {
        // a turn is asked after its line, a replace before the blank line that opens its step
        let at_line = if kind == Kind::Turn { self.fed } else { self.held_at };
        self.decisions.push(Decision { kind, turn: self.battle.turn, asked, labels: [[PASS; POSITIONS]; 2], played: true, at_line });
        let mut rec = self.battle.clone();
        // a replace in the middle of a turn: the move actions still to run are known once the turn is read (a log
        // cut there settles the turn before the replace is asked)
        if kind == Kind::MidReplace {
            let id = self.decisions.len() as u32;
            rec.t.mid_id = Some(id);
            let mut pending = Vec::new();
            for side in 0..2 {
                // in the log's order of positions
                for lp in 0..POSITIONS {
                    let pos = self.battle.log_pos(side, lp);
                    let Some(r) = self.ask.mon[side][pos] else { continue };
                    let switched = matches!(self.ask.label[side][pos], Some(Label { choice: Choice::Switch(_), .. }));
                    if !switched && !self.battle.sides[side].mons[r as usize].t.acted {
                        pending.push((side as u8, r, pos as u8));
                    }
                }
            }
            // as known at the decision: none of them acted yet, their choices as asked
            let acts: Vec<track::MidAct> = pending
                .iter()
                .map(|&(side, r, pos)| track::MidAct {
                    m: (side, r),
                    pos,
                    choice: self.ask.label[side as usize][pos as usize].map_or(Choice::AnyMove { mega: Some(self.ask.mega[side as usize][pos as usize]) }, |l| l.choice),
                    acted: false,
                    quick: self.turn_quick.contains(&(side, r)),
                    at: self.turn_at,
                })
                .collect();
            rec.t.mid_queues.push((id, acts));
            self.mid_open.push((id, pending, self.turn_acts.len()));
        }
        // the choices made at a decision set every speed again
        self.t_speed_set();
        if kind == Kind::Turn {
            // the flags of a turn start are set on each Pokémon on the field
            let a = std::sync::Arc::new(rec.clone());
            for side in 0..2 {
                for r in self.battle.sides[side].at.iter().flatten() {
                    let m = (side as u8, *r);
                    self.last_start.retain(|x| x.0 != m);
                    self.last_start.push((m, a.clone()));
                }
            }
        } else {
            for side in 0..2 {
                for r in self.battle.sides[side].at.iter().flatten() {
                    let m = (side as u8, *r);
                    if let Some(x) = self.last_start.iter().find(|x| x.0 == m) {
                        rec.starts.push(x.clone());
                    }
                }
            }
        }
        // a Pokémon off the field keeps the flags of the last turn start it stood at
        for x in &self.last_start {
            let on = self.battle.sides[x.0 .0 as usize].at.iter().flatten().any(|r| *r == x.0 .1);
            if !on {
                rec.starts.push(x.clone());
            }
        }
        if self.online.is_some() {
            let d = self.decisions.len() - 1;
            self.online_decision(d, &rec);
        }
        self.records.push(rec);
        self.settled.push(false);
        self.decisions.len() - 1
    }

    fn never_played(&mut self, d: usize) {
        let dec = &mut self.decisions[d];
        dec.played = false;
        for side in 0..2 {
            for pos in 0..POSITIONS {
                dec.labels[side][pos] = Label::new(Choice::Any, Why::NeverPlayed);
            }
        }
        if self.turn_dec == Some(d) {
            self.turn_dec = None;
        }
        self.settled[d] = true;
    }

    /// A new turn: its decision asks both sides; each position's Pokémon is noted.
    fn new_turn(&mut self, n: u32) {
        self.moved = false;
        self.upkeep = false;
        self.residual = false;
        self.redirectors.clear();
        self.turn_acts.clear();
        self.mid_open.clear();
        self.turn_quick.clear();
        self.turn_at = [self.battle.sides[0].at, self.battle.sides[1].at];
        self.battle.t.leaving.clear();
        self.battle.t.fainted_pivots.clear();
        self.cur = None;
        self.s_turn();
        let d = self.new_decision(Kind::Turn, [true, true]);
        self.decisions[d].turn = n;
        self.open = Some(d);
        self.turn_dec = Some(d);
        self.fresh_turn = true;
        self.ask = TurnAsk::default();
        for side in 0..2 {
            for pos in 0..POSITIONS {
                let at = self.battle.sides[side].at[pos];
                self.ask.mon[side][pos] = None;
                match at {
                    Some(r) if !self.battle.sides[side].mons[r as usize].fainted => {
                        if self.battle.sides[side].mons[r as usize].commanding.is_some() {
                            self.ask.label[side][pos] = Some(Label::new(Choice::Pass, Why::Commander));
                        } else {
                            self.ask.mon[side][pos] = Some(r);
                        }
                    }
                    _ => self.ask.label[side][pos] = Some(Label::new(Choice::Pass, Why::Empty)),
                }
            }
        }
    }

    /// A blank was not followed by a replace: the residual starts (or the game's last lines come).
    fn residual_starts(&mut self) {
        self.t_no_actor();
        // the turn's guards end silently at the residual
        for sd in self.battle.sides.iter_mut() {
            let guard = |c: Cond| c == conds::WIDEGUARD || c == conds::QUICKGUARD;
            sd.conds.retain(|x| !guard(x.c));
            sd.t.cond_orders.retain(|x| !guard(x.0));
        }
        if self.turn_dec.is_some() {
            self.residual = true;
            self.settle_turn();
            // the residual sets every speed before its effects (Trick Room's end) run
            self.t_speed_set();
        }
        self.cur = None;
    }

    /// A blank followed by a switch or a revival: a replace decision starts a step.
    fn replace_starts(&mut self) {
        // the move before the replace is over
        self.t_end_move();
        self.close_step();
        let kind = if self.upkeep { Kind::EndReplace } else { Kind::MidReplace };
        let asked = if kind == Kind::EndReplace { self.end_replace_sides() } else { [false; 2] };
        let d = self.new_decision(kind, asked);
        self.open = Some(d);
        self.replace_dec = Some(d);
        self.revived_now = None;
        self.opened = true;
        self.fresh_turn = false;
    }

    /// A leading line of a replace step: the switch (or revival) it shows.
    fn replace_line(&mut self, d: usize, l: &Line) -> Result<(), Stop> {
        match l {
            Line::Switch { who, .. } => {
                let pos = who.pos.ok_or_else(|| self.unplaced("a switch with no position".into()))? as usize;
                let r = self.entrant(who.side as usize, l)?;
                // the revived member goes back to the position it fell at as part of the revival
                if self.revived_now.take() == Some((who.side, r)) {
                    return Ok(());
                }
                let dec = &mut self.decisions[d];
                dec.asked[who.side as usize] = true;
                dec.labels[who.side as usize][pos] = Label::new(Choice::Switch(r), Why::Shown);
            }
            Line::Heal(h) if is_rb_heal(l) => {
                let side = h.who.side as usize;
                let r = self.named(side, &h.who.name).ok_or_else(|| self.unplaced("a revived Pokémon not on the roster".into()))?;
                let pos = match self.reviver {
                    Some((s, p)) if s as usize == side => p as usize,
                    _ => return Err(self.unplaced("a revival with no Revival Blessing user".into())),
                };
                if let Some(u) = self.battle.sides[side].at[pos] {
                    self.rec((side as u8, u)).t.revived = true;
                    // the revival clears its user's switch flag
                    self.battle.t.leaving.retain(|x| *x != ((side as u8, u), moves::REVIVALBLESSING));
                }
                self.revived_now = Some((side as u8, r));
                let dec = &mut self.decisions[d];
                dec.asked[side] = true;
                dec.labels[side][pos] = Label::new(Choice::Switch(r), Why::Revived);
            }
            _ => {}
        }
        Ok(())
    }

    /// The sides that must replace at the end of a turn: a fainted Pokémon at a position and one left to send.
    fn end_replace_sides(&self) -> [bool; 2] {
        let mut a = [false; 2];
        for side in 0..2 {
            let sd = &self.battle.sides[side];
            let flagged = sd.at.iter().flatten().any(|&r| sd.mons[r as usize].fainted);
            a[side] = flagged && self.bench(side) > 0;
        }
        a
    }

    /// Brought members of a side neither fainted nor on the field (online, a member of theirs not yet seen is
    /// on the bench).
    fn bench(&self, side: usize) -> usize {
        let sd = &self.battle.sides[side];
        let unseen = |r: u8| self.online.is_some() && r == online::UNSEEN;
        self.picks[side]
            .iter()
            .filter(|&&r| unseen(r) || ((r as usize) < sd.mons.len() && !sd.mons[r as usize].fainted && !sd.at.contains(&Some(r))))
            .count()
    }

    fn close_step(&mut self) {
        let rows = std::mem::take(&mut self.rows);
        let encore_filled = std::mem::take(&mut self.encore_filled);
        self.closed.push_back(Closed { decision: self.open, rows, encore_filled });
        self.open = None;
        self.opened = false;
        self.step_lines = 0;
        self.msg_lines = 0;
        self.fresh_turn = false;
        self.release();
    }

    /// The turn decision's open positions become what silence allows.
    fn settle_turn(&mut self) {
        let Some(d) = self.turn_dec.take() else { return };
        for side in 0..2 {
            for pos in 0..POSITIONS {
                let lab = match self.ask.label[side][pos] {
                    Some(l) => l,
                    None => Label::new(Choice::AnyMove { mega: Some(self.ask.mega[side][pos]) }, Why::NotActed),
                };
                self.decisions[d].labels[side][pos] = lab;
            }
        }
        self.mid_queues(d);
        self.settle(d);
    }

    /// The move actions still queued at each replace in the middle of the turn `d`, once its lines are read: the
    /// Pokémon that had not acted then, in the order they acted after it (those that never did last), each with
    /// what the log shows of its choice.
    fn mid_queues(&mut self, d: usize) {
        let open = std::mem::take(&mut self.mid_open);
        for (id, pending, n) in open {
            let later = &self.turn_acts[n.min(self.turn_acts.len())..];
            let mut order: Vec<(usize, (u8, u8, u8))> = pending.iter().map(|&p| (later.iter().position(|&m| m == (p.0, p.1)).unwrap_or(usize::MAX), p)).collect();
            order.sort_by_key(|x| x.0);
            let acts: Vec<track::MidAct> = order
                .into_iter()
                .map(|(i, (side, r, pos))| track::MidAct {
                    m: (side, r),
                    pos,
                    choice: self.decisions[d].labels[side as usize][pos as usize].choice,
                    acted: i != usize::MAX,
                    quick: self.turn_quick.contains(&(side, r)),
                    at: self.turn_at,
                })
                .collect();
            self.battle.t.mid_queues.push((id, acts));
        }
    }

    fn settle(&mut self, d: usize) {
        self.settled[d] = true;
        self.release();
    }

    fn settle_all(&mut self) {
        self.settle_turn();
        if let Some(d) = self.replace_dec.take() {
            self.settled[d] = true;
        }
        for s in self.settled.iter_mut() {
            *s = true;
        }
        self.release();
    }

    /// Gives out the closed steps whose decisions are settled, in order.
    fn release(&mut self) {
        while let Some(c) = self.closed.front() {
            if let Some(d) = c.decision {
                if !self.settled[d] {
                    break;
                }
            }
            let c = self.closed.pop_front().unwrap();
            let record = c.decision.map(|d| std::mem::take(&mut self.records[d]));
            if self.online.is_some() {
                // online, no step is kept: the record of each decision is read when it is asked
                continue;
            }
            self.out.push_back(Step { decision: c.decision.map(|d| self.decisions[d].clone()), record, rows: c.rows, encore_filled: c.encore_filled });
        }
    }

    // ----------------------------------------------------------------------------------------- names

    /// The roster index of a member by the name an ident shows.
    fn named(&self, side: usize, name: &str) -> Option<u8> {
        let sd = &self.battle.sides[side];
        let id = to_id(name);
        if let Some(i) = sd.mons.iter().position(|m| to_id(base_name(m.species)) == id) {
            return Some(i as u8);
        }
        let sp = species_named(name)?;
        sd.mons.iter().position(|m| root(m.species) == root(sp)).map(|i| i as u8)
    }

    /// The roster index of the Pokémon a switch line brings in, by its details.
    fn entrant(&self, side: usize, l: &Line) -> Result<u8, Stop> {
        let Line::Switch { details, who, .. } = l else { return Err(self.unplaced("not a switch".into())) };
        let sd = &self.battle.sides[side];
        if let Some(sp) = species_named(&details.species) {
            if let Some(i) = sd.mons.iter().position(|m| m.species == sp || root(m.species) == root(sp)) {
                return Ok(i as u8);
            }
        }
        self.named(side, &who.name).ok_or_else(|| self.unplaced(format!("a Pokémon of p{} not on the roster", side + 1)))
    }

    /// (side, roster index) of an ident: by its position when it has one, else by its name.
    fn mon_of(&self, w: &Ident) -> Result<(u8, u8), Stop> {
        let side = w.side as usize;
        if side >= 2 {
            return Err(self.unplaced(format!("an ident of side {}", w.side + 1)));
        }
        if let Some(pos) = w.pos {
            if let Some(r) = self.battle.sides[side].at.get(pos as usize).copied().flatten() {
                return Ok((w.side, r));
            }
            return Err(self.unplaced(format!("nobody at p{} position {}", w.side + 1, pos + 1)));
        }
        self.named(side, &w.name).map(|r| (w.side, r)).ok_or_else(|| self.unplaced(format!("an unknown Pokémon of p{}", w.side + 1)))
    }

    /// The engine's name of a Pokémon: side and brought slot.
    fn who(&self, m: (u8, u8)) -> Result<Who, Stop> {
        match self.slot_of[m.0 as usize][m.1 as usize] {
            Some(s) => Ok((m.0, s)),
            None => Err(self.unplaced(format!("p{} roster member {} is not among the picks", m.0 + 1, m.1))),
        }
    }

    fn rec(&mut self, m: (u8, u8)) -> &mut MonRecord {
        &mut self.battle.sides[m.0 as usize].mons[m.1 as usize]
    }

    /// The position a Pokémon stands at.
    fn pos_of(&self, m: (u8, u8)) -> Option<u8> {
        (0..POSITIONS).find(|&p| self.battle.sides[m.0 as usize].at[p] == Some(m.1)).map(|p| p as u8)
    }

    // ----------------------------------------------------------------------------------------- choices

    /// The turn decision's position a Pokémon was asked at, while its choice is still open.
    fn asked_pos(&self, m: (u8, u8)) -> Option<usize> {
        self.turn_dec?;
        (0..POSITIONS).find(|&p| self.ask.mon[m.0 as usize][p] == Some(m.1) && self.ask.label[m.0 as usize][p].is_none())
    }

    /// A switch chosen for the turn, before any move.
    fn chosen_switch(&mut self, side: usize, pos: usize, entrant: u8) {
        if self.turn_dec.is_none() || self.open != self.turn_dec || self.moved || self.residual {
            return;
        }
        if self.ask.mon[side][pos].is_some() && self.ask.label[side][pos].is_none() {
            self.ask.label[side][pos] = Some(Label::new(Choice::Switch(entrant), Why::Shown));
        }
    }

    /// The choice a move line shows for its user, when the line is the user's own action.
    fn move_choice(&mut self, user: (u8, u8), mv: MoveId, target: &MoveTarget, tags: &Tags) -> Result<Option<(u8, u8)>, Stop> {
        if self.turn_dec.is_none() || self.residual {
            return Ok(None);
        }
        let side = user.0 as usize;
        // a charging move's first line gave the choice: the move fired at once and names its target
        let refine = (0..POSITIONS).find(|&p| self.ask.mon[side][p] == Some(user.1) && self.ask.charging[side][p]);
        let pos = match (self.asked_pos(user), refine) {
            (Some(p), _) => p,
            (None, Some(p)) => {
                let from = tags.from();
                let same = matches!(self.ask.label[side][p], Some(Label { choice: Choice::Move { mv: m, .. }, .. }) if m == mv);
                if from.is_some() || !same || !matches!(target, MoveTarget::Who(_)) {
                    return Ok(None);
                }
                self.ask.charging[side][p] = false;
                p
            }
            (None, None) => return Ok(None),
        };
        let mega = self.ask.mega[side][pos];
        match tags.from() {
            None => {}
            Some("lockedmove") => {
                self.ask.label[side][pos] = Some(Label::new(Choice::Any, Why::Locked));
                return Ok(None);
            }
            // an ally's Round moved this one up: still its own choice
            Some("move: Round") if mv == moves::ROUND => {}
            Some(_) => return Ok(None),
        }
        let (aim, why) = self.aim(user, mv, target, tags)?;
        self.ask.label[side][pos] = Some(Label::new(Choice::Move { mv, aim, mega }, why));
        // a charging move's first turn names no target
        if matches!(target, MoveTarget::None) && tags.has(&TagKind::Still) {
            self.ask.charging[side][pos] = true;
        }
        Ok(Some((user.0, pos as u8)))
    }

    /// The lines show the Pokémon grounded: Gravity, Ingrain or Smack Down, or none of a Flying type, Levitate
    /// shown, an Air Balloon held and Magnet Rise.
    fn grounded_shown(&self, m: (u8, u8)) -> bool {
        let r = &self.battle.sides[m.0 as usize].mons[m.1 as usize];
        let has = |c: Cond| r.volatiles.iter().any(|v| v.c == c);
        if self.battle.rooms.iter().any(|x| x.0 == conds::GRAVITY) || has(conds::INGRAIN) || has(conds::SMACKDOWN) {
            return true;
        }
        let ty = self.t_types_of(m);
        let flying = ty.types[..ty.n as usize].contains(&Type::Flying);
        let levitate = matches!(self.t_ab_of(m), track::AbNow::Is(a) if a == abilities::LEVITATE);
        let balloon = matches!(r.item, ItemState::Held(items::AIRBALLOON));
        !(flying || levitate || balloon || has(conds::MAGNETRISE))
    }

    /// Where a move line says the move was aimed, and the rule.
    fn aim(&self, user: (u8, u8), mv: MoveId, target: &MoveTarget, tags: &Tags) -> Result<(Aim, Why), Stop> {
        if !chooses_target(mv.data().target) {
            return Ok((Aim::At(0), Why::NoTargetChoice));
        }
        if tags.has(&TagKind::NoTarget) {
            return Ok((Aim::Any, Why::NoTarget));
        }
        let t = match target {
            MoveTarget::Who(w) => self.mon_of(w)?,
            _ => return Ok((Aim::Any, Why::NoTarget)),
        };
        let tpos = match self.pos_of(t) {
            Some(p) => p,
            None => return Ok((Aim::Any, Why::NoTarget)),
        };
        if tags.has(&TagKind::Spread) {
            return Ok((Aim::Any, Why::Spread));
        }
        // Expanding Force by a grounded user in Psychic Terrain goes at both foes, whatever its aim
        let psychic = self.battle.terrain.map_or(false, |x| x.0 == conds::PSYCHICTERRAIN);
        if mv == moves::EXPANDINGFORCE && psychic && t.0 != user.0 && self.grounded_shown(user) {
            return Ok((Aim::Any, Why::Spread));
        }
        if mv == moves::DRAGONDARTS && t.0 != user.0 {
            return Ok((Aim::Any, Why::SmartTarget));
        }
        // a non-Ghost's Curse is at itself: no target is chosen
        if mv == moves::CURSE && t == user {
            return Ok((Aim::At(0), Why::NoTargetChoice));
        }
        if mv == moves::CURSE && t.0 != user.0 {
            return Ok((Aim::Any, Why::CurseAtAlly));
        }
        if t.0 != user.0 && self.redirectors.contains(&t) {
            return Ok((Aim::Any, Why::Redirected));
        }
        // a foe position with no Pokémon able to be hit: a move aimed there goes at a random foe (an aim at a
        // fainted ally is not retargeted)
        let upos = self.pos_of(user);
        // a commanding Tatsugiri cannot be hit
        let empty = |side: usize, pos: usize| match self.battle.alive_at(side, pos) {
            Some(r) => self.battle.sides[side].mons[r as usize].commanding.is_some(),
            None => true,
        };
        let foe = 1 - user.0 as usize;
        if t.0 != user.0 && (0..POSITIONS).any(|p| empty(foe, p)) {
            return Ok((Aim::Any, Why::Retargeted));
        }
        // a move at its own side with the ally's position empty comes back to the user
        if t.0 == user.0 && upos.map_or(false, |up| empty(user.0 as usize, 1 - up as usize)) {
            return Ok((Aim::Any, Why::Retargeted));
        }
        // a target that stood at the other position when the turn began and came back in: Stalwart and Propeller
        // Tail follow it there, so either aim is possible
        let (ts, tp) = (t.0 as usize, tpos as usize);
        if self.ask.mon[ts][tp] != Some(t.1) && (0..POSITIONS).any(|q| q != tp && self.ask.mon[ts][q] == Some(t.1)) {
            return Ok((Aim::Any, Why::Retargeted));
        }
        let loc = if t.0 != user.0 { tpos as i8 + 1 } else { -(tpos as i8) - 1 };
        Ok((Aim::At(loc), Why::Shown))
    }

    /// Commander took hold: a Tatsugiri that had not acted yet this turn went into its ally instead (a chosen
    /// switch of its own is dropped with no line).
    fn commanded(&mut self, m: (u8, u8)) {
        if self.residual {
            return;
        }
        let Some(pos) = self.asked_pos(m) else { return };
        self.ask.label[m.0 as usize][pos] = Some(Label::new(Choice::Any, Why::Commander));
    }

    /// Encore took hold: a Pokémon that has not acted yet this turn runs the encored move in place of its choice.
    fn encored(&mut self, m: (u8, u8)) {
        if self.residual {
            return;
        }
        let Some(pos) = self.asked_pos(m) else { return };
        let side = m.0 as usize;
        let mega = self.ask.mega[side][pos];
        self.ask.label[side][pos] = Some(Label::new(Choice::AnyMove { mega: Some(mega) }, Why::Encored));
    }

    /// A `cant` line: the user's choice, with the move it names at any target, or any move.
    fn cant_choice(&mut self, m: (u8, u8), mv: Option<MoveId>) {
        let Some(pos) = self.asked_pos(m) else { return };
        if self.residual {
            return;
        }
        let side = m.0 as usize;
        let mega = self.ask.mega[side][pos];
        let lab = match mv {
            Some(mv) => Label::new(Choice::Move { mv, aim: if chooses_target(mv.data().target) { Aim::Any } else { Aim::At(0) }, mega }, Why::CantNamesMove),
            None => {
                // recharging: the State fixes it
                Label::new(Choice::AnyMove { mega: Some(mega) }, Why::NotActed)
            }
        };
        self.ask.label[side][pos] = Some(lab);
    }
}

/// Zoroark, Zorua and their Hisuian forms.
pub fn is_illusion_user(sp: SpeciesId) -> bool {
    matches!(root(sp).id(), "zoroark" | "zorua" | "zoroarkhisui" | "zoruahisui") || matches!(sp.id(), "zoroark" | "zorua" | "zoroarkhisui" | "zoruahisui")
}

#[cfg(test)]
mod tests;
