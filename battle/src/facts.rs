//! Evidence facts: what the log showed about an opposing Pokemon's build without revealing it, kept in the
//! Battle as events arrive (the same in training and live) and tested per candidate build by
//! `env::worlds::excluded`. One `u32` of fact bits per preview index (`Facts::mons`):
//!
//! - `F_CHOICE_LOCK`: two different moves chosen in one stay (its own `move` rows: not a called move, not
//!   Struggle, not one a `cant nopp` row undid, not a charge's release or a locked move's next turn) while
//!   its item was never shown, with no calling move (Copycat, Sleep Talk: its called move's release or next
//!   turn is a plain row), Dancer or Magic Bounce row of it, Encore, Gastro Acid, an ability change (Trace
//!   or Skill Swap to Klutz), Transform or Mega Evolution on it, Magic Room up or our Neutralizing Gas on
//!   the field in that stay. The engine binds a Choice lock to the first move used (choicelock's
//!   onStart) and drops it only when the item goes, the move is no longer known or a new item starts.
//! - Entry announcements (`ENTRY`, bit `1 << (1 + i)`): an opposing Pokemon came in and the row the
//!   engine writes at that moment for that ability or item (`ability_switch_in`, `ability_start`,
//!   `item_start`) did not come before the next action row, while the condition under which it writes
//!   it held (`Needs`). Only rows the phone's log carries are used (contracts/LIVE.md, tools/phone/convert.py),
//!   so a live Battle and a training Battle record the same facts.
//!
//! Where nothing is recorded:
//! - a log that is not clean: facts seen are pending until the next commit point (a `turn` event, a `turn`
//!   request) and are kept only while the battle has had no gap, unread row or anomaly; from the first one
//!   on nothing is recorded for the rest of the battle (an unread row may hide a Magic Room or Gravity
//!   that later turns are read under);
//! - while an opposing Pokemon that may have Illusion has not fainted (rows would be another's; an ability
//!   its species cannot have does not rule it out);
//! - an entry that was a drag, a Baton Pass, a Mega Evolved Pokemon's, one whose Pokemon left, fainted or
//!   changed ability before the next action, or (abilities) under our Neutralizing Gas or an unknown ability;
//! - the provisional copy of a `screen_messages` (`Builder::provisional`).
//!
//! Adding a check, in five steps:
//! 1. Record: a fact bit and one function here that sets `Facts::pend[slot]` from the events (called from
//!    `after_event` or a `Builder` hook), silent wherever the engine might not write what it reads.
//! 2. Commit: nothing to do; `commit` keeps pending bits only while the battle's log is clean.
//! 3. Test per build: one block in `env::worlds::fact_excludes` (the engine's rules: a build that explains
//!    the observation passes) and a `Checks` switch with its option in `env::lookahead::Config::check`.
//! 4. Name: a new `Exclusion` kind, inserted before `ItemClause`, with its `EXCLUSIONS` name (snake_case).
//! 5. Test: recording in `battle/tests/facts.rs`, exclusion in `env/tests/evidence.rs`; gate with `bench`'s
//!    `evidence_gate`.

use crate::event::{Event, ItemWhat, Side, StartEnd};
use crate::state::*;
use cg_engine::sim::data::*;

/// Two different moves chosen in one stay: no Choice item (and not Gorilla Tactics).
pub const F_CHOICE_LOCK: u32 = 1;

/// What an entry row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    Ability(AbilityId),
    Item(ItemId),
}

/// When the engine writes the row at switch-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    /// always (Pressure, Mold Breaker, Slow Start)
    Always,
    /// an opposing Pokemon on the field (Intimidate)
    Foe,
    /// an opposing Pokemon on the field holding an item (Frisk)
    FoeItem,
    /// one of the holder's side has fainted (Supreme Overlord)
    Fainted,
    /// that weather not already up (`set_weather` fails on the same weather)
    Weather(Cond),
    /// that terrain not already up
    Terrain(Cond),
    /// no Gravity or Magic Room (Air Balloon)
    NoRoom,
    /// that terrain up through the entry, no Magic Room (a terrain Seed is used)
    Seed(Cond),
}

/// One entry announcement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: &'static str,
    pub shows: Shows,
    pub needs: Needs,
}

/// The entry announcements checked, in fact-bit order. Left out: abilities and items whose row the phone's
/// log has not been seen to carry (Unnerve's side-named row, Forewarn, Electric and Misty Terrain, Neutralizing
/// Gas, the auras), and those whose row depends on more than the Battle holds (Trace, Imposter, Download,
/// Anticipation).
pub const ENTRY: [Entry; 15] = [
    Entry { name: "intimidate", shows: Shows::Ability(abilities::INTIMIDATE), needs: Needs::Foe },
    Entry { name: "pressure", shows: Shows::Ability(abilities::PRESSURE), needs: Needs::Always },
    Entry { name: "moldbreaker", shows: Shows::Ability(abilities::MOLDBREAKER), needs: Needs::Always },
    Entry { name: "slowstart", shows: Shows::Ability(abilities::SLOWSTART), needs: Needs::Always },
    Entry { name: "supremeoverlord", shows: Shows::Ability(abilities::SUPREMEOVERLORD), needs: Needs::Fainted },
    Entry { name: "frisk", shows: Shows::Ability(abilities::FRISK), needs: Needs::FoeItem },
    Entry { name: "sandstream", shows: Shows::Ability(abilities::SANDSTREAM), needs: Needs::Weather(conds::SANDSTORM) },
    Entry { name: "drizzle", shows: Shows::Ability(abilities::DRIZZLE), needs: Needs::Weather(conds::RAINDANCE) },
    Entry { name: "drought", shows: Shows::Ability(abilities::DROUGHT), needs: Needs::Weather(conds::SUNNYDAY) },
    Entry { name: "snowwarning", shows: Shows::Ability(abilities::SNOWWARNING), needs: Needs::Weather(conds::SNOWSCAPE) },
    Entry { name: "grassysurge", shows: Shows::Ability(abilities::GRASSYSURGE), needs: Needs::Terrain(conds::GRASSYTERRAIN) },
    Entry { name: "psychicsurge", shows: Shows::Ability(abilities::PSYCHICSURGE), needs: Needs::Terrain(conds::PSYCHICTERRAIN) },
    Entry { name: "airballoon", shows: Shows::Item(items::AIRBALLOON), needs: Needs::NoRoom },
    Entry { name: "psychicseed", shows: Shows::Item(items::PSYCHICSEED), needs: Needs::Seed(conds::PSYCHICTERRAIN) },
    Entry { name: "grassyseed", shows: Shows::Item(items::GRASSYSEED), needs: Needs::Seed(conds::GRASSYTERRAIN) },
];

/// The bit of entry announcement `i`.
pub const fn entry_bit(i: usize) -> u32 {
    1 << (1 + i)
}

/// Every entry bit.
pub const ENTRY_MASK: u32 = ((1u32 << ENTRY.len()) - 1) << 1;

/// Number of fact bits.
pub const N_FACTS: usize = 1 + ENTRY.len() + crate::facts_items::NAMES.len();

/// A fact bit's name: `choice_lock`, or `entry:` and the announcement.
pub fn fact_name(bit: usize) -> String {
    match bit {
        0 => "choice_lock".into(),
        b if b <= ENTRY.len() => format!("entry:{}", ENTRY[b - 1].name),
        b if b < N_FACTS => crate::facts_items::NAMES[b - crate::facts_items::BIT0].into(),
        b => format!("fact{}", b),
    }
}

/// The opposing stay followed for the Choice fact.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Stay {
    pub slot: Option<u8>,
    /// the first move chosen in it
    pub first: Option<MoveId>,
    /// nothing can be read from it any more
    pub taint: bool,
    /// the pending bits before its last move row (a `cant nopp` undoes that row)
    pub undo: u32,
}

/// An opposing entry being read: from its `enter` row to the next action row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub slot: u8,
    /// nothing is read from it
    pub off: bool,
    /// a lead or a fainted Pokemon's replacement while ours is fainted or not yet in, any entry while ours
    /// is out by its own Emergency Exit, Wimp Out or Eject Button row, or their instant switch after their own
    /// such row while ours stands (against our pivot move both sides switch, ours possibly after theirs), and
    /// only `enter` rows and our withdraw row since: an `enter` of ours now is in the same batch of switch-ins
    /// (the engine's instant switches)
    pub batch: bool,
    /// our Pokemon on the field for its handlers
    pub foe: bool,
    /// our Pokemon on the field holds an item
    pub foe_item: bool,
    /// no Neutralizing Gas of ours on the field, and our ability known
    pub no_gas: bool,
    pub weather: Option<Cond>,
    pub terrain: Option<Cond>,
    /// a terrain row came since it
    pub terrain_rows: bool,
    /// Gravity or Magic Room up, or begun since it
    pub room: bool,
    /// its item never shown
    pub item_unknown: bool,
    /// its ability never shown, not a Mega
    pub ability_open: bool,
    /// one of their side has fainted
    pub fainted: bool,
    /// announcements shown since it (fact bits)
    pub seen: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Facts {
    /// per opposing preview index: facts recorded
    pub mons: [u32; 6],
    /// facts seen since the last commit point
    pub pend: [u32; 6],
    pub stay: Stay,
    pub win: Option<Window>,
    /// the item-effect checks' state (`facts_items`)
    pub items: crate::facts_items::ItemFacts,
}

/// An opposing Pokemon that may have Illusion (its species can, it has not fainted, no other ability shown;
/// an unread preview entry may be one) leaves nothing that can be read.
fn illusion_possible(b: &Battle) -> bool {
    b.sides[1].team.iter().any(|m| !m.fainted && crate::speed::may_be_illusion(m))
}

pub(crate) fn quiet(b: &Battle) -> bool {
    b.incomplete || illusion_possible(b)
}

/// Our Pokemon on the field: (present, holds an item, its ability known and not Neutralizing Gas).
fn ours(b: &Battle) -> (bool, bool, bool) {
    match b.active(Side::Own) {
        Some(w) => {
            let m = b.mon(w);
            let item = matches!(m.item, ItemState::Held(i) if !i.is_none());
            (true, item, m.ability.map_or(false, |a| a != abilities::NEUTRALIZINGGAS))
        }
        None => (false, false, true),
    }
}

fn room_up(b: &Battle) -> bool {
    b.field.rooms[R_MAGICROOM].is_some() || b.field.rooms[R_GRAVITY].is_some()
}

/// An opposing Pokemon entered (`Builder::enter`): a new stay, and its entry window. `after_faint`: it is a
/// lead or replaces a fainted Pokemon. `exit_row`: it replaces one taken out by its own Emergency Exit, Wimp
/// Out, Eject Button or Eject Pack row (an instant switch).
pub fn on_enter(b: &mut Battle, w: Who, forced: bool, passed: bool, after_faint: bool, exit_row: bool) {
    if w.side != Side::Opp {
        return;
    }
    b.facts.win = None;
    b.facts.stay = Stay { slot: Some(w.slot), ..Stay::default() };
    let m = b.mon(w);
    let (foe, foe_item, no_gas) = ours(b);
    let fainted = b.sides[1].team.iter().any(|x| x.fainted);
    let own = &b.sides[0].active;
    let own_down = own.slot.map_or(true, |s| own.out && b.sides[0].team[s as usize].fainted);
    // ours taken out and not fainted: only its own Emergency Exit, Wimp Out or Eject Button row does that
    // before its replacement's `enter` (a withdraw row comes right before it). Both sides' instant switches
    // come before any switch-in handler (the engine's `run_switch` takes them as one batch), so ours, still to
    // come, is on the field for this one's handlers
    let own_leaving = own.slot.map_or(false, |s| own.out && !b.sides[0].team[s as usize].fainted);
    // their instant switch after their own such row while ours stands: ours switches in the same batch when
    // its pivot move set that row off (both instant switches are queued at once, the faster first, so our
    // pivot's withdraw and `enter` can follow this one). Nothing else of ours can enter right after it: a
    // chosen switch comes before any move, and a faint or a residual departure brings rows of its own first
    let own_standing = own.slot.map_or(false, |_| !own.out);
    let their_exit = exit_row && own_standing;
    let off = forced || passed || m.mega || quiet(b);
    b.facts.win = Some(Window {
        slot: w.slot,
        off,
        batch: (after_faint && own_down) || own_leaving || their_exit,
        foe,
        foe_item,
        no_gas,
        weather: b.field.weather.map(|t| t.cond),
        terrain: b.field.terrain.map(|t| t.cond),
        terrain_rows: false,
        room: room_up(b),
        item_unknown: m.item == ItemState::Unknown,
        ability_open: m.base_ability.is_none() && m.ability.is_none() && !m.mega,
        fainted,
        seen: 0,
    });
}

/// An opposing `move` row (`Builder::mv`): `called` by a move (Sleep Talk), or `by_ability` (Dancer, Magic
/// Bounce); `cont`: the release of its charge or the next turn of its locked move.
pub fn on_move(b: &mut Battle, w: Who, mv: MoveId, called: bool, by_ability: bool, cont: bool) {
    if w.side != Side::Opp || b.facts.stay.slot != Some(w.slot) {
        return;
    }
    let slot = w.slot as usize;
    b.facts.stay.undo = b.facts.pend[slot];
    // a move it did not choose; and a called move's release or next turn comes as a plain row
    if by_ability || called {
        b.facts.stay.taint = true;
        return;
    }
    if cont || mv == moves::STRUGGLE {
        return;
    }
    if crate::builder::calls_moves(mv) {
        b.facts.stay.taint = true;
    }
    let gas = !ours(b).2;
    if b.mon(w).item != ItemState::Unknown || b.field.rooms[R_MAGICROOM].is_some() || gas || quiet(b) {
        b.facts.stay.taint = true;
        return;
    }
    let s = &mut b.facts.stay;
    match s.first {
        None => s.first = Some(mv),
        Some(f) if f != mv && !s.taint => b.facts.pend[slot] |= F_CHOICE_LOCK,
        _ => {}
    }
}

/// A `cant nopp` row undid the opposing move row before it.
pub fn undo_move(b: &mut Battle, w: Who) {
    if w.side == Side::Opp && b.facts.stay.slot == Some(w.slot) {
        b.facts.pend[w.slot as usize] = b.facts.stay.undo;
        b.facts.stay.taint = true;
    }
}

fn is_opp(m: &crate::event::Mon) -> bool {
    m.side == Side::Opp
}

/// After the Builder applied `e`.
pub fn after_event(b: &mut Battle, e: &Event) {
    if b.facts.stay.slot.is_some() {
        let taint = match e {
            // an ability changed on the field (Trace, Skill Swap) may be Klutz
            Event::Mega { who, .. } | Event::MegaStone { who, .. } | Event::Transform { who, .. } | Event::AbilityChange { who, .. } => is_opp(who),
            Event::Volatile { who, effect, .. } => is_opp(who) && matches!(effect.as_str(), "encore" | "gastroacid"),
            Event::VolatileEnd { effect, .. } => effect == "illusion",
            Event::Field { effect, what: StartEnd::Start } => effect == "magicroom",
            _ => false,
        };
        if taint {
            b.facts.stay.taint = true;
        }
        if matches!(e, Event::Withdraw { who, .. } | Event::Faint { who } if is_opp(who)) {
            b.facts.stay = Stay::default();
        }
    }
    if b.facts.win.is_some() {
        window_event(b, e);
    }
    crate::facts_items::after_event(b, e);
    crate::facts_damage::after_event(b, e);
    if matches!(e, Event::Turn { .. }) {
        commit(b);
    }
}

/// A `turn` request: the rows before it are read.
pub fn at_turn_request(b: &mut Battle) {
    commit(b);
}

fn bits_of(f: impl Fn(&Entry) -> bool) -> u32 {
    ENTRY.iter().enumerate().filter(|(_, x)| f(x)).fold(0, |m, (i, _)| m | entry_bit(i))
}

fn window_event(b: &mut Battle, e: &Event) {
    let Some(mut w) = b.facts.win else { return };
    let mine = |m: &crate::event::Mon| is_opp(m) && b.sides[1].team[w.slot as usize].species.map_or(false, |sp| sp.id() == m.mon);
    match e {
        Event::Move { .. } | Event::Prepare { .. } | Event::Cant { .. } | Event::Turn { .. } | Event::End { .. } => {
            close(b);
            return;
        }
        // a second opposing entry or a withdrawal: the one read left before its next action
        Event::Withdraw { who, .. } if is_opp(who) => w.off = true,
        Event::Faint { who } if is_opp(who) => w.off = true,
        Event::AbilityChange { who, .. } | Event::Transform { who, .. } | Event::Mega { who, .. } | Event::Form { who, .. } if is_opp(who) => w.off = true,
        Event::VolatileEnd { effect, .. } if effect == "illusion" => w.off = true,
        // ours entering in the same batch is on the field for the handlers; its ability counts either way
        Event::Enter { who, .. } if !is_opp(who) => {
            let (foe, item, gas_free) = ours(b);
            if w.batch {
                w.foe = foe;
                w.foe_item = item;
            }
            w.no_gas &= gas_free;
        }
        Event::Enter { .. } => {}
        // ours withdrawn in the batch (our pivot after their instant switch): our replacement, still to come in
        // the same batch, is the one the handlers see
        Event::Withdraw { .. } if w.batch => {
            w.foe = false;
            w.foe_item = false;
        }
        // ours gone: the handlers may have run without it
        Event::Faint { .. } | Event::Withdraw { .. } => {
            w.foe = false;
            w.batch = false;
        }
        Event::Ability { who, ability } if mine(who) => {
            if let Some(a) = AbilityId::from_id(ability) {
                w.seen |= bits_of(|x| x.shows == Shows::Ability(a));
            }
            w.batch = false;
        }
        Event::Weather { weather, what: StartEnd::Start } => {
            let c = Cond::from_id(match weather.as_str() {
                "rain" => "raindance",
                "sun" => "sunnyday",
                "snow" => "snowscape",
                "sand" => "sandstorm",
                x => x,
            });
            if let Some(c) = c {
                w.seen |= bits_of(|x| x.needs == Needs::Weather(c));
            }
            w.batch = false;
        }
        Event::Field { effect, what } => {
            if let Some(c) = Cond::from_id(effect) {
                if c.data().kind & ckind::TERRAIN != 0 {
                    w.terrain_rows = true;
                    if *what == StartEnd::Start {
                        w.seen |= bits_of(|x| x.needs == Needs::Terrain(c));
                    }
                } else if (c == conds::GRAVITY || c == conds::MAGICROOM) && *what == StartEnd::Start {
                    w.room = true;
                }
            }
            w.batch = false;
        }
        Event::Item { who, item, what, of } => {
            if who.as_ref().map_or(false, |m| mine(m)) {
                if let Some(i) = ItemId::from_id(item) {
                    w.seen |= bits_of(|x| x.shows == Shows::Item(i));
                }
            }
            if *what == ItemWhat::Found && of.as_ref().map_or(false, |m| mine(m)) {
                w.seen |= bits_of(|x| x.shows == Shows::Ability(abilities::FRISK));
            }
            w.batch = false;
        }
        _ => w.batch = false,
    }
    b.facts.win = Some(w);
}

/// The entry window ends: the announcements that would have come and did not are pending facts.
fn close(b: &mut Battle) {
    let Some(w) = b.facts.win.take() else { return };
    if w.off || quiet(b) {
        return;
    }
    // an ability shown since tells the rest
    let m = &b.sides[1].team[w.slot as usize];
    let ability_open = w.ability_open && m.base_ability.is_none() && m.ability.is_none();
    let mut bits = 0;
    for (i, x) in ENTRY.iter().enumerate() {
        let open = match x.shows {
            Shows::Ability(_) => ability_open && w.no_gas,
            Shows::Item(_) => w.item_unknown,
        };
        let need = match x.needs {
            Needs::Always => true,
            Needs::Foe => w.foe,
            // and still held: one used up in the same batch (a Seed) may have gone before Frisk acted
            Needs::FoeItem => w.foe && w.foe_item && ours(b).1,
            Needs::Fainted => w.fainted,
            Needs::Weather(c) => w.weather != Some(c),
            Needs::Terrain(c) => w.terrain != Some(c),
            Needs::NoRoom => !w.room,
            Needs::Seed(c) => w.terrain == Some(c) && !w.terrain_rows && !w.room,
        };
        if open && need && w.seen & entry_bit(i) == 0 {
            bits |= entry_bit(i);
        }
    }
    b.facts.pend[w.slot as usize] |= bits;
}

/// A commit point: the window closes; pending facts are recorded while the battle has had no gap, unread
/// row or anomaly at all, else dropped. An unread row may hide field state (Magic Room, Gravity) that later
/// turns are read under, so one dirty turn ends recording for the rest of the battle.
fn commit(b: &mut Battle) {
    close(b);
    // a live Session's notes (a `screen_offer` disagreement, about our own offered moves only) are not
    // anomalies and do not count
    let clean = b.gaps == 0 && b.unread == 0 && b.anomalies == 0 && !b.incomplete;
    crate::facts_damage::commit(b, clean);
    let f = &mut b.facts;
    if clean {
        for i in 0..6 {
            f.mons[i] |= f.pend[i];
        }
    } else {
        f.stay.taint = true;
    }
    f.pend = [0; 6];
}
