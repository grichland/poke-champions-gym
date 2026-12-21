//! Evidence facts: what the battle log showed about an opposing Pokemon's build without revealing it.
//!
//! The facts are kept in the `Battle` as events arrive, identically in training and in live play, and are
//! tested against each candidate build by `env::worlds::excluded`. There is one `u32` of fact bits per
//! opposing team preview index (`Facts::mons`):
//!
//! - `F_CHOICE_LOCK`: the Pokemon chose two different moves in one stay on the field, so it holds no
//!   Choice item. Only its own `move` rows count: not a called move, not Struggle, not a move a
//!   `cant nopp` row undid, not the release of a charge or the next turn of a locked move. The stay is
//!   read only while its item was never shown and none of these happened in it: a move that calls another
//!   (Copycat, Sleep Talk: the called move's release or next turn is a plain row), a Dancer or Magic
//!   Bounce row of it, Encore, Gastro Acid, an ability change (Trace or Skill Swap may give Klutz),
//!   Transform or Mega Evolution on it, Magic Room up, or our Neutralizing Gas on the field. The engine
//!   binds a Choice lock to the first move used (`choicelock`'s `onStart`) and drops it only when the item
//!   goes, the move is no longer known or a new item starts.
//! - Entry announcements (`ENTRY`, bit `1 << (1 + i)`): an opposing Pokemon came in and the row the engine
//!   writes at that moment for that ability or item (`ability_switch_in`, `ability_start`, `item_start`)
//!   did not come before the next action row, although the condition under which the engine writes it
//!   held (`Needs`). The Pokemon therefore does not have that ability or item. Only rows the game's battle
//!   log carries are used (contracts/LIVE.md, tools/phone/convert.py), so a live `Battle` and a training
//!   `Battle` record the same facts.
//! - Item-effect facts (`facts_items`), in the bits after the entry announcements.
//!
//! Nothing is recorded in these cases:
//! - The log is not clean. Facts seen are pending until the next commit point (a `turn` event or a `turn`
//!   request) and are kept only while the battle has had no gap, unread row or anomaly. From the first one
//!   on, nothing is recorded for the rest of the battle, because an unread row may hide a Magic Room or
//!   Gravity that later turns are read under.
//! - An opposing Pokemon that may have Illusion has not fainted. Rows could then belong to another
//!   Pokemon; a shown ability that its species cannot have does not rule Illusion out.
//! - An entry was a drag, followed a Baton Pass or was a Mega Evolved Pokemon's, or its Pokemon left,
//!   fainted or changed ability before the next action. For abilities also: our Neutralizing Gas was on
//!   the field, or our own ability was unknown.
//! - The `Battle` is the provisional copy made for a `screen_messages` message (`Builder::provisional`).
//!
//! Adding a check takes five steps:
//! 1. Record: add a fact bit and one function here that sets `Facts::pend[slot]` from the events (called
//!    from `after_event` or a `Builder` hook). It must stay silent wherever the engine might not write the
//!    row it reads.
//! 2. Commit: nothing to do. `commit` keeps pending bits only while the battle's log is clean.
//! 3. Test per build: add one block in `env::worlds::fact_excludes` that follows the engine's rules (a
//!    build that explains the observation passes), and a `Checks` switch with its option in
//!    `env::lookahead::Config::check`.
//! 4. Name: add an `Exclusion` kind, inserted before `ItemClause`, with its snake_case name in
//!    `EXCLUSIONS`.
//! 5. Test: recording in `battle/tests/facts.rs`, exclusion in `env/tests/evidence.rs`, and the `bench`
//!    crate's `evidence_gate`.

use crate::event::{Event, ItemWhat, Side, StartEnd};
use crate::state::*;
use cg_engine::sim::data::*;

/// Fact bit: two different moves chosen in one stay, so no Choice item (and no Gorilla Tactics).
pub const F_CHOICE_LOCK: u32 = 1;

/// What an entry announcement row reveals: an ability or a held item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    Ability(AbilityId),
    Item(ItemId),
}

/// The condition under which the engine writes an entry announcement row at switch-in. "Foe" is seen from
/// the announcing Pokemon: a Pokemon on the other side of the field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    /// Always (Pressure, Mold Breaker, Slow Start).
    Always,
    /// A foe is on the field (Intimidate).
    Foe,
    /// A foe that holds an item is on the field (Frisk).
    FoeItem,
    /// A Pokemon of the holder's side has fainted (Supreme Overlord).
    Fainted,
    /// That weather is not already up (the engine's `set_weather` fails on the same weather).
    Weather(Cond),
    /// That terrain is not already up.
    Terrain(Cond),
    /// Neither Gravity nor Magic Room is up (Air Balloon).
    NoRoom,
    /// That terrain is up throughout the entry and neither Gravity nor Magic Room is (a terrain Seed is
    /// used).
    Seed(Cond),
}

/// One entry announcement: an ability or item that announces itself with a log row at switch-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The announcement's name, used in the fact's name (`entry:<name>`).
    pub name: &'static str,
    /// The ability or item whose absence the fact records.
    pub shows: Shows,
    /// When the engine writes the row.
    pub needs: Needs,
}

/// The entry announcements checked, in fact-bit order. Left out are abilities and items whose row the
/// game's battle log is not known to carry (Unnerve's side-named row, Forewarn, Electric and Misty Terrain,
/// Neutralizing Gas, the auras), and those whose row depends on more than the `Battle` holds (Trace,
/// Imposter, Download, Anticipation).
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

/// The fact bit of entry announcement `i` (an index into `ENTRY`).
pub const fn entry_bit(i: usize) -> u32 {
    1 << (1 + i)
}

/// The mask of every entry announcement bit.
pub const ENTRY_MASK: u32 = ((1u32 << ENTRY.len()) - 1) << 1;

/// The number of fact bits in use: the Choice bit, the entry announcements and the item-effect facts.
pub const N_FACTS: usize = 1 + ENTRY.len() + crate::facts_items::NAMES.len();

/// The name of fact bit number `bit`: `choice_lock`, `entry:` and the announcement's name, or an
/// item-effect fact's name (`facts_items::NAMES`). A bit not in use is named `fact<bit>`.
pub fn fact_name(bit: usize) -> String {
    match bit {
        0 => "choice_lock".into(),
        b if b <= ENTRY.len() => format!("entry:{}", ENTRY[b - 1].name),
        b if b < N_FACTS => crate::facts_items::NAMES[b - crate::facts_items::BIT0].into(),
        b => format!("fact{}", b),
    }
}

/// The opposing Pokemon's current stay on the field, followed for the Choice fact.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Stay {
    /// The preview index of the Pokemon on the field, or `None` when no stay is followed.
    pub slot: Option<u8>,
    /// The first move it chose in this stay.
    pub first: Option<MoveId>,
    /// Nothing can be read from this stay any more.
    pub taint: bool,
    /// The pending bits as they were before its last move row (a `cant nopp` row undoes that row).
    pub undo: u32,
}

/// An opposing entry being read: the rows from its `enter` row to the next action row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    /// The preview index of the Pokemon that entered.
    pub slot: u8,
    /// Nothing is read from this entry.
    pub off: bool,
    /// Our Pokemon may still enter in the same batch of switch-ins (the engine's instant switches), so an
    /// `enter` row of ours now is on the field for this entry's handlers. Set when the entry is a lead or a
    /// fainted Pokemon's replacement while ours is fainted or not yet in, when ours is out by its own
    /// Emergency Exit, Wimp Out or Eject Button row, or when this is their instant switch after their own
    /// such row while ours stands (against our pivot move both sides switch, ours possibly after theirs).
    /// It stays set only while nothing but `enter` rows and our withdraw row have come since.
    pub batch: bool,
    /// Our Pokemon is on the field for the entry's handlers.
    pub foe: bool,
    /// Our Pokemon on the field holds an item.
    pub foe_item: bool,
    /// No Neutralizing Gas of ours is on the field, and our ability is known.
    pub no_gas: bool,
    /// The weather up at the entry.
    pub weather: Option<Cond>,
    /// The terrain up at the entry.
    pub terrain: Option<Cond>,
    /// A terrain row has come since the entry.
    pub terrain_rows: bool,
    /// Gravity or Magic Room was up at the entry or has begun since.
    pub room: bool,
    /// Its item had never been shown.
    pub item_unknown: bool,
    /// Its ability had never been shown and it is not Mega Evolved.
    pub ability_open: bool,
    /// A Pokemon of its side has fainted.
    pub fainted: bool,
    /// The announcements shown since the entry, as fact bits.
    pub seen: u32,
}

/// The evidence-fact state of a `Battle`.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Facts {
    /// The facts recorded, per opposing preview index.
    pub mons: [u32; 6],
    /// The facts seen since the last commit point, per opposing preview index.
    pub pend: [u32; 6],
    /// The stay followed for the Choice fact.
    pub stay: Stay,
    /// The entry window being read, if any.
    pub win: Option<Window>,
    /// The state of the item-effect checks (`facts_items`).
    pub items: crate::facts_items::ItemFacts,
}

/// Whether an opposing Pokemon that has not fainted may have Illusion: its species can and no other
/// ability of its species was shown (a preview entry that was not read may be one). While this holds, no
/// row can be attributed with certainty and nothing is read.
fn illusion_possible(b: &Battle) -> bool {
    b.sides[1].team.iter().any(|m| !m.fainted && crate::speed::may_be_illusion(m))
}

/// Whether fact recording is suspended: the log has a gap or an Illusion is possible.
pub(crate) fn quiet(b: &Battle) -> bool {
    b.incomplete || illusion_possible(b)
}

/// Our Pokemon on the field: (present, holds an item, its ability known and not Neutralizing Gas). With
/// none on the field the result is (false, false, true).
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

/// Whether Magic Room or Gravity is up.
fn room_up(b: &Battle) -> bool {
    b.field.rooms[R_MAGICROOM].is_some() || b.field.rooms[R_GRAVITY].is_some()
}

/// Records that a Pokemon entered (called from `Builder::enter`); only an opposing entry has an effect. It
/// starts a new stay and opens the entry window. `forced`: it was dragged in. `passed`: it came in by
/// Baton Pass. `after_faint`: it is a lead or replaces a fainted Pokemon. `exit_row`: it replaces one taken
/// out by its own Emergency Exit, Wimp Out, Eject Button or Eject Pack row (an instant switch).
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
    // Ours is taken out and has not fainted. Only its own Emergency Exit, Wimp Out or Eject Button row does
    // that before its replacement's `enter` row (a withdraw row comes right before that one). Both sides'
    // instant switches come before any switch-in handler (the engine's `run_switch` takes them as one
    // batch), so ours, still to come, is on the field for this entry's handlers.
    let own_leaving = own.slot.map_or(false, |s| own.out && !b.sides[0].team[s as usize].fainted);
    // Their instant switch after their own such row while ours stands. Ours switches in the same batch when
    // its pivot move set that row off: both instant switches are queued at once, the faster first, so our
    // pivot's withdraw and `enter` rows can follow this entry. Nothing else of ours can enter right after
    // it: a chosen switch comes before any move, and a faint or a residual departure brings rows of its
    // own first.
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

/// Records a `move` row (called from `Builder::mv`); only a row of the opposing Pokemon whose stay is
/// followed has an effect. `called`: a move called it (Sleep Talk). `by_ability`: an ability made it
/// (Dancer, Magic Bounce). `cont`: it is the release of a charge or the next turn of a locked move.
pub fn on_move(b: &mut Battle, w: Who, mv: MoveId, called: bool, by_ability: bool, cont: bool) {
    if w.side != Side::Opp || b.facts.stay.slot != Some(w.slot) {
        return;
    }
    let slot = w.slot as usize;
    b.facts.stay.undo = b.facts.pend[slot];
    // It did not choose this move. The stay is tainted for good, because a called move's release or next
    // turn comes as a plain row.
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

/// Records that a `cant nopp` row undid the opposing move row before it: the pending bits go back to
/// what they were before that row, and the stay is no longer read.
pub fn undo_move(b: &mut Battle, w: Who) {
    if w.side == Side::Opp && b.facts.stay.slot == Some(w.slot) {
        b.facts.pend[w.slot as usize] = b.facts.stay.undo;
        b.facts.stay.taint = true;
    }
}

/// Whether a named Pokemon is on the opposing side.
fn is_opp(m: &crate::event::Mon) -> bool {
    m.side == Side::Opp
}

/// Updates the facts after the `Builder` applied event `e`: the stay, the entry window, the item-effect
/// and damage facts, and a commit at a `turn` event.
pub fn after_event(b: &mut Battle, e: &Event) {
    if b.facts.stay.slot.is_some() {
        let taint = match e {
            // An ability changed on the field (Trace, Skill Swap) may now be Klutz.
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

/// Commits at a `turn` request: every row before it has been read.
pub fn at_turn_request(b: &mut Battle) {
    commit(b);
}

/// The fact bits of the entry announcements that satisfy `f`.
fn bits_of(f: impl Fn(&Entry) -> bool) -> u32 {
    ENTRY.iter().enumerate().filter(|(_, x)| f(x)).fold(0, |m, (i, _)| m | entry_bit(i))
}

/// Applies event `e` to the open entry window: an action row closes it, other rows update what the entry's
/// handlers saw and which announcements came.
fn window_event(b: &mut Battle, e: &Event) {
    let Some(mut w) = b.facts.win else { return };
    let mine = |m: &crate::event::Mon| is_opp(m) && b.sides[1].team[w.slot as usize].species.map_or(false, |sp| sp.id() == m.mon);
    match e {
        Event::Move { .. } | Event::Prepare { .. } | Event::Cant { .. } | Event::Turn { .. } | Event::End { .. } => {
            close(b);
            return;
        }
        // The Pokemon read left or fainted before its next action.
        Event::Withdraw { who, .. } if is_opp(who) => w.off = true,
        Event::Faint { who } if is_opp(who) => w.off = true,
        Event::AbilityChange { who, .. } | Event::Transform { who, .. } | Event::Mega { who, .. } | Event::Form { who, .. } if is_opp(who) => w.off = true,
        Event::VolatileEnd { effect, .. } if effect == "illusion" => w.off = true,
        // Ours entering in the same batch is on the field for the handlers. Its ability counts either way.
        Event::Enter { who, .. } if !is_opp(who) => {
            let (foe, item, gas_free) = ours(b);
            if w.batch {
                w.foe = foe;
                w.foe_item = item;
            }
            w.no_gas &= gas_free;
        }
        Event::Enter { .. } => {}
        // Ours is withdrawn in the batch (our pivot after their instant switch): our replacement, still to
        // come in the same batch, is the one the handlers see.
        Event::Withdraw { .. } if w.batch => {
            w.foe = false;
            w.foe_item = false;
        }
        // Ours is gone: the handlers may have run without it.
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

/// Closes the entry window: every announcement that would have come and did not becomes a pending fact.
fn close(b: &mut Battle) {
    let Some(w) = b.facts.win.take() else { return };
    if w.off || quiet(b) {
        return;
    }
    // An ability shown since the entry already rules the other abilities out, so no ability fact is added.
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
            // The item must still be held: one used up in the same batch (a Seed) may have gone before
            // Frisk acted.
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

/// A commit point. The entry window closes, and pending facts are recorded if the battle has had no gap,
/// unread row or anomaly at all; otherwise they are dropped. An unread row may hide field state (Magic
/// Room, Gravity) that later turns are read under, so one unclean turn ends recording for the rest of the
/// battle.
fn commit(b: &mut Battle) {
    close(b);
    // A live `Session`'s notes (a `screen_offer` disagreement, which concerns only our own offered moves)
    // are not anomalies and do not count.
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
