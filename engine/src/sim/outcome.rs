//! The outcome source: every random event of a battle passes through one `Outcomes` value, keyed by the rig
//! contract's event keys (tools/rig/CONTRACT.md section 5; "contract" below means that file). Each call
//! states its alternatives and their probabilities, so a source may draw, force, enumerate or record
//! them. Calls are made only for events with more than one possible outcome, as the contract reports
//! them.
//!
//! Sources: `Seeded` (own PRNG), `Forced` (a tape of contract events), `Recording` (wraps another and keeps
//! the events with their probabilities). The resolver takes the source as a generic parameter. "The
//! oracle" below is the rig's reference side, Showdown run in-process (`tools/showdown-oracle`), whose
//! reported events the tapes hold.

use super::data::{AbilityId, Cond, ItemId, MoveId};

/// The kind of a random event (the contract's `key`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// A speed tie.
    SpeedTie,
    /// An accuracy check.
    Accuracy,
    /// A critical-hit check.
    Crit,
    /// The damage roll.
    Roll,
    /// The number of hits of a multi-hit move.
    Hits,
    /// A secondary effect's chance.
    Secondary,
    /// Full paralysis.
    FullPara,
    /// Thawing out.
    Thaw,
    /// Sleep duration.
    SleepTurns,
    /// Confusion duration.
    ConfusionTurns,
    /// The confusion self-hit.
    ConfusionHit,
    /// Duration of a locking move (Outrage, Thrash).
    LockTurns,
    /// Duration of a partial trap (Wrap, Fire Spin).
    TrapTurns,
    /// A repeated protecting move's success.
    Protect,
    /// Any other chance trigger of an ability, item or move (Static, Quick Claw, Shed Skin, ...).
    Proc,
    /// Any other random choice (Roar's switch-in, Dire Claw's status, ...).
    Pick,
    /// a draw the oracle reports unclassified: here only the shuffle of three or more tied handlers
    Raw,
    /// doubles: tied entries put in a new order (`PRNG.shuffle`)
    Shuffle,
    /// doubles: an action inserted among actions it ties with
    Insert,
    /// doubles: a random target
    Target,
}

/// The contract's names of the keys, in [`Key`] order.
pub const KEY_NAMES: [&str; 20] = [
    "speedtie",
    "accuracy",
    "crit",
    "roll",
    "hits",
    "secondary",
    "fullpara",
    "thaw",
    "sleepturns",
    "confusionturns",
    "confusionhit",
    "lockturns",
    "trapturns",
    "protect",
    "proc",
    "pick",
    "raw",
    "shuffle",
    "insert",
    "target",
];

impl Key {
    /// Its contract name.
    pub fn name(self) -> &'static str {
        KEY_NAMES[self as usize]
    }
    /// The key with contract name `s`.
    pub fn from_name(s: &str) -> Option<Key> {
        KEY_NAMES.iter().position(|k| *k == s).map(|i| ALL_KEYS[i])
    }
}

const ALL_KEYS: [Key; 20] = [
    Key::SpeedTie,
    Key::Accuracy,
    Key::Crit,
    Key::Roll,
    Key::Hits,
    Key::Secondary,
    Key::FullPara,
    Key::Thaw,
    Key::SleepTurns,
    Key::ConfusionTurns,
    Key::ConfusionHit,
    Key::LockTurns,
    Key::TrapTurns,
    Key::Protect,
    Key::Proc,
    Key::Pick,
    Key::Raw,
    Key::Shuffle,
    Key::Insert,
    Key::Target,
];

/// The effect an event belongs to (the contract's `effect` field).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectRef {
    /// A move.
    Move(MoveId),
    /// An ability.
    Ability(AbilityId),
    /// An item.
    Item(ItemId),
    /// A condition.
    Cond(Cond),
}

impl EffectRef {
    /// Its Showdown id.
    pub fn id(self) -> &'static str {
        match self {
            EffectRef::Move(m) => m.id(),
            EffectRef::Ability(a) => a.id(),
            EffectRef::Item(i) => i.id(),
            EffectRef::Cond(c) => c.id(),
        }
    }
}

/// The `effect` field of an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Effect {
    /// No effect field.
    None,
    /// a tie between two Pokémon in an ordered list (`speedtie` with effect "pokemon")
    Pokemon,
    /// an action inserted among equals (`speedtie` with effect "insert")
    Insert,
    /// a drag with no move running (a Red Card used by a residual hit): Showdown's "dragin"
    DragIn,
    /// a tie between two handlers: Showdown's "a+b" (ids sorted)
    Pair(EffectRef, EffectRef),
    /// One effect's own draw.
    One(EffectRef),
}

/// `index` of a `secondary` event: a position in the move's list, or the move's own `self` effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SecIndex {
    /// The secondary at this position.
    At(u8),
    /// The move's `self` effect.
    SelfEffect,
}

/// Where an event happens: everything but its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Site {
    /// The event's key.
    pub key: Key,
    /// 0 = p1, 1 = p2, None = null
    pub side: Option<u8>,
    /// The move the event belongs to.
    pub mv: Option<MoveId>,
    /// the `move` field when it is not a move of the tables (the confusion self-hit's "confusion")
    pub mv_name: Option<&'static str>,
    /// a raw shuffle draw's range (`args` of the oracle's raw event)
    pub args: Option<(i32, i32)>,
    /// The hit number of a multi-hit move (1 for the first).
    pub hit: Option<u8>,
    /// Which secondary effect.
    pub index: Option<SecIndex>,
    /// The effect field.
    pub effect: Effect,
    /// doubles: the brought slot of the Pokémon the event belongs to
    pub slot: Option<u8>,
    /// doubles: the target (side, slot) of a per-target draw
    pub target: Option<(u8, u8)>,
}

impl Site {
    /// A site with only a key and a side.
    pub fn new(key: Key, side: Option<u8>) -> Site {
        Site { key, side, mv: None, mv_name: None, args: None, hit: None, index: None, effect: Effect::None, slot: None, target: None }
    }
    /// A site of a move's hit.
    pub fn of_move(key: Key, side: u8, mv: MoveId, hit: u8) -> Site {
        Site { mv: Some(mv), hit: Some(hit), ..Site::new(key, Some(side)) }
    }
}

/// A Pokémon id in doubles events: "p1:0".
pub fn mon_id(side: u8, slot: u8) -> String {
    format!("{}:{}", side_name(Some(side)), slot)
}

/// The value an event took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    /// A chance's result.
    Bool(bool),
    /// A number drawn.
    Int(i32),
    /// a side id (speed ties)
    Side(u8),
    /// the effect that goes first (a tie between two handlers of one side)
    Effect(EffectRef),
    /// a named choice (a stat, a status, a move id)
    Str(&'static str),
    /// a Pokémon (side, slot): a random target
    Mon(u8, u8),
    /// a shuffle: the order is in the event's `extra`
    Order,
}

/// What a shuffle or an insert names: the tied entries before and after.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct EventExtra {
    /// What was ordered (the contract's `what`).
    pub what: &'static str,
    /// The tied entries before.
    pub items: Vec<String>,
    /// The entries after.
    pub order: Vec<String>,
    /// The raw draws that gave the order.
    pub draws: Vec<i32>,
}

/// One recorded event: its site, value and probability.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Where it happened.
    pub site: Site,
    /// The value taken.
    pub value: Value,
    /// The value's probability.
    pub p: f64,
    /// The order of a shuffle or an insert.
    pub extra: Option<Box<EventExtra>>,
}

/// The one door for randomness. Implementations decide each event; `Forced` may fail, which it records
/// (see `error`) while still answering, so the resolver needs no error paths.
pub trait Outcomes {
    /// Showdown's randomChance(num, den), called only when 0 < num < den. True with probability num/den.
    fn chance(&mut self, site: &Site, num: u32, den: u32) -> bool;
    /// A uniform integer in lo..hi (hi exclusive, hi - lo >= 2).
    fn range(&mut self, site: &Site, lo: i32, hi: i32) -> i32;
    /// One of `values`, each entry equally likely (repeats weight a value). Returns the chosen value.
    fn sample(&mut self, site: &Site, values: &[i32]) -> i32;
    /// A tie between sides `a` and `b`, each first with probability 1/2. Returns the side that goes first.
    fn tie(&mut self, site: &Site, a: u8, b: u8) -> u8;
    /// A tie between two handlers of one side: true when `a` goes first (probability 1/2).
    fn tie_effects(&mut self, site: &Site, a: EffectRef, b: EffectRef) -> bool;
    /// One of `values` (named), each equally likely. Returns its index.
    fn sample_str(&mut self, site: &Site, values: &[&'static str]) -> usize;
    /// The first tape error, if this source can fail.
    fn error(&self) -> Option<&str> {
        None
    }
    /// PRNG.shuffle of `items` (n >= 2 tied entries, labelled as the contract names them). Returns the new
    /// order as indices into `items`. Draw k is in k..n and swaps entries k and draw k.
    fn shuffle(&mut self, site: &Site, _what: &'static str, items: &[String]) -> Vec<usize> {
        let n = items.len();
        let mut v: Vec<usize> = (0..n).collect();
        for k in 0..n.saturating_sub(1) {
            let r = self.range(site, k as i32, n as i32) as usize;
            v.swap(k, r);
        }
        v
    }
    /// queue.insertChoice among `among` tied actions: how many of them it goes after (0..=n).
    fn insert(&mut self, site: &Site, _item: &str, among: &[String]) -> usize {
        self.range(site, 0, among.len() as i32 + 1) as usize
    }
    /// A random target among `cands` (two or more): its index.
    fn target(&mut self, site: &Site, cands: &[(u8, u8)]) -> usize {
        self.range(site, 0, cands.len() as i32) as usize
    }
}

// --------------------------------------------------------------------------------------------- seeded

/// xoshiro256** seeded through SplitMix64.
#[derive(Clone, Debug)]
pub struct Seeded {
    s: [u64; 4],
}

impl Seeded {
    /// A source seeded with `seed` (the state is filled by SplitMix64).
    pub fn new(seed: u64) -> Seeded {
        let mut z = seed;
        let mut s = [0u64; 4];
        for x in s.iter_mut() {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut v = z;
            v = (v ^ (v >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            v = (v ^ (v >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            *x = v ^ (v >> 31);
        }
        Seeded { s }
    }

    /// The next 64 random bits.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        let r = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        r
    }

    /// uniform in 0..n (Lemire's multiply-shift with rejection)
    #[inline]
    pub fn below(&mut self, n: u32) -> u32 {
        let n64 = n as u64;
        let mut m = (self.next_u64() >> 32) * n64;
        if (m as u32) < n {
            let t = n.wrapping_neg() % n;
            while (m as u32) < t {
                m = (self.next_u64() >> 32) * n64;
            }
        }
        (m >> 32) as u32
    }
}

impl Outcomes for Seeded {
    #[inline]
    fn chance(&mut self, _: &Site, num: u32, den: u32) -> bool {
        self.below(den) < num
    }
    #[inline]
    fn range(&mut self, _: &Site, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo) as u32) as i32
    }
    #[inline]
    fn sample(&mut self, _: &Site, values: &[i32]) -> i32 {
        values[self.below(values.len() as u32) as usize]
    }
    #[inline]
    fn tie(&mut self, _: &Site, a: u8, b: u8) -> u8 {
        if self.below(2) == 0 {
            a
        } else {
            b
        }
    }
    #[inline]
    fn tie_effects(&mut self, _: &Site, _: EffectRef, _: EffectRef) -> bool {
        self.below(2) == 0
    }
    #[inline]
    fn sample_str(&mut self, _: &Site, values: &[&'static str]) -> usize {
        self.below(values.len() as u32) as usize
    }
}

// --------------------------------------------------------------------------------------------- forced

/// A tape event: the contract fields that a forced program must match, and the value.
#[derive(Clone, Debug, PartialEq)]
pub struct TapeEvent {
    /// The event's key.
    pub key: Key,
    /// Its side (None: null).
    pub side: Option<u8>,
    /// fields present on the tape; each must match the event the battle needs
    pub mv: Option<String>,
    /// The hit number, when the tape gives one.
    pub hit: Option<i64>,
    /// The secondary index ("0", "1", ..., "self").
    pub index: Option<String>,
    /// The effect field.
    pub effect: Option<String>,
    /// The value to answer.
    pub value: TapeValue,
    /// doubles fields (contract 11.6)
    pub slot: Option<i64>,
    /// Doubles: the target ("p1:0").
    pub target: Option<String>,
    /// Doubles: what a shuffle or insert orders.
    pub what: Option<String>,
    /// Doubles: a shuffle's tied entries.
    pub items: Option<Vec<String>>,
    /// Doubles: the inserted entry.
    pub item: Option<String>,
    /// Doubles: the entries it is inserted among.
    pub among: Option<Vec<String>>,
    /// a draw that cannot change the battle: the engine does not make it
    pub moot: bool,
}

impl Default for TapeEvent {
    fn default() -> TapeEvent {
        TapeEvent {
            key: Key::Raw,
            side: None,
            mv: None,
            hit: None,
            index: None,
            effect: None,
            value: TapeValue::Bool(false),
            slot: None,
            target: None,
            what: None,
            items: None,
            item: None,
            among: None,
            moot: false,
        }
    }
}

/// A tape event's value.
#[derive(Clone, Debug, PartialEq)]
pub enum TapeValue {
    /// A chance's result.
    Bool(bool),
    /// A number (or a side, for speed ties).
    Int(i64),
    /// A name (an effect, a choice, a Pokémon).
    Str(String),
    /// An order (a shuffle).
    List(Vec<String>),
}

/// Answers every event from a tape, in order per (key, side). Records the first mismatch, missing or
/// leftover event as a tape error.
#[derive(Clone, Debug, Default)]
pub struct Forced {
    queues: Vec<((Key, Option<u8>), std::collections::VecDeque<TapeEvent>)>,
    err: Option<String>,
}

/// A side as the contract names it: "p1", "p2" or "null".
pub fn side_name(s: Option<u8>) -> &'static str {
    match s {
        Some(0) => "p1",
        Some(1) => "p2",
        _ => "null",
    }
}

/// The contract's `effect` field of an effect (pairs with ids sorted).
pub fn effect_string(e: &Effect) -> Option<String> {
    match e {
        Effect::None => None,
        Effect::Pokemon => Some("pokemon".into()),
        Effect::Insert => Some("insert".into()),
        Effect::DragIn => Some("dragin".into()),
        Effect::One(x) => Some(x.id().to_string()),
        Effect::Pair(a, b) => {
            let (x, y) = (a.id(), b.id());
            Some(if x <= y { format!("{}+{}", x, y) } else { format!("{}+{}", y, x) })
        }
    }
}

/// The contract's `index` field of a secondary index.
pub fn index_string(i: &Option<SecIndex>) -> Option<String> {
    match i {
        None => None,
        Some(SecIndex::At(n)) => Some(n.to_string()),
        Some(SecIndex::SelfEffect) => Some("self".into()),
    }
}

impl Forced {
    /// A source answering from `tape`.
    pub fn new(tape: Vec<TapeEvent>) -> Forced {
        let mut f = Forced::default();
        for ev in tape.into_iter().filter(|e| !e.moot) {
            let k = (ev.key, ev.side);
            match f.queues.iter_mut().find(|(q, _)| *q == k) {
                Some((_, q)) => q.push_back(ev),
                None => f.queues.push((k, std::collections::VecDeque::from(vec![ev]))),
            }
        }
        f
    }

    /// Call after the step: an unused event is an error.
    pub fn finish(&mut self) -> Result<(), String> {
        if let Some(e) = &self.err {
            return Err(e.clone());
        }
        for (_, q) in &self.queues {
            if let Some(ev) = q.front() {
                return Err(format!("unused event {:?}", ev));
            }
        }
        Ok(())
    }

    fn fail(&mut self, msg: String) {
        if self.err.is_none() {
            self.err = Some(msg);
        }
    }

    fn take(&mut self, site: &Site) -> Option<TapeValue> {
        let k = (site.key, site.side);
        let ev = self.queues.iter_mut().find(|(q, _)| *q == k).and_then(|(_, q)| q.pop_front());
        let Some(ev) = ev else {
            self.fail(format!("missing event {}", describe(site)));
            return None;
        };
        let mv = site.mv.map(|m| m.id().to_string()).or(site.mv_name.map(String::from));
        let ok = (ev.mv.is_none() || ev.mv == mv)
            && (ev.hit.is_none() || ev.hit == site.hit.map(|h| h as i64))
            && (ev.index.is_none() || ev.index == index_string(&site.index))
            && (ev.effect.is_none() || ev.effect == effect_string(&site.effect))
            && (ev.slot.is_none() || ev.slot == site.slot.map(|x| x as i64))
            && (ev.target.is_none() || ev.target == site.target.map(|(a, b)| mon_id(a, b)));
        if !ok {
            self.fail(format!("event {:?} does not match needed {}", ev, describe(site)));
            return None;
        }
        Some(ev.value)
    }
}

/// A site as text, for tape errors.
pub fn describe(site: &Site) -> String {
    let mut s = format!("{{key:{}, side:{}", site.key.name(), side_name(site.side));
    if let Some(m) = site.mv {
        s += &format!(", move:{}", m.id());
    } else if let Some(m) = site.mv_name {
        s += &format!(", move:{}", m);
    }
    if let Some(h) = site.hit {
        s += &format!(", hit:{}", h);
    }
    if let Some(i) = index_string(&site.index) {
        s += &format!(", index:{}", i);
    }
    if let Some(e) = effect_string(&site.effect) {
        s += &format!(", effect:{}", e);
    }
    if let Some(x) = site.slot {
        s += &format!(", slot:{}", x);
    }
    if let Some((a, b)) = site.target {
        s += &format!(", target:{}", mon_id(a, b));
    }
    s + "}"
}

impl Outcomes for Forced {
    fn chance(&mut self, site: &Site, _: u32, _: u32) -> bool {
        match self.take(site) {
            Some(TapeValue::Bool(b)) => b,
            Some(v) => {
                self.fail(format!("impossible value {:?} for {}", v, describe(site)));
                false
            }
            None => false,
        }
    }
    fn range(&mut self, site: &Site, lo: i32, hi: i32) -> i32 {
        match self.take(site) {
            Some(TapeValue::Int(v)) if v >= lo as i64 && v < hi as i64 => v as i32,
            Some(v) => {
                self.fail(format!("impossible value {:?} for {}", v, describe(site)));
                lo
            }
            None => lo,
        }
    }
    fn sample(&mut self, site: &Site, values: &[i32]) -> i32 {
        match self.take(site) {
            Some(TapeValue::Int(v)) if values.iter().any(|x| *x as i64 == v) => v as i32,
            Some(v) => {
                self.fail(format!("impossible value {:?} for {}", v, describe(site)));
                values[0]
            }
            None => values[0],
        }
    }
    fn tie(&mut self, site: &Site, a: u8, b: u8) -> u8 {
        match self.take(site) {
            Some(TapeValue::Str(s)) if s == side_name(Some(a)) => a,
            Some(TapeValue::Str(s)) if s == side_name(Some(b)) => b,
            Some(v) => {
                self.fail(format!("impossible value {:?} for {}", v, describe(site)));
                a
            }
            None => a,
        }
    }
    fn tie_effects(&mut self, site: &Site, a: EffectRef, b: EffectRef) -> bool {
        match self.take(site) {
            Some(TapeValue::Str(s)) if s == a.id() => true,
            Some(TapeValue::Str(s)) if s == b.id() => false,
            Some(v) => {
                self.fail(format!("impossible value {:?} for {}", v, describe(site)));
                true
            }
            None => true,
        }
    }
    fn sample_str(&mut self, site: &Site, values: &[&'static str]) -> usize {
        match self.take(site) {
            Some(TapeValue::Str(s)) if values.iter().any(|v| *v == s) => values.iter().position(|v| *v == s).unwrap(),
            Some(v) => {
                self.fail(format!("impossible value {:?} for {}", v, describe(site)));
                0
            }
            None => 0,
        }
    }
    fn error(&self) -> Option<&str> {
        self.err.as_deref()
    }
    fn shuffle(&mut self, site: &Site, what: &'static str, items: &[String]) -> Vec<usize> {
        let ident: Vec<usize> = (0..items.len()).collect();
        let k = (site.key, site.side);
        let ev = self.queues.iter_mut().find(|(q, _)| *q == k).and_then(|(_, q)| q.pop_front());
        let Some(ev) = ev else {
            self.fail(format!("missing event shuffle what:{} items:{:?}", what, items));
            return ident;
        };
        let mut a: Vec<&String> = items.iter().collect();
        let mut b: Vec<&String> = ev.items.iter().flatten().collect();
        a.sort();
        b.sort();
        if ev.what.as_deref().map_or(false, |w| w != what) || (ev.items.is_some() && a != b) {
            self.fail(format!("event shuffle what:{:?} items:{:?} does not match needed what:{} items:{:?}", ev.what, ev.items, what, items));
            return ident;
        }
        let TapeValue::List(order) = &ev.value else {
            self.fail(format!("impossible value {:?} for shuffle", ev.value));
            return ident;
        };
        let mut out = Vec::with_capacity(items.len());
        for x in order {
            match items.iter().position(|y| y == x) {
                Some(i) if !out.contains(&i) => out.push(i),
                _ => {
                    self.fail(format!("shuffle value {:?} does not fit items {:?}", order, items));
                    return ident;
                }
            }
        }
        if out.len() != items.len() {
            self.fail(format!("shuffle value {:?} does not fit items {:?}", order, items));
            return ident;
        }
        out
    }
    fn insert(&mut self, site: &Site, item: &str, among: &[String]) -> usize {
        let k = (site.key, site.side);
        let ev = self.queues.iter_mut().find(|(q, _)| *q == k).and_then(|(_, q)| q.pop_front());
        let Some(ev) = ev else {
            self.fail(format!("missing event insert item:{} among:{:?}", item, among));
            return 0;
        };
        let mut a: Vec<&String> = among.iter().collect();
        let mut b: Vec<&String> = ev.among.iter().flatten().collect();
        a.sort();
        b.sort();
        if ev.item.as_deref().map_or(false, |x| x != item) || (ev.among.is_some() && a != b) {
            self.fail(format!("event insert item:{:?} among:{:?} does not match needed item:{} among:{:?}", ev.item, ev.among, item, among));
            return 0;
        }
        match ev.value {
            TapeValue::Int(v) if v >= 0 && v as usize <= among.len() => v as usize,
            v => {
                self.fail(format!("impossible value {:?} for insert", v));
                0
            }
        }
    }
    fn target(&mut self, site: &Site, cands: &[(u8, u8)]) -> usize {
        match self.take(site) {
            Some(TapeValue::Str(s)) => match cands.iter().position(|&(a, b)| mon_id(a, b) == s) {
                Some(i) => i,
                None => {
                    self.fail(format!("impossible value {} for {}", s, describe(site)));
                    0
                }
            },
            Some(v) => {
                self.fail(format!("impossible value {:?} for {}", v, describe(site)));
                0
            }
            None => 0,
        }
    }
}

// --------------------------------------------------------------------------------------------- recording

/// Wraps a source and keeps every event with its value and probability.
#[derive(Clone, Debug)]
pub struct Recording<O> {
    /// The source that decides.
    pub inner: O,
    /// Every event so far, in order.
    pub events: Vec<Event>,
}

impl<O: Outcomes> Recording<O> {
    /// Wraps `inner` with an empty record.
    pub fn new(inner: O) -> Recording<O> {
        Recording { inner, events: Vec::new() }
    }
}

impl<O: Outcomes> Outcomes for Recording<O> {
    fn chance(&mut self, site: &Site, num: u32, den: u32) -> bool {
        let v = self.inner.chance(site, num, den);
        let t = num as f64 / den as f64;
        self.events.push(Event { site: *site, value: Value::Bool(v), p: if v { t } else { 1.0 - t }, extra: None });
        v
    }
    fn range(&mut self, site: &Site, lo: i32, hi: i32) -> i32 {
        let v = self.inner.range(site, lo, hi);
        self.events.push(Event { site: *site, value: Value::Int(v), p: 1.0 / (hi - lo) as f64, extra: None });
        v
    }
    fn sample(&mut self, site: &Site, values: &[i32]) -> i32 {
        let v = self.inner.sample(site, values);
        let n = values.iter().filter(|x| **x == v).count();
        self.events.push(Event { site: *site, value: Value::Int(v), p: n as f64 / values.len() as f64, extra: None });
        v
    }
    fn tie(&mut self, site: &Site, a: u8, b: u8) -> u8 {
        let v = self.inner.tie(site, a, b);
        self.events.push(Event { site: *site, value: Value::Side(v), p: 0.5, extra: None });
        v
    }
    fn tie_effects(&mut self, site: &Site, a: EffectRef, b: EffectRef) -> bool {
        let v = self.inner.tie_effects(site, a, b);
        self.events.push(Event { site: *site, value: Value::Effect(if v { a } else { b }), p: 0.5, extra: None });
        v
    }
    fn sample_str(&mut self, site: &Site, values: &[&'static str]) -> usize {
        let i = self.inner.sample_str(site, values);
        let n = values.iter().filter(|x| **x == values[i]).count();
        self.events.push(Event { site: *site, value: Value::Str(values[i]), p: n as f64 / values.len() as f64, extra: None });
        i
    }
    fn error(&self) -> Option<&str> {
        self.inner.error()
    }
    fn shuffle(&mut self, site: &Site, what: &'static str, items: &[String]) -> Vec<usize> {
        let v = self.inner.shuffle(site, what, items);
        let order: Vec<String> = v.iter().map(|&i| items[i].clone()).collect();
        // The Fisher-Yates draws that give this order.
        let mut cur: Vec<usize> = (0..items.len()).collect();
        let mut draws = Vec::new();
        for k in 0..items.len().saturating_sub(1) {
            let j = cur.iter().position(|&x| x == v[k]).unwrap();
            draws.push(j as i32);
            cur.swap(k, j);
        }
        let n = items.len();
        let p = 1.0 / (1..=n).map(|x| x as f64).product::<f64>();
        let extra = EventExtra { what, items: items.to_vec(), order, draws };
        self.events.push(Event { site: *site, value: Value::Order, p, extra: Some(Box::new(extra)) });
        v
    }
    fn insert(&mut self, site: &Site, item: &str, among: &[String]) -> usize {
        let v = self.inner.insert(site, item, among);
        let extra = EventExtra { what: "", items: among.to_vec(), order: vec![item.to_string()], draws: vec![] };
        self.events.push(Event { site: *site, value: Value::Int(v as i32), p: 1.0 / (among.len() + 1) as f64, extra: Some(Box::new(extra)) });
        v
    }
    fn target(&mut self, site: &Site, cands: &[(u8, u8)]) -> usize {
        let i = self.inner.target(site, cands);
        let (a, b) = cands[i];
        self.events.push(Event { site: *site, value: Value::Mon(a, b), p: 1.0 / cands.len() as f64, extra: None });
        i
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_is_deterministic_and_in_range() {
        let mut a = Seeded::new(7);
        let mut b = Seeded::new(7);
        let site = Site::new(Key::Roll, Some(0));
        for _ in 0..1000 {
            let x = a.range(&site, 0, 16);
            assert_eq!(x, b.range(&site, 0, 16));
            assert!((0..16).contains(&x));
        }
        let mut n = 0;
        for _ in 0..24000 {
            n += a.chance(&site, 1, 24) as u32;
        }
        assert!((800..1200).contains(&n), "{}", n);
    }

    #[test]
    fn forced_matches_and_reports_leftovers() {
        let tape = vec![
            TapeEvent { key: Key::Roll, side: Some(0), hit: Some(0), value: TapeValue::Int(3), ..TapeEvent::default() },
            TapeEvent { key: Key::Crit, side: Some(1), value: TapeValue::Bool(true), ..TapeEvent::default() },
        ];
        let roll = Site { hit: Some(0), ..Site::new(Key::Roll, Some(0)) };
        let mut f = Forced::new(tape.clone());
        assert_eq!(f.range(&roll, 0, 16), 3);
        assert!(f.finish().is_err());
        let mut f = Forced::new(tape.clone());
        assert!(f.chance(&Site::new(Key::Crit, Some(1)), 1, 24));
        assert_eq!(f.range(&roll, 0, 16), 3);
        assert!(f.finish().is_ok());
        let mut f = Forced::new(tape);
        f.range(&Site::new(Key::Roll, Some(0)), 0, 16);
        assert!(f.error().is_some(), "hit missing on the needed event");
        let mut f = Forced::new(vec![]);
        f.chance(&Site::new(Key::Crit, Some(1)), 1, 24);
        assert!(f.finish().is_err());
    }
}
