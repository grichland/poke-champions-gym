//! Style pilots: `pilot_stall`, `pilot_pivot`, `pilot_sweeper`, `pilot_substitute`, `pilot_status`,
//! `pilot_screens`, `pilot_trickroom`. Each is a common core checked first, then a style playbook
//! taken with probability `p_style` when one of its rules applies, then tower. They read only their
//! own Battle (`PROJECT.md` D4, D7): our team exactly, of the opponent what it revealed, unknown
//! opposing moves filled by `lookahead`'s fixed placeholders (a STAB move per type and one coverage
//! move), unknown stats, items and abilities by CG's fixed rule. No belief, no catalogs, no masks.
//!
//! Order of one turn decision (both actives on the field):
//! - C1 free KO: a move with KO chance 0.7 or more that acts first, or that they cannot KO us
//!   before (chance under 0.25); Sucker Punch only when their predicted action is an attack.
//! - C7 endgame (two or fewer each side, `endgame` > 0): `lookahead`'s search (depth `endgame`)
//!   picks.
//! - C2: they KO us first (0.7 or more) and C1 found nothing: switch to the safest switch-in that
//!   is not itself likely KOed, if this Pokémon is above 30% HP; else stay and do the most damage
//!   (a sack).
//! - C4: Protect when their Tailwind, Trick Room or screens have one turn left.
//! - The playbook (`books.rs`), then tower. C3 (moves that do nothing) and C4 (Protect only with a
//!   reason, never twice in a row) filter every choice, tower's included; C5 takes the Mega
//!   variants when offered; C6 is in the KO chance (a known Sash or Sturdy at full HP) and in the
//!   damage pick (contact avoided into a known Rocky Helmet, Rough Skin or Iron Barbs).
//! Replacements: C7 in the endgame, else the switch-in with the best matchup after hazards plus the
//! style's preference. Team preview by role (`preview.rs`).
//!
//! Options after the name: `pilot_stall@p_style=1.0,endgame=0,samples=2,seed=7` (`p_style` 0..1,
//! default 0.9; `endgame` 0 off, 1 or 2 turns, default 2; `samples` draws per pair in the endgame
//! search, 1..16, default 4; `seed` mixed into the search's draws).

pub mod books;
pub mod look;
pub mod pivot;
pub mod preview;
pub mod screens;
pub mod stall;
pub mod status;
pub mod substitute;
pub mod sweeper;
pub mod trickroom;

use crate::lookahead::{self, LookaheadPlayer};
use crate::teams::mix;
use battle::track::is_protect;
use battle::{legal, Battle, Legal, ReqKind, Side, Who, SIDE_CONDS};
use cg_engine::sim::data::*;
use look::{entry, Look, LIKELY, POSSIBLE};
use players::estimate::Estimator;
use players::fired::Fired;
use players::max_damage::single;
use players::threat::left;
use players::{OppTruth, Options, Player, Rng};

/// The pilot's style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `pilot_stall`
    Stall,
    /// `pilot_pivot`
    Pivot,
    /// `pilot_sweeper`
    Sweeper,
    /// `pilot_substitute`
    Substitute,
    /// `pilot_status`
    Status,
    /// `pilot_screens`
    Screens,
    /// `pilot_trickroom`
    TrickRoom,
}

/// Every pilot's name, in `Kind` order.
pub const NAMES: [&str; 7] = ["pilot_stall", "pilot_pivot", "pilot_sweeper", "pilot_substitute", "pilot_status", "pilot_screens", "pilot_trickroom"];
const KINDS: [Kind; 7] = [Kind::Stall, Kind::Pivot, Kind::Sweeper, Kind::Substitute, Kind::Status, Kind::Screens, Kind::TrickRoom];

/// A pilot's options (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// chance a playbook rule is taken when it applies
    pub p_style: f64,
    /// C7 search depth; 0 turns C7 off
    pub endgame: u8,
    /// C7 draws per pair of actions
    pub samples: u8,
    /// mixed into C7's draws
    pub seed: u64,
    /// unrevealed opposing sets: from the pool's usage table (true) or CG's fixed rule and
    /// placeholders
    pub pool_sets: bool,
    /// read the opponent's true sets where the caller has them (training only)
    pub oracle: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config { p_style: 0.9, endgame: 2, samples: 4, seed: 0, pool_sets: true, oracle: false }
    }
}

impl Config {
    /// The kind and options a name stands for; None when it is not a style pilot or an option is
    /// bad.
    pub fn parse(name: &str) -> Option<(Kind, Config)> {
        let (head, opts) = match name.split_once('@') {
            Some((h, o)) => (h, o),
            None => (name, ""),
        };
        let kind = KINDS[NAMES.iter().position(|n| *n == head)?];
        let mut c = Config::default();
        for kv in opts.split(',').filter(|s| !s.is_empty()) {
            let (k, v) = kv.split_once('=')?;
            let v = v.trim();
            match k.trim() {
                "p_style" => {
                    let p: f64 = v.parse().ok()?;
                    if !(0.0..=1.0).contains(&p) {
                        return None;
                    }
                    c.p_style = p;
                }
                "endgame" => {
                    let n: u8 = v.parse().ok()?;
                    if n > 2 {
                        return None;
                    }
                    c.endgame = n;
                }
                "samples" => {
                    let n: u8 = v.parse().ok()?;
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    c.samples = n;
                }
                "seed" => c.seed = v.parse().ok()?,
                "sets" => {
                    c.pool_sets = match v {
                        "pool" => true,
                        "fixed" => false,
                        _ => return None,
                    }
                }
                "oracle" => {
                    c.oracle = match v {
                        "0" => false,
                        "1" => true,
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
        Some((kind, c))
    }
}

/// Core rule names (first) and each playbook's.
pub const CORE: [&str; 18] = [
    "decisions",
    "single",
    "preview",
    "c1 free ko",
    "c2 switch",
    "c2 sack",
    "c4 protect timeout",
    "c7 endgame",
    "c7 replace",
    "replace",
    "playbook applies",
    "playbook declined",
    "tower",
    "tower repaired",
    "tower restricted",
    "c3 options dropped",
    "c3 nothing useful",
    "c7 shield tie",
];

fn rule_names(kind: Kind) -> &'static [&'static str] {
    use std::sync::OnceLock;
    static N: OnceLock<Vec<&'static [&'static str]>> = OnceLock::new();
    let all = N.get_or_init(|| {
        KINDS
            .iter()
            .map(|&k| {
                let mut v: Vec<&'static str> = CORE.to_vec();
                v.extend(books::rules(k).iter().copied());
                &*Box::leak(v.into_boxed_slice())
            })
            .collect()
    });
    all[KINDS.iter().position(|&k| k == kind).unwrap()]
}

/// One decision as the audit sees it (kept only when `audit` is on).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Audit {
    /// the rule that decided
    pub rule: &'static str,
    /// the action taken
    pub action: usize,
    /// its move, if a move
    pub mv: Option<MoveId>,
    /// the Battle's turn
    pub turn: u16,
    /// our active's and their active's HP fractions (`look::Look::hp`, `foe_hp`)
    pub hp: f32,
    pub foe_hp: f32,
    /// the matchup score, their best expected hit and their best KO chance (`look::Look::m`, `t`,
    /// `t_ko`)
    pub m: f32,
    pub t: f32,
    pub t_ko: f32,
    /// the rule's own number (setup: their KO chance after the boost; pivots: the switch-in's
    /// hazard share)
    pub x: f32,
    /// our stalling-move streak before this decision
    pub streak: u8,
}

/// A style pilot (see the module documentation).
pub struct StylePilot {
    /// the style
    pub kind: Kind,
    /// the options
    pub cfg: Config,
    /// the scripted players' options, for tower and the shared reads
    pub opts: Options,
    est: Estimator,
    la: Option<LookaheadPlayer>,
    usage: std::sync::Arc<crate::sets::Usage>,
    /// each rule's count of decisions it decided
    pub fired: Fired,
    /// every decision's rule and reads, when Some
    pub audit: Option<Vec<Audit>>,
}

impl StylePilot {
    /// The pilot of a style with these options.
    pub fn new(kind: Kind, cfg: Config) -> StylePilot {
        let la = (cfg.endgame > 0).then(|| LookaheadPlayer::new(lookahead::Config { depth: cfg.endgame, samples: cfg.samples, seed: cfg.seed, worlds: 1, megaonly: true, ..lookahead::Config::default() }));
        StylePilot { kind, cfg, opts: Options::default(), est: Estimator::default(), la, usage: crate::sets::default_usage(), fired: Fired::new(rule_names(kind)), audit: None }
    }
    /// The pilot of a built-in name (`pilot_stall@...`); None when the name or its options are
    /// refused.
    pub fn by_name(name: &str) -> Option<StylePilot> {
        Config::parse(name).map(|(k, c)| StylePilot::new(k, c))
    }
    fn hit(&mut self, rule: &str) {
        if let Some(i) = self.fired.names.iter().position(|n| *n == rule) {
            self.fired.hit(i);
        }
    }
}

/// Turns left of a room (`battle::ROOMS`: "trickroom", "magicroom", "wonderroom", "gravity"),
/// counting this one, for a lasting effect of `dur` turns.
pub fn room_left(b: &Battle, id: &str, dur: u16) -> Option<u16> {
    let i = battle::ROOMS.iter().position(|s| *s == id)?;
    b.field.rooms[i].map(|t| dur.saturating_sub(b.elapsed(t.start)))
}

/// Turns left of a side condition, counting this one, for a lasting effect of `dur` turns.
pub fn turns_left(b: &Battle, side: Side, id: &str, dur: u16) -> Option<u16> {
    let i = SIDE_CONDS.iter().position(|s| *s == id)?;
    b.side(side).conds[i].map(|c| dur.saturating_sub(b.elapsed(c.start)))
}

/// What one decision's rules read.
pub struct Ctx<'a> {
    /// the pilot's Battle
    pub b: &'a Battle,
    /// what may be chosen
    pub l: &'a Legal,
    /// the shared reads of the decision
    pub k: &'a Look,
    /// the shared damage estimate
    pub est: &'a mut Estimator,
    /// the style
    pub kind: Kind,
}

/// Foe items and abilities that punish contact.
fn punishes_contact(b: &Battle, foe: Who) -> bool {
    let m = b.mon(foe);
    matches!(m.item, battle::ItemState::Held(i) if i.id() == "rockyhelmet") || matches!(m.ability.map(|a| a.id()), Some("roughskin" | "ironbarbs"))
}

impl<'a> Ctx<'a> {
    /// C4: a reason to Protect now.
    pub fn protect_reason(&self) -> Option<&'static str> {
        let b = self.b;
        let foe = b.mon(self.k.foe);
        if matches!(foe.status, Status::Psn | Status::Tox | Status::Brn) {
            return Some("foe poisoned or burned");
        }
        for c in [conds::LEECHSEED, conds::PARTIALLYTRAPPED, conds::PERISHSONG] {
            if players::view::has_vol(b, Side::Opp, c).is_some() {
                return Some("foe takes chip");
            }
        }
        let f = &self.est.field;
        let fd = players::view::Fighter::opp(b, self.k.foe.slot as usize);
        if f.sand() && ![Type::Rock, Type::Ground, Type::Steel].iter().any(|&t| fd.has_type(t)) && !matches!(fd.ab(), "overcoat" | "magicguard" | "sandveil" | "sandrush" | "sandforce") {
            return Some("sand chip");
        }
        if b.track.sides[0].wish_turn == Some(b.turn.saturating_sub(1)) {
            return Some("wish lands");
        }
        if turns_left(b, Side::Opp, "tailwind", 4).is_some() || b.field.rooms[0].is_some() || turns_left(b, Side::Opp, "reflect", 5).is_some() || turns_left(b, Side::Opp, "lightscreen", 5).is_some() || turns_left(b, Side::Opp, "auroraveil", 5).is_some() {
            return Some("their timer");
        }
        let choice = matches!(foe.item, battle::ItemState::Held(i) if i.data().is_choice);
        if choice && b.side(Side::Opp).active.choice_lock.is_none() {
            return Some("scout choice");
        }
        None
    }
    /// C3 and C4: the option may be chosen.
    pub fn allowed(&self, i: usize) -> bool {
        let o = &self.k.opts[i];
        o.dead.is_none() && !(is_protect(o.mv) && self.protect_reason().is_none())
    }
    /// Whether action `a` may be chosen: legal, and for a move not filtered by C3 or C4.
    pub fn allowed_action(&self, a: usize) -> bool {
        if a >= 8 {
            return self.l.mask[a];
        }
        match self.k.opts.iter().position(|o| o.a == a) {
            Some(i) => self.allowed(i),
            None => self.l.mask[a] && self.k.opts.is_empty(),
        }
    }
    /// The first allowed option whose move is one of `ids`.
    pub fn find(&self, ids: &[&str]) -> Option<usize> {
        (0..self.k.opts.len()).find(|&i| self.allowed(i) && ids.contains(&self.k.opts[i].mv.data().id))
    }
    /// The first allowed option for which `f` holds.
    pub fn find_by(&self, f: impl Fn(&look::Opt) -> bool) -> Option<usize> {
        (0..self.k.opts.len()).find(|&i| self.allowed(i) && f(&self.k.opts[i]))
    }
    /// C6: the allowed damaging option with the highest expected damage, a non-contact one within
    /// 10% preferred into a known contact punisher.
    pub fn best_damage(&self) -> Option<usize> {
        let k = self.k;
        let ids: Vec<usize> = (0..k.opts.len()).filter(|&i| self.allowed(i) && !k.opts[i].status).collect();
        let best = ids.iter().copied().max_by(|&x, &y| k.opts[x].exp.partial_cmp(&k.opts[y].exp).unwrap_or(std::cmp::Ordering::Equal).then(y.cmp(&x)))?;
        if k.opts[best].contact && punishes_contact(self.b, k.foe) {
            let alt = ids.iter().copied().filter(|&i| !k.opts[i].contact && k.opts[i].exp >= 0.9 * k.opts[best].exp).max_by(|&x, &y| k.opts[x].exp.partial_cmp(&k.opts[y].exp).unwrap_or(std::cmp::Ordering::Equal));
            if let Some(a) = alt {
                return Some(a);
            }
        }
        Some(best)
    }
    /// The allowed damaging option with the highest KO chance (then damage), when it is a possible
    /// KO.
    pub fn best_ko(&self) -> Option<usize> {
        let k = self.k;
        (0..k.opts.len())
            .filter(|&i| self.allowed(i) && !k.opts[i].status && k.opts[i].p_ko >= POSSIBLE)
            .max_by(|&x, &y| (k.opts[x].p_ko, k.opts[x].exp).partial_cmp(&(k.opts[y].p_ko, k.opts[y].exp)).unwrap_or(std::cmp::Ordering::Equal).then(y.cmp(&x)))
    }
    /// The action of option `i`.
    pub fn act(&self, i: usize) -> usize {
        self.k.opts[i].a
    }
    /// The entry taking the least (share of its HP), not likely KOed, under `max_taken` of its max
    /// HP.
    pub fn safest(&self, max_taken: f32) -> Option<usize> {
        self.k
            .entries
            .iter()
            .filter(|e| e.ko < LIKELY && e.taken < max_taken)
            .min_by(|x, y| x.taken.partial_cmp(&y.taken).unwrap_or(std::cmp::Ordering::Equal).then(x.a.cmp(&y.a)))
            .map(|e| e.a)
    }
    /// Our active Pokemon.
    pub fn own(&self) -> Who {
        self.k.me
    }
    /// The moves of our team member `slot`.
    pub fn moves_of(&self, slot: u8) -> [Option<MoveId>; 4] {
        self.b.mon(Who { side: Side::Own, slot }).moves
    }
}

/// Our Sucker Punch failed last turn against the same Pokémon (it did not attack).
fn sucker_failed(b: &Battle) -> bool {
    let (o, t) = (b.side(Side::Own).last, b.side(Side::Opp).last);
    o.mv.map_or(false, |m| m.data().id == "suckerpunch") && o.failed && t.mon == b.side(Side::Opp).active.slot && o.mon == b.side(Side::Own).active.slot
}

/// C1: a free KO.
fn c1(c: &Ctx) -> Option<usize> {
    let k = c.k;
    let mut best: Option<(usize, (f32, i8, bool, f32))> = None;
    for i in 0..k.opts.len() {
        let o = &k.opts[i];
        if !c.allowed(i) || o.status || o.p_ko < LIKELY {
            continue;
        }
        if !(k.we_first(o.prio) >= 0.5 || k.ko_before(o.prio) < POSSIBLE) {
            continue;
        }
        if o.mv.data().id == "suckerpunch" && (!k.pred_attack() || sucker_failed(c.b)) {
            continue;
        }
        let key = (o.p_ko * (1.0 - k.ko_before(o.prio)), o.prio, !(o.contact && punishes_contact(c.b, k.foe)), o.exp);
        if best.map_or(true, |(_, b)| key.partial_cmp(&b) == Some(std::cmp::Ordering::Greater)) {
            best = Some((i, key));
        }
    }
    best.map(|(i, _)| c.act(i))
}

/// C2: they KO us first.
fn c2(c: &Ctx) -> Option<(usize, &'static str)> {
    let k = c.k;
    if !k.ko_first() {
        return None;
    }
    if k.hp > 0.3 {
        if let Some(a) = c.safest(f32::INFINITY) {
            return Some((a, "c2 switch"));
        }
    }
    c.best_damage().map(|i| (c.act(i), "c2 sack"))
}

/// C4: Protect out the last turn of their Tailwind, Trick Room (when it favours them) or screens.
fn c4(c: &Ctx) -> Option<usize> {
    let b = c.b;
    let last = |id: &str, d: u16| turns_left(b, Side::Opp, id, d) == Some(1);
    let tr = b.field.rooms[0].map_or(false, |t| 5u16.saturating_sub(b.elapsed(t.start)) == 1) && c.k.first < 0.5;
    if !(last("tailwind", 4) || tr || last("reflect", 5) || last("lightscreen", 5) || last("auroraveil", 5)) {
        return None;
    }
    c.find_by(|o| is_protect(o.mv)).map(|i| c.act(i))
}

impl StylePilot {
    /// C7: the endgame search's best allowed action.
    fn c7(&mut self, v: &crate::sets::View, kind: ReqKind, rng: &mut Rng, allowed: &dyn Fn(usize) -> bool) -> Option<usize> {
        let seed = mix(rng.next_u64(), self.cfg.seed);
        let la = self.la.as_mut()?;
        let an = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| la.analyse(&v.b, kind, seed))).ok()?.ok()?;
        let mut best: Option<(usize, f64)> = None;
        for (i, s) in an.scores.iter().enumerate() {
            let a = an.actions[i];
            if let Some(s) = *s {
                if allowed(a) && best.map_or(true, |(_, x)| s > x) {
                    best = Some((a, s));
                }
            }
        }
        // a tie with Substitute or Protect goes to the other action
        let b = &v.b;
        let lv = battle::legal(b, kind);
        let me = b.active(Side::Own);
        let shield = |a: usize| a < 8 && me.and_then(|w| players::max_damage::action_move(b, &lv, w, a)).map_or(false, |m| m == moves::SUBSTITUTE || is_protect(m));
        if let Some((a, s)) = best {
            if shield(a) {
                for (i, t) in an.scores.iter().enumerate() {
                    let x = an.actions[i];
                    if let Some(t) = *t {
                        if allowed(x) && x != a && t >= s - 1e-9 && !shield(x) {
                            self.hit("c7 shield tie");
                            return Some(x);
                        }
                    }
                }
            }
        }
        best.map(|x| x.0)
    }

    /// A replacement (or a switch with nothing else legal): the best matchup after hazards plus the
    /// style's preference.
    fn replace(&mut self, b: &Battle, l: &Legal, foe: Who) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for a in 8..battle::N_ACTIONS {
            if !l.mask[a] {
                continue;
            }
            let Some(slot) = b.picks[a - 8] else { continue };
            let e = entry(b, &mut self.est, foe, a, slot, None);
            let mut s = e.m + books::entry_bonus(self.kind, b, &mut self.est, foe, slot);
            if e.ko >= 1.0 {
                s -= 10.0;
            }
            if best.map_or(true, |(_, x)| s > x) {
                best = Some((a, s));
            }
        }
        best.map(|x| x.0)
    }

    /// The View this pilot reads of `b` (and of the truth, with `oracle`).
    fn view(&self, b: &Battle, truth: Option<&OppTruth>) -> crate::sets::View {
        match truth {
            Some(t) if self.cfg.oracle => crate::sets::from_truth(b, t),
            _ if self.cfg.pool_sets => crate::sets::from_pool(b, &self.usage),
            _ => crate::sets::plain(b),
        }
    }

    /// One decision: what may be chosen from `real`, everything else read from the View.
    fn decide(&mut self, real: &Battle, v: &crate::sets::View, kind: ReqKind, rng: &mut Rng) -> (usize, &'static str, Option<(f32, f32, f32, f32, f32, f32)>) {
        let l = legal(real, kind);
        let b = &v.b;
        if l.count() == 0 {
            return (0, "single", None);
        }
        if let Some(a) = single(&l) {
            return (a, "single", None);
        }
        self.est.reset(b);
        let me = b.active(Side::Own).filter(|_| !battle::legal::replace_unread(real, &l));
        let foe = b.active(Side::Opp);
        let endgame = self.cfg.endgame > 0 && left(b, Side::Own) <= 2 && left(b, Side::Opp) <= 2;
        let mask = l.mask;
        let moves_legal = mask[..8].iter().any(|x| *x);
        if me.is_none() || !moves_legal {
            if endgame {
                if let Some(a) = self.c7(v, kind, rng, &|a| mask[a]) {
                    return (a, "c7 replace", None);
                }
            }
            if let Some(foe) = foe {
                if let Some(a) = self.replace(b, &l, foe) {
                    return (a, "replace", None);
                }
            }
            return (players::tower::choose(b, &l, &self.opts, &mut self.est, rng), "tower", None);
        }
        let (Some(me), Some(foe)) = (me, foe) else {
            return (players::tower::choose(b, &l, &self.opts, &mut self.est, rng), "tower", None);
        };
        let look = Look::new(b, &l, &self.opts, &mut self.est, me, foe);
        let reads = Some((look.hp, look.foe_hp, look.m, look.t, look.t_ko, 0.0));
        let dropped = look.opts.iter().filter(|o| o.dead.is_some()).count();
        for _ in 0..dropped {
            self.hit("c3 options dropped");
        }
        let kind_ = self.kind;
        let p_style = self.cfg.p_style;
        let mut est = std::mem::take(&mut self.est);
        let out = {
            let mut c = Ctx { b, l: &l, k: &look, est: &mut est, kind: kind_ };
            let mut out: Option<(usize, &'static str, f32)> = None;
            // the screens style sets its screens before anything else
            if kind_ == Kind::Screens && p_style > 0.0 {
                out = screens::early(&mut c);
            }
            if out.is_none() {
                if let Some(a) = c1(&c) {
                    out = Some((a, "c1 free ko", 0.0));
                }
            }
            if out.is_none() && endgame {
                let allowed: Vec<bool> = (0..battle::N_ACTIONS).map(|a| c.allowed_action(a)).collect();
                if let Some(a) = self.c7(v, kind, rng, &|a| allowed[a]) {
                    out = Some((a, "c7 endgame", 0.0));
                }
            }
            if out.is_none() {
                if let Some((a, r)) = c2(&c) {
                    out = Some((a, r, 0.0));
                }
            }
            if out.is_none() {
                if let Some(a) = c4(&c) {
                    out = Some((a, "c4 protect timeout", 0.0));
                }
            }
            if out.is_none() {
                if let Some((a, r, x)) = books::play(&mut c) {
                    self.fired.hit(10);
                    if rng.unit() < p_style {
                        out = Some((a, r, x));
                    } else {
                        self.fired.hit(11);
                    }
                }
            }
            if out.is_none() {
                let a = players::tower::choose(b, &l, &self.opts, c.est, rng);
                let restricted = a < 8 && books::denied(&mut c, a);
                if c.allowed_action(a) && !restricted {
                    out = Some((a, "tower", 0.0));
                } else if restricted {
                    let fix = c.best_damage().map(|i| c.act(i)).or_else(|| c.safest(f32::INFINITY));
                    out = Some((fix.unwrap_or(a), "tower restricted", 0.0));
                } else {
                    let fix = c.best_damage().map(|i| c.act(i)).or_else(|| c.find_by(|o| o.status).map(|i| c.act(i))).or_else(|| c.safest(f32::INFINITY));
                    out = Some(match fix {
                        Some(x) => (x, "tower repaired", 0.0),
                        // every option does nothing and no switch is legal: anything but a second
                        // Protect
                        None => (c.k.opts.iter().find(|o| !is_protect(o.mv)).map_or(a, |o| o.a), "c3 nothing useful", 0.0),
                    });
                }
            }
            out.unwrap()
        };
        self.est = est;
        let (a, r, x) = out;
        (a, r, reads.map(|(h, f, m, t, tk, _)| (h, f, m, t, tk, x)))
    }
}

impl Player for StylePilot {
    fn name(&self) -> &'static str {
        NAMES[KINDS.iter().position(|&k| k == self.kind).unwrap()]
    }
    fn teampreview(&mut self, b: &Battle, _rng: &mut Rng) -> [u8; 3] {
        self.hit("preview");
        let v = self.view(b, None);
        self.est.reset(&v.b);
        let kind = self.kind;
        let est = &mut self.est;
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| v.read(|| preview::picks(kind, &v.b, est)))).unwrap_or_else(|_| players::max_damage::preview_picks(b))
    }
    fn choose_move(&mut self, b: &Battle, kind: ReqKind, rng: &mut Rng) -> usize {
        self.choose(b, None, kind, rng)
    }
    fn use_pool(&mut self, teams: &[[cg_engine::sim::options::MonSpec; 6]]) {
        if !teams.is_empty() {
            self.usage = crate::sets::usage_for(teams);
        }
    }
    fn wants_truth(&self) -> bool {
        self.cfg.oracle
    }
    fn choose_move_truth(&mut self, b: &Battle, truth: &OppTruth, kind: ReqKind, rng: &mut Rng) -> usize {
        self.choose(b, Some(truth), kind, rng)
    }
    fn fired(&self) -> Vec<(&'static str, u64)> {
        self.fired.list()
    }
}

impl StylePilot {
    fn choose(&mut self, b: &Battle, truth: Option<&OppTruth>, kind: ReqKind, rng: &mut Rng) -> usize {
        self.hit("decisions");
        let mut r2 = *rng;
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let v = self.view(b, truth);
            v.read(|| self.decide(b, &v, kind, &mut r2))
        }));
        let l = legal(b, kind);
        let (a, rule, reads) = match got {
            Ok(x) if l.count() == 0 || l.mask[x.0] => {
                *rng = r2;
                x
            }
            _ => {
                self.est = Estimator::default();
                self.est.reset(b);
                (players::tower::choose(b, &l, &self.opts, &mut self.est, rng), "tower", None)
            }
        };
        self.hit(rule);
        if let Some(v) = self.audit.as_mut() {
            let (hp, foe_hp, m, t, t_ko, x) = reads.unwrap_or((f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN));
            let mv = b.active(Side::Own).and_then(|w| if a < 8 { players::max_damage::action_move(b, &l, w, a) } else { None });
            v.push(Audit { rule, action: a, mv, turn: b.turn, hp, foe_hp, m, t, t_ko, x, streak: b.track.sides[0].stall_streak });
        }
        a
    }
}

