//! The turn resolver, following Showdown's order (sim/battle.ts, sim/battle-queue.ts): the action queue and
//! its sort, actions, switching, fainting, the end of the turn and the win rule. Moves are in `moves.rs`.
//!
//! Every place where Showdown draws a random number (speed-tie shuffles of actions, Pokémon and handlers,
//! insertion among equals, accuracy, crits, rolls, hit counts, statuses' and volatiles' chances) draws
//! through the outcome source in the same order, so a tape recorded from Showdown replays exactly.

use super::calc::*;
use super::data::*;
use super::events::*;
use super::hooks::*;
use super::log::Row;
use super::moves::ActiveMove;
use super::outcome::*;
use super::state::*;

/// The resolver's working context: the state, the outcome source and battle.activeMove.
pub struct Sim<'a, O: Outcomes> {
    /// The battle.
    pub s: &'a mut State,
    /// The outcome source every random event is drawn from.
    pub o: &'a mut O,
    /// battle.activeMove (the use of a move being executed)
    pub active: Option<ActiveMove>,
    /// the next useMove is a Magic Bounce reflection
    pub bounce_next: bool,
    /// the next useMove is Dancer's
    pub external_next: bool,
    /// the next useMove is a Curse whose action was resolved while the user was not a Ghost (Champions
    /// resolveAction sets the action move's target to self)
    pub curse_self_next: bool,
    /// the battle log's row buffer when rows are recorded (`log.rs`)
    pub log: Option<&'a mut Vec<super::log::Row>>,
    /// the next switch-in writes a withdraw row for the Pokémon it replaces (and the pivot move)
    pub withdraw_next: Option<Option<MoveId>>,
    /// the cause the next HP row of a damage call names, when its effect does not say (a crash, a cost)
    pub hp_cause: Option<super::log::Fx>,
    /// the End handlers of a fainting Pokémon are running (Illusion ends without a row)
    pub fainting: bool,
    /// the last setStatus was stopped by a SetStatus handler returning null (Rest under Uproar)
    pub status_null: bool,
    /// the move's own "But it failed!" row is not written (its handler returned null in Showdown)
    pub no_fail_row: bool,
    /// doubles: the abilities of the Mega forms chosen this turn, by side * 2 + position
    pub mega_abilities: [AbilityId; SIDES * MAX_ACTIVE],
    /// doubles: the event an eachEvent speed sort is for (its moot ties are not drawn)
    pub moot_ev: Option<Option<Ev>>,
}

/// `Action::side` of an action that belongs to no Pokémon.
pub const NO_SIDE: u8 = 0xFF;
/// `Action::move_index` for Struggle
pub const STRUGGLE: u8 = 0xFF;
/// `Action::move_index` for the Recharge turn after Hyper Beam
pub const RECHARGE: u8 = 0xFE;
/// `Action::move_index` for a move that is in no slot (a locked move called by Copycat)
pub const NOSLOT: u8 = 0xFD;

/// Showdown's action orders (battle-queue.ts resolveAction).
pub mod order {
    /// Team preview's team actions.
    pub const TEAM: u16 = 1;
    /// The battle's start.
    pub const START: u16 = 2;
    /// A switch answering a switch request.
    pub const INSTASWITCH: u16 = 3;
    /// The turn's beforeTurn step.
    pub const BEFORE_TURN: u16 = 4;
    /// A move's beforeTurnCallback (Counter, Mirror Coat).
    pub const BEFORE_TURN_MOVE: u16 = 5;
    /// The choice after Revival Blessing.
    pub const REVIVAL_BLESSING: u16 = 6;
    /// A switched-in Pokémon's switch-in effects.
    pub const RUN_SWITCH: u16 = 101;
    /// A switch chosen for the turn.
    pub const SWITCH: u16 = 103;
    /// Mega Evolution.
    pub const MEGA_EVO: u16 = 104;
    /// A move's priorityChargeCallback (Focus Punch, Beak Blast).
    pub const PRIORITY_CHARGE: u16 = 107;
    /// A move.
    pub const MOVE: u16 = 200;
    /// The end of the turn.
    pub const RESIDUAL: u16 = 300;
}

/// comparePriority: negative when `a` goes first.
#[inline]
fn compare(a: &Action, b: &Action) -> i64 {
    let d = a.order as i64 - b.order as i64;
    if d != 0 {
        return d;
    }
    let d = b.priority as i64 - a.priority as i64;
    if d != 0 {
        return d;
    }
    let d = b.speed as i64 - a.speed as i64;
    if d != 0 {
        return d;
    }
    a.sub_order as i64 - b.sub_order as i64
}

impl<'a, O: Outcomes> Sim<'a, O> {
    /// A context that records no rows.
    pub fn new(s: &'a mut State, o: &'a mut O) -> Sim<'a, O> {
        Sim { s, o, active: None, bounce_next: false, external_next: false, curse_self_next: false, log: None, withdraw_next: None, hp_cause: None, fainting: false, status_null: false, no_fail_row: false, mega_abilities: [AbilityId::NONE; SIDES * MAX_ACTIVE], moot_ev: None }
    }

    /// A context that records the battle log's rows into `log`.
    pub fn with_log(s: &'a mut State, o: &'a mut O, log: Option<&'a mut Vec<super::log::Row>>) -> Sim<'a, O> {
        Sim { log, ..Sim::new(s, o) }
    }

    // ------------------------------------------------------------------------------------------ speed

    /// Trick Room is up.
    pub fn trick_room(&self) -> bool {
        let f = &self.s.field;
        f.pseudo[..f.npseudo as usize].iter().any(|c| c.id == conds::TRICKROOM)
    }

    /// pokemon.getStat
    pub fn get_stat(&mut self, side: usize, slot: usize, stat: Stat, unboosted: bool, unmodified: bool) -> u32 {
        let m = &self.s.sides[side].mons[slot];
        let mut stat = stat;
        // Download's unmodified read under Wonder Room: the other defence's stage
        let v0 = m.stats[stat.boost_index()] as u32;
        if unmodified && self.has_pseudo(conds::WONDERROOM) {
            stat = match stat {
                Stat::Def => Stat::Spd,
                Stat::Spd => Stat::Def,
                s => s,
            };
        }
        let mut v = v0;
        let mut boost = m.boosts[stat.boost_index()];
        if !unboosted {
            if !unmodified {
                run_field_hook(self.s, Hook::ModifyBoost);
                if self.any_handler(Ev::ModifyBoost) {
                    let mut ctx = Ctx::new(Some((side, slot)), None, Eff::None);
                    ctx.boosts = Boosts::full(&self.s.sides[side].mons[slot].boosts);
                    self.run_event(Ev::ModifyBoost, &mut ctx, R::True);
                    boost = ctx.boosts.get(stat.boost_index()).unwrap_or(0);
                }
            }
            v = apply_stage(v, boost);
        }
        if !unmodified {
            let (hook, ev) = match stat {
                Stat::Atk => (Hook::ModifyAtk, Ev::ModifyAtk),
                Stat::Def => (Hook::ModifyDef, Ev::ModifyDef),
                Stat::Spa => (Hook::ModifySpA, Ev::ModifySpA),
                Stat::Spd => (Hook::ModifySpD, Ev::ModifySpD),
                _ => (Hook::ModifySpe, Ev::ModifySpe),
            };
            // only an active holder's handlers run
            if self.s.sides[side].mons[slot].is_active {
                if self.s.pos_of((side, slot)).is_some() && self.any_handler(ev) {
                    let mut ctx = Ctx::new(Some((side, slot)), None, Eff::None);
                    if let R::Num(x) = self.run_event(ev, &mut ctx, R::Num(v as i32)) {
                        v = x.max(0) as u32;
                    }
                }
                run_field_hook(self.s, hook);
            }
        }
        if stat == Stat::Spe && v > 10000 {
            v = 10000;
        }
        v
    }

    /// Champions getActionSpeed: getStat('spe'), negated under Trick Room (no 13-bit wrap).
    pub fn action_speed(&mut self, side: usize, slot: usize) -> i32 {
        let v = self.get_stat(side, slot, Stat::Spe, false, false) as i32;
        if self.trick_room() {
            -v
        } else {
            v
        }
    }

    /// battle.updateSpeed: every active, non-fainted Pokémon
    pub fn update_speed(&mut self) {
        for (side, slot) in self.s.all_actives() {
            if !self.s.mon(side, slot).fainted {
                let v = self.action_speed(side, slot);
                self.s.sides[side].mons[slot].speed = v;
            }
        }
    }

    /// getActionSpeed for a queued action: priority (moves) and speed.
    pub(crate) fn resolve_speed(&mut self, a: &mut Action) {
        if a.kind == ActionKind::Move {
            let mut pr = a.mv.data().priority as i16;
            // the move's onModifyPriority: Grassy Glide on Grassy Terrain, for a grounded user
            if run_move_hook(self.s, a.mv, Hook::ModifyPriority) && a.mv == moves::GRASSYGLIDE && a.has_pokemon() {
                if self.terrain() == conds::GRASSYTERRAIN && self.grounded((a.side as usize, a.slot as usize)) {
                    pr += 1;
                }
            }
            // runEvent('ModifyPriority', pokemon, null, move, priority): Prankster, Gale Wings, Triage
            if a.has_pokemon() && self.any_handler(Ev::ModifyPriority) {
                let mut am = ActiveMove::new(if a.move_index == STRUGGLE { moves::STRUGGLE } else { a.mv });
                if a.move_index == RECHARGE {
                    // Showdown's 'recharge' is no move: its category is undefined, not Status
                    am.category = Category::Physical;
                }
                am.prankster = a.prankster;
                let mut ctx = Ctx::with_move(Some((a.side as usize, a.slot as usize)), None, &am);
                if let R::Num(x) = self.run_event_chain(Ev::ModifyPriority, &mut ctx, R::Num(pr as i32)) {
                    pr = x as i16;
                }
                if let Some(x) = ctx.am {
                    a.prankster = x.prankster;
                }
            }
            run_field_hook(self.s, Hook::ModifyPriority);
            a.priority = pr * 10 + a.frac as i16;
            // getActionSpeed's getTarget draws in doubles only for ModifyPriority handlers that never read it:
            // a moot draw (contract 11.7), not made
        }
        a.speed = if a.has_pokemon() { self.action_speed(a.side as usize, a.slot as usize) } else { 1 };
    }

    // ------------------------------------------------------------------------------------------ order

    /// speedSort of the queue: selection sort, ties shuffled through the outcome source.
    pub fn sort_queue(&mut self) {
        let n = self.s.queue.len as usize;
        let mut sorted = 0;
        while sorted + 1 < n {
            let mut next = [0usize; MAX_QUEUE];
            let mut nn = 1;
            next[0] = sorted;
            for i in sorted + 1..n {
                let delta = compare(&self.s.queue.list[next[0]], &self.s.queue.list[i]);
                if delta < 0 {
                    continue;
                }
                if delta > 0 {
                    nn = 1;
                    next[0] = i;
                } else {
                    next[nn] = i;
                    nn += 1;
                }
            }
            for (k, &idx) in next[..nn].iter().enumerate() {
                if idx != sorted + k {
                    self.s.queue.list.swap(sorted + k, idx);
                }
            }
            if nn > 1 {
                if self.s.active_n > 1 {
                    self.shuffle_queue(sorted, sorted + nn);
                } else {
                    self.shuffle_actions(sorted, sorted + nn);
                }
            }
            sorted += nn;
        }
    }

    /// Doubles: PRNG.shuffle of tied queue entries, drawn as one `shuffle` event.
    fn shuffle_queue(&mut self, start: usize, end: usize) {
        let items: Vec<String> = self.s.queue.list[start..end].iter().map(super::doubles::action_label).collect();
        let site = Site::new(Key::Shuffle, None);
        let perm = self.o.shuffle(&site, "action", &items);
        let old: Vec<Action> = self.s.queue.list[start..end].to_vec();
        for (k, &i) in perm.iter().enumerate() {
            self.s.queue.list[start + k] = old[i];
        }
    }

    fn shuffle_actions(&mut self, start: usize, end: usize) {
        if end - start == 2 {
            let a = self.s.queue.list[start].side;
            let b = self.s.queue.list[start + 1].side;
            if a != b && a != NO_SIDE && b != NO_SIDE {
                let site = Site::new(Key::SpeedTie, None);
                if self.o.tie(&site, a, b) == b {
                    self.s.queue.list.swap(start, start + 1);
                }
                return;
            }
        }
        // more than two tied actions, or two of one side
        self.s.unimpl.note(EffectRef::Move(MoveId::NONE), Hook::Other);
    }

    /// Showdown's speedSort of a list of entries with speeds (eachEvent, runSwitch), in place. Two entries
    /// of different sides that tie draw a `speedtie`; any other tie keeps its order without a draw and is
    /// recorded in `State::unimpl` (the battle is then not exact).
    fn speed_sort(&mut self, v: &mut Pks, speed: &[i32], spots: bool) {
        let n = v.len();
        if n < 2 {
            return;
        }
        if self.s.active_n > 1 {
            self.speed_sort_doubles(v, speed, spots);
            return;
        }
        if n == 2 {
            let (a, b) = (speed[0], speed[1]);
            let (x, y) = (v.as_slice()[0], v.as_slice()[1]);
            let swap = if a > b {
                false
            } else if b > a {
                true
            } else if x.0 != y.0 {
                let site = Site { effect: Effect::Pokemon, ..Site::new(Key::SpeedTie, None) };
                self.o.tie(&site, x.0 as u8, y.0 as u8) != x.0 as u8
            } else {
                self.s.unimpl.note(EffectRef::Move(MoveId::NONE), Hook::Other);
                false
            };
            if swap {
                v.as_mut_slice().swap(0, 1);
            }
            return;
        }
        // More than two: a stable sort by speed; ties are not drawn but recorded as unimplemented.
        let mut idx: Vec<usize> = (0..n).collect();
        idx.sort_by(|&i, &j| speed[j].cmp(&speed[i]));
        if idx.windows(2).any(|w| speed[w[0]] == speed[w[1]]) {
            self.s.unimpl.note(EffectRef::Move(MoveId::NONE), Hook::Other);
        }
        let old = *v;
        for (k, &i) in idx.iter().enumerate() {
            v.as_mut_slice()[k] = old.as_slice()[i];
        }
    }

    /// Doubles speedSort of Pokémon: selection sort by speed, every tie a `shuffle` of the tied Pokémon. With
    /// `spots`, the entries are (side, position).
    fn speed_sort_doubles(&mut self, v: &mut Pks, speed: &[i32], spots: bool) {
        let n = v.len();
        let mut sp: Vec<i32> = speed.to_vec();
        let mut sorted = 0;
        while sorted + 1 < n {
            let mut next = vec![sorted];
            for i in sorted + 1..n {
                let d = sp[i] - sp[next[0]];
                if d < 0 {
                    continue;
                }
                if d > 0 {
                    next = vec![i];
                } else {
                    next.push(i);
                }
            }
            for (k, &idx) in next.iter().enumerate() {
                if idx != sorted + k {
                    v.as_mut_slice().swap(sorted + k, idx);
                    sp.swap(sorted + k, idx);
                }
            }
            let moot = match self.moot_ev {
                Some(ev) if spots => {
                    let with = v.as_slice()[sorted..sorted + next.len()]
                        .iter()
                        .filter(|&&(s, x)| match (ev, self.s.at(s, x)) {
                            (Some(e), Some(q)) => self.has_event_handlers(e, q),
                            _ => false,
                        })
                        .count();
                    with <= 1
                }
                _ => false,
            };
            if next.len() > 1 && !moot {
                let end = sorted + next.len();
                let items: Vec<String> = v.as_slice()[sorted..end]
                    .iter()
                    .map(|&(s, x)| {
                        let slot = if spots { self.s.sides[s].slot_at(x).unwrap_or(0) } else { x };
                        mon_id(s as u8, slot as u8)
                    })
                    .collect();
                let site = Site::new(Key::Shuffle, None);
                let perm = self.o.shuffle(&site, "pokemon", &items);
                let old: Vec<(usize, usize)> = v.as_slice()[sorted..end].to_vec();
                for (k, &i) in perm.iter().enumerate() {
                    v.as_mut_slice()[sorted + k] = old[i];
                }
            }
            sorted += next.len();
        }
    }

    /// The active Pokémon, fainted ones included, in battle.speedOrder (runSwitch).
    fn switch_speed_order(&mut self) -> Pks {
        let mut v = self.s.all_actives();
        let mut sp = [0i32; SIDES * MAX_ACTIVE];
        for (k, p) in v.iter().enumerate() {
            sp[k] = self.mon_at(p).speed;
        }
        let n = v.len();
        self.speed_sort(&mut v, &sp[..n], false);
        v
    }

    /// The positions of the active, non-fainted Pokémon in eachEvent's speed order (a tie draws), as
    /// (side, position): a caller reads who stands there when it gets to it. In doubles a tie in which at
    /// most one Pokémon has a handler for `ev` is moot and not drawn (contract 11.7).
    pub fn speed_order_for(&mut self, ev: Option<Ev>) -> Pks {
        self.moot_ev = Some(ev);
        let v = self.speed_order();
        self.moot_ev = None;
        v
    }

    /// The positions of the active, non-fainted Pokémon in speed order, as `speed_order_for` gives them
    /// without a moot event (every tie is drawn).
    pub fn speed_order(&mut self) -> Pks {
        let mut v = Pks::default();
        let mut sp = [0i32; SIDES * MAX_ACTIVE];
        for side in 0..SIDES {
            for pos in 0..MAX_ACTIVE {
                if let Some(p) = self.s.at(side, pos) {
                    if !self.mon_at(p).fainted {
                        sp[v.len()] = self.mon_at(p).speed;
                        v.push((side, pos));
                    }
                }
            }
        }
        let n = v.len();
        self.speed_sort(&mut v, &sp[..n], true);
        v
    }

    /// eachEvent: runs a hook on each active Pokémon in speed order.
    pub fn each_event(&mut self, hook: Hook) {
        let ev = if hook == Hook::Update { Some(Ev::Update) } else { None };
        for (side, pos) in self.speed_order_for(ev) {
            run_field_hook(self.s, hook);
            // commanding's onBeforeTurn: Tatsugiri inside Dondozo does nothing this turn
            if hook == Hook::BeforeTurn {
                if let Some(p) = self.s.at(side, pos) {
                    if self.pos_has_vol(p, conds::COMMANDING) {
                        self.cancel_action(p.0 as u8, p.1 as u8);
                    }
                }
            }
            if hook == Hook::Update && self.any_handler(Ev::Update) {
                let Some(p) = self.s.at(side, pos) else { continue };
                let mut ctx = Ctx::new(Some(p), None, Eff::None);
                self.run_event(Ev::Update, &mut ctx, R::True);
            }
        }
    }

    /// queue.insertChoice: puts an action where it would have sorted, without re-sorting the rest.
    fn insert_choice(&mut self, mut a: Action) {
        if a.has_pokemon() {
            let (side, slot) = (a.side as usize, a.slot as usize);
            let v = self.action_speed(side, slot);
            self.s.sides[side].mons[slot].speed = v;
        }
        self.resolve_speed(&mut a);
        self.insert_resolved(&[a]);
    }

    /// The insertion step of insertChoice for actions already resolved (all at the first one's place).
    fn insert_resolved(&mut self, acts: &[Action]) {
        let a = acts[0];
        let mut first = None;
        let mut last = None;
        for (i, cur) in self.s.queue.as_slice().iter().enumerate() {
            let c = compare(&a, cur);
            if c <= 0 && first.is_none() {
                first = Some(i);
            }
            if c < 0 {
                last = Some(i);
                break;
            }
        }
        let index = match first {
            None => self.s.queue.len as usize,
            Some(f) => {
                let l = last.unwrap_or(self.s.queue.len as usize);
                if f == l {
                    f
                } else if self.s.active_n > 1 {
                    // insertChoice's random(first, last + 1): how many tied actions it goes after
                    let among: Vec<String> = self.s.queue.list[f..l].iter().map(super::doubles::action_label).collect();
                    let site = Site::new(Key::Insert, None);
                    f + self.o.insert(&site, &super::doubles::action_label(&a), &among)
                } else if l + 1 - f == 2 && a.side != self.s.queue.list[f].side && a.side != NO_SIDE {
                    let site = Site { effect: Effect::Insert, ..Site::new(Key::SpeedTie, None) };
                    let mine = a.side;
                    if self.o.tie(&site, mine, self.s.queue.list[f].side) == mine {
                        f
                    } else {
                        f + 1
                    }
                } else {
                    self.s.unimpl.note(EffectRef::Move(MoveId::NONE), Hook::Other);
                    f
                }
            }
        };
        for (k, x) in acts.iter().enumerate() {
            self.s.queue.insert(index + k, *x);
        }
    }

    /// queue.cancelAction(pokemon): every action of the Pokémon but its runSwitch
    pub(crate) fn cancel_action(&mut self, side: u8, slot: u8) {
        let mut i = 0;
        while i < self.s.queue.len as usize {
            let a = self.s.queue.list[i];
            if a.side == side && a.slot == slot && a.kind != ActionKind::RunSwitch {
                self.s.queue.remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// The targetLoc of a move action: a locked move keeps the last one (lastMoveTargetLoc; a two-turn move
    /// the foe's), any other is resolved by getRandomTarget.
    fn action_tloc(&self, p: Pk, mv: MoveId, locked: bool) -> i8 {
        if locked {
            if self.pos_has_vol(p, conds::TWOTURNMOVE) {
                return 1;
            }
            return self.mon_at(p).last_move_tloc;
        }
        let mut t = mv.data().target;
        if mv == moves::CURSE && !self.has_type_pk(p, Type::Ghost) {
            t = Target::Self_;
        }
        match t {
            Target::Self_ | Target::All | Target::AllySide | Target::AllyTeam | Target::AdjacentAllyOrSelf => -1,
            Target::AdjacentAlly => 0,
            _ => 1,
        }
    }

    /// The actions resolveAction makes of a move choice: the turn-start callbacks of the move, the Mega
    /// Evolution, then the move.
    pub(crate) fn move_actions(&mut self, p: Pk, index: u8, mv: MoveId, mega: bool, tloc: i8) -> ([Action; 4], usize) {
        let (side, slot) = (p.0, p.1 as u8);
        let base = Action { side: side as u8, slot, ..Default::default() };
        let mut out = [Action::default(); 4];
        let mut n = 0;
        let h = mv.data().handlers;
        let doubles = self.s.active_n > 1 && index != RECHARGE;
        let mut tloc = tloc;
        // doubles: resolveAction of the turn-start callbacks draws their own random target (Counter's when no
        // location was chosen, Focus Punch's and Beak Blast's always)
        if doubles && h.contains(&"beforeTurnCallback") && tloc == 0 {
            self.queue_target(p, mv, false);
        }
        if doubles && h.contains(&"priorityChargeCallback") {
            self.queue_target(p, mv, false);
        }
        if h.contains(&"priorityChargeCallback") {
            let mut x = Action { kind: ActionKind::PriorityChargeMove, order: order::PRIORITY_CHARGE, mv, ..base };
            self.resolve_speed(&mut x);
            out[n] = x;
            n += 1;
        }
        if mega {
            let mut m = Action { kind: ActionKind::MegaEvo, order: order::MEGA_EVO, ..base };
            self.resolve_speed(&mut m);
            out[n] = m;
            n += 1;
        }
        if h.contains(&"beforeTurnCallback") {
            let mut x = Action { kind: ActionKind::BeforeTurnMove, order: order::BEFORE_TURN_MOVE, mv, ..base };
            self.resolve_speed(&mut x);
            out[n] = x;
            n += 1;
        }
        run_field_hook(self.s, Hook::FractionalPriority);
        // runEvent('FractionalPriority', pokemon, null, move, 0): Quick Draw, Mycelium Might, Stall, in tenths
        let mut frac = 0i8;
        if self.any_handler(Ev::FractionalPriority) {
            let mut am = ActiveMove::new(if index == STRUGGLE { moves::STRUGGLE } else { mv });
            if index == RECHARGE {
                am.category = Category::Physical;
            }
            let mut ctx = Ctx::with_move(Some((side, slot as usize)), None, &am);
            if let R::Num(x) = self.run_event_chain(Ev::FractionalPriority, &mut ctx, R::Num(0)) {
                frac = x as i8;
            }
        }
        if doubles && tloc == 0 {
            tloc = self.queue_target(p, mv, false);
        }
        // originalTarget: the Pokémon at targetLoc now
        let orig_target = self.s.at_loc((side, slot as usize), tloc).map(pk_code).unwrap_or(NO_MON);
        let curse_self = mv == moves::CURSE && !self.has_type_pk((side, slot as usize), Type::Ghost);
        let mut a = Action { kind: ActionKind::Move, order: order::MOVE, move_index: index, mv, mega, frac, tloc, orig_target, curse_self, ..base };
        self.resolve_speed(&mut a);
        out[n] = a;
        n += 1;
        (out, n)
    }

    /// queue.changeAction(pokemon, move): Encore replacing a queued move
    pub fn change_action_move(&mut self, p: Pk, mv: MoveId) {
        self.cancel_action(p.0 as u8, p.1 as u8);
        let index = self.mon_at(p).moves().iter().position(|ms| ms.id == mv).map(|i| i as u8).unwrap_or(NOSLOT);
        let v = self.action_speed(p.0, p.1);
        self.s.sides[p.0].mons[p.1].speed = v;
        // doubles: no targetLoc, so resolveAction draws the callbacks' targets first, then the move's
        let tloc = if self.s.active_n > 1 { 0 } else { self.action_tloc(p, mv, false) };
        let (acts, n) = self.move_actions(p, index, mv, false, tloc);
        // insertChoice splices the resolved actions in together, where the first one sorts
        self.insert_resolved(&acts[..n]);
    }

    /// queue.prioritizeAction of a new move action (Instruct): order 3, at the front
    pub fn prioritize_move(&mut self, p: Pk, mv: MoveId, index: u8) {
        let tloc = match self.mon_at(p).last_move_tloc {
            0 => self.action_tloc(p, mv, false),
            t => t,
        };
        let (acts, _) = self.move_actions(p, index, mv, false, tloc);
        // resolveAction(...)[0]: the first action (a turn-start callback when the move has one)
        let mut a = acts[0];
        a.order = 3;
        self.s.queue.insert(0, a);
    }

    // ------------------------------------------------------------------------------------------ choices

    /// battle.commitChoices with a choice per position (doubles).
    pub fn commit_positions(&mut self, choices: [Option<[super::doubles::PosChoice; MAX_ACTIVE]>; SIDES]) {
        self.update_speed();
        // the Mega forms chosen this turn count for the moot rule of queue-time targets (contract 11.7)
        self.mega_abilities = [AbilityId::NONE; SIDES * MAX_ACTIVE];
        for side in 0..SIDES {
            if let Some(cs) = choices[side] {
                for pos in 0..self.s.active_n as usize {
                    if let (super::doubles::PosChoice::Move { mega: true, .. }, Some(slot)) = (cs[pos], self.s.sides[side].slot_at(pos)) {
                        if let Some(f) = self.s.sides[side].mons[slot].can_mega {
                            self.mega_abilities[side * MAX_ACTIVE + pos] = f.data().abilities[0];
                        }
                    }
                }
            }
        }
        let old = self.s.queue;
        self.s.queue.clear();
        for side in 0..SIDES {
            if let Some(cs) = choices[side] {
                for pos in 0..self.s.active_n as usize {
                    self.add_pos_choice(side, pos, cs[pos]);
                }
            }
        }
        self.s.request = Request::Wait;
        for side in &mut self.s.sides {
            side.request = Request::Wait;
        }
        self.sort_queue();
        for a in old.as_slice() {
            self.s.queue.push(*a);
        }
        self.turn_loop();
    }

    /// side.choice.actions -> queue.addChoice for one position (resolveAction), doubles.
    fn add_pos_choice(&mut self, side: usize, pos: usize, c: super::doubles::PosChoice) {
        use super::doubles::PosChoice;
        let Some(slot) = self.s.sides[side].slot_at(pos) else { return };
        let p = (side, slot);
        let base = Action { side: side as u8, slot: slot as u8, ..Default::default() };
        match c {
            PosChoice::Pass => {}
            PosChoice::Move { index, mega, target } => {
                let lock = self.locked_move(p);
                let (index, mv) = match lock {
                    Some(m) if m.is_none() => (RECHARGE, MoveId::NONE),
                    Some(m) => {
                        let i = self.mon_at(p).moves().iter().position(|ms| ms.id == m).map(|i| i as u8).unwrap_or(NOSLOT);
                        (i, m)
                    }
                    None => {
                        let mon = self.mon_at(p);
                        let mv = if index == STRUGGLE { moves::STRUGGLE } else { mon.moves[index as usize].id };
                        (index, mv)
                    }
                };
                let mega = mega && index != STRUGGLE && index != RECHARGE;
                // a locked move keeps the last target location, or the two-turn move's own targetLoc
                let tloc = match (lock, self.pos_vol(p, conds::TWOTURNMOVE).map(|v| v.data)) {
                    (Some(_), Some(tl)) if tl != 0 => tl,
                    (Some(_), _) => self.mon_at(p).last_move_tloc,
                    _ => target,
                };
                let curse_self = mv == moves::CURSE && !self.has_type_pk(p, Type::Ghost);
                let (mut acts, n) = self.move_actions(p, index, mv, mega, tloc);
                for a in acts[..n].iter_mut() {
                    a.curse_self = curse_self && a.kind == ActionKind::Move;
                }
                for a in &acts[..n] {
                    self.s.queue.push(*a);
                }
            }
            PosChoice::Switch(target) if self.s.request == Request::Switch && self.slot_cond(side, pos, conds::REVIVALBLESSING).is_some() => {
                self.mon_at_mut(p).switch_flag = false;
                let mut a = Action { kind: ActionKind::RevivalBlessing, order: order::REVIVAL_BLESSING, target, ..base };
                self.resolve_speed(&mut a);
                self.s.queue.push(a);
            }
            PosChoice::Switch(target) => {
                let insta = self.s.request == Request::Switch;
                let kind = if insta { ActionKind::InstaSwitch } else { ActionKind::Switch };
                let ord = if insta { order::INSTASWITCH } else { order::SWITCH };
                let m = self.mon_at_mut(p);
                let src = if m.switch_flag { m.switch_flag_move } else { MoveId::NONE };
                m.switch_flag = false;
                m.switch_flag_move = MoveId::NONE;
                let mut a = Action { kind, order: ord, target, source_effect: src, ..base };
                self.resolve_speed(&mut a);
                self.s.queue.push(a);
            }
        }
    }

    /// resolveAction's getRandomTarget for a move action without a location (doubles): its location. A pick
    /// that is drawn again at use and read by no one is moot (contract 11.7) and not drawn; `real` forces it.
    fn queue_target(&mut self, p: Pk, mv: MoveId, real: bool) -> i8 {
        let mut t = mv.data().target;
        if mv == moves::CURSE && !self.has_type_pk(p, Type::Ghost) {
            t = Target::Self_;
        }
        let redraws = matches!(t, Target::RandomNormal | Target::AllAdjacent | Target::AllAdjacentFoes | Target::FoeSide | Target::Allies);
        let pick = if !real && redraws && !mv.data().tracks_target && !self.stalwart_in_play() {
            let f = self.s.foes(p, false);
            if t == Target::Allies || f.is_empty() { Some(p) } else { f.first() }
        } else {
            self.get_random_target_d(p, mv, t)
        };
        pick.and_then(|x| self.s.loc_of(p, x)).unwrap_or(0)
    }

    /// A Pokémon on the field has Stalwart or Propeller Tail, or the Mega form `extra` (a choice this turn) has.
    fn stalwart_in_play(&self) -> bool {
        let tracks = |a: AbilityId| a == abilities::STALWART || a == abilities::PROPELLERTAIL;
        if self.mega_abilities.iter().any(|&a| tracks(a)) {
            return true;
        }
        self.s.all_actives().iter().any(|q| !self.mon_at(q).fainted && tracks(self.mon_at(q).ability))
    }

    /// battle.getRandomTarget (doubles): the user for its own side's moves, a random adjacent ally for
    /// adjacentAlly, else a random foe with HP left. A pick among two or more draws `target`.
    pub fn get_random_target_d(&mut self, user: Pk, mv: MoveId, t: Target) -> Option<Pk> {
        match t {
            Target::Self_ | Target::All | Target::AllySide | Target::AllyTeam | Target::AdjacentAllyOrSelf => Some(user),
            Target::AdjacentAlly => {
                let c = self.s.adjacent_allies(user);
                self.pick_target(user, mv, c)
            }
            _ => {
                let c = self.s.foes(user, false);
                if c.is_empty() {
                    // randomFoe() || foe.active[0]
                    return self.s.at(1 - user.0, 0);
                }
                // Champions (Showdown fa76963): never a commanding Tatsugiri. Provisional (Showdown 8a85ddd):
                // with no other foe the move has no target (Showdown's sample of an empty list throws).
                let mut f = Pks::default();
                for q in c {
                    if !self.pos_has_vol(q, conds::COMMANDING) {
                        f.push(q);
                    }
                }
                self.pick_target(user, mv, f)
            }
        }
    }

    fn pick_target(&mut self, user: Pk, mv: MoveId, c: Pks) -> Option<Pk> {
        match c.len() {
            0 => None,
            1 => c.first(),
            _ => {
                // a recharge turn's target is drawn under the name Showdown gives the turn
                let (m, name) = if mv.is_none() { (None, Some("recharge")) } else { (Some(mv), None) };
                let site = Site { mv: m, mv_name: name, slot: Some(user.1 as u8), ..Site::new(Key::Target, Some(user.0 as u8)) };
                let cands: Vec<(u8, u8)> = c.iter().map(|(a, b)| (a as u8, b as u8)).collect();
                let i = self.o.target(&site, &cands);
                Some(c.as_slice()[i])
            }
        }
    }

    /// battle.getTarget (doubles, Champions): the Pokémon at the chosen location while it fits the move, has
    /// not fainted and is not a commanding Tatsugiri, else a random target.
    ///
    /// Provisional (Showdown 8a85ddd): the redirection away from a commanding Tatsugiri is the Champions
    /// mod's (Showdown fa76963).
    pub fn get_target_d(&mut self, user: Pk, mv: MoveId, t: Target, loc: i8, orig: Option<Pk>) -> Option<Pk> {
        let d = mv.data();
        let tracks = d.tracks_target || self.has_ability(user, abilities::STALWART) || self.has_ability(user, abilities::PROPELLERTAIL);
        if tracks {
            if let Some(o) = orig {
                if self.mon_at(o).is_active && !self.pos_has_vol(o, conds::COMMANDING) {
                    return Some(o);
                }
            }
        }
        if d.smart_target {
            if let Some(c) = self.s.at_loc(user, loc) {
                if !self.mon_at(c).fainted && !self.pos_has_vol(c, conds::COMMANDING) {
                    return Some(c);
                }
            }
            return self.get_random_target_d(user, mv, t);
        }
        let self_loc = self.s.loc_of(user, user).unwrap_or(-1);
        if matches!(t, Target::AdjacentAlly | Target::Any | Target::Normal) && loc == self_loc
            && !self.has_vol(user, conds::TWOTURNMOVE)
        {
            return if d.has_flag(flag::FUTUREMOVE) { Some(user) } else { None };
        }
        let pos = self.s.pos_of(user).unwrap_or(0);
        if t != Target::RandomNormal && self.s.valid_target_loc(pos, loc, t) {
            if let Some(x) = self.s.at_loc(user, loc) {
                let out = self.mon_at(x).fainted || self.pos_has_vol(x, conds::COMMANDING);
                if out {
                    if x.0 == user.0 {
                        if t == Target::AdjacentAllyOrSelf {
                            return Some(user);
                        }
                        return Some(x);
                    }
                } else {
                    return Some(x);
                }
            }
        }
        self.get_random_target_d(user, mv, t)
    }

    /// battle.commitChoices: the new actions are sorted and run before what was left of the turn.
    pub fn commit(&mut self, choices: [Option<super::options::Choice>; 2]) {
        self.update_speed();
        let old = self.s.queue;
        self.s.queue.clear();
        for side in 0..SIDES {
            if let Some(c) = choices[side] {
                self.add_choice(side, c);
            }
        }
        self.s.request = Request::Wait;
        for side in &mut self.s.sides {
            side.request = Request::Wait;
        }
        self.sort_queue();
        for a in old.as_slice() {
            self.s.queue.push(*a);
        }
        self.turn_loop();
    }

    fn add_choice(&mut self, side: usize, c: super::options::Choice) {
        use super::options::Choice;
        let slot = self.s.sides[side].single_slot() as u8;
        let base = Action { side: side as u8, slot, ..Default::default() };
        let p = (side, slot as usize);
        match c {
            Choice::Move { index, mega } => {
                // a locked Pokémon uses its locked move whatever was chosen (side.chooseMove)
                let lock = self.locked_move(p);
                let (index, mv) = match lock {
                    Some(m) if m.is_none() => (RECHARGE, MoveId::NONE),
                    Some(m) => {
                        let i = self.mon_at(p).moves().iter().position(|ms| ms.id == m).map(|i| i as u8).unwrap_or(NOSLOT);
                        (i, m)
                    }
                    None => {
                        let mon = self.mon_at(p);
                        let mv = if index == STRUGGLE { moves::STRUGGLE } else { mon.moves[index as usize].id };
                        (index, mv)
                    }
                };
                let mega = mega && index != STRUGGLE && index != RECHARGE;
                let tloc = self.action_tloc(p, mv, lock.is_some());
                let (acts, n) = self.move_actions(p, index, mv, mega, tloc);
                for a in &acts[..n] {
                    self.s.queue.push(*a);
                }
            }
            Choice::Switch(target) if self.s.request == Request::Switch && self.slot_cond(side, self.pos_or_first(p), conds::REVIVALBLESSING).is_some() => {
                // side.chooseSwitch under Revival Blessing: the choice names a fainted Pokémon
                self.mon_at_mut(p).switch_flag = false;
                let mut a = Action { kind: ActionKind::RevivalBlessing, order: order::REVIVAL_BLESSING, target, ..base };
                self.resolve_speed(&mut a);
                self.s.queue.push(a);
            }
            Choice::Switch(target) => {
                let insta = self.s.request == Request::Switch;
                let kind = if insta { ActionKind::InstaSwitch } else { ActionKind::Switch };
                let ord = if insta { order::INSTASWITCH } else { order::SWITCH };
                let m = self.mon_at_mut(p);
                let src = if m.switch_flag { m.switch_flag_move } else { MoveId::NONE };
                m.switch_flag = false;
                m.switch_flag_move = MoveId::NONE;
                let mut a = Action { kind, order: ord, target, source_effect: src, ..base };
                self.resolve_speed(&mut a);
                self.s.queue.push(a);
            }
        }
    }

    // ------------------------------------------------------------------------------------------ turn

    /// battle.turnLoop
    pub fn turn_loop(&mut self) {
        if !self.s.mid_turn {
            self.insert_choice(Action { kind: ActionKind::BeforeTurn, order: order::BEFORE_TURN, side: NO_SIDE, ..Default::default() });
            self.s.queue.push(Action { kind: ActionKind::Residual, order: order::RESIDUAL, side: NO_SIDE, speed: 1, ..Default::default() });
            self.s.mid_turn = true;
        }
        while let Some(a) = self.s.queue.shift() {
            self.run_action(a);
            if self.s.request != Request::Wait || self.s.ended {
                return;
            }
        }
        self.end_turn();
        self.s.mid_turn = false;
        self.s.queue.clear();
    }

    fn run_action(&mut self, a: Action) {
        let mut residual_check = false;
        let mut residual_hp: [Option<(Pk, u16)>; SIDES * MAX_ACTIVE] = [None; SIDES * MAX_ACTIVE];
        let orig_hp = if a.has_pokemon() { self.s.mon(a.side as usize, a.slot as usize).hp } else { 0 };
        match a.kind {
            ActionKind::Start => {
                for side in 0..SIDES {
                    if self.s.sides[side].pokemon_left > 0 {
                        self.s.sides[side].pokemon_left = self.s.team_n;
                    }
                }
                // the leads: brought slot i into position i
                for side in 0..SIDES {
                    for pos in 0..self.s.active_n as usize {
                        self.switch_in(side, pos, pos, MoveId::NONE, false);
                    }
                }
                self.s.mid_turn = true;
            }
            ActionKind::Move => {
                let m = self.s.mon(a.side as usize, a.slot as usize);
                if !m.is_active || m.fainted {
                    return;
                }
                self.run_move(a);
            }
            ActionKind::BeforeTurnMove | ActionKind::PriorityChargeMove => {
                let m = self.s.mon(a.side as usize, a.slot as usize);
                if !m.is_active || m.fainted {
                    return;
                }
                let p = (a.side as usize, a.slot as usize);
                if a.kind == ActionKind::BeforeTurnMove {
                    self.move_before_turn(p, a.mv);
                } else {
                    self.move_priority_charge(p, a.mv);
                }
            }
            ActionKind::MegaEvo => self.run_mega_evo(a.side as usize, a.slot as usize),
            ActionKind::Switch | ActionKind::InstaSwitch => {
                if self.logging() {
                    // a chosen switch or a pivot move's; not Baton Pass, Shed Tail, a faint or an item's or
                    // ability's switch (Eject Button, Emergency Exit)
                    let src = a.source_effect;
                    self.withdraw_next = if a.kind == ActionKind::Switch {
                        Some(None)
                    } else if !src.is_none() && matches!(src.data().self_switch, SelfSwitch::Yes) {
                        Some(Some(src))
                    } else {
                        None
                    };
                }
                let pos = self.pos_or_first((a.side as usize, a.slot as usize));
                self.switch_in(a.side as usize, pos, a.target as usize, a.source_effect, false);
                self.withdraw_next = None;
            }
            ActionKind::RunSwitch => self.run_switch(a.side as usize, a.slot as usize),
            ActionKind::RevivalBlessing => self.revive((a.side as usize, a.slot as usize), a.target as usize),
            ActionKind::BeforeTurn => self.each_event(Hook::BeforeTurn),
            ActionKind::Residual => {
                self.clear_active(true);
                self.update_speed();
                for (k, p) in self.s.all_actives().iter().enumerate() {
                    let m = self.mon_at(p);
                    if m.is_active {
                        residual_hp[k] = Some((p, m.hp));
                    }
                }
                self.residual();
                residual_check = true;
            }
        }

        // phazing (Roar, Dragon Tail)
        for side in 0..SIDES {
            for pos in 0..MAX_ACTIVE {
                let Some(p) = self.s.at(side, pos) else { continue };
                if self.mon_at(p).force_switch_flag {
                    if self.mon_at(p).hp > 0 {
                        self.drag_in(side, pos);
                    }
                    // the flag of the Pokémon there now
                    if let Some(q) = self.s.at(side, pos) {
                        self.mon_at_mut(q).force_switch_flag = false;
                    }
                }
            }
        }
        self.clear_active(false);

        self.resolve_faints(false, true, true);
        if self.s.ended {
            return;
        }
        let next = self.s.queue.peek().map(|x| x.kind);
        if next.is_none() {
            self.check_fainted();
        }
        if a.kind != ActionKind::Start && next != Some(ActionKind::InstaSwitch) {
            self.each_event(Hook::Update);
            if residual_check {
                run_field_hook(self.s, Hook::EmergencyExit);
                for x in residual_hp {
                    if let Some((p, hp)) = x {
                        self.emergency_exit(p, None, hp);
                    }
                }
            }
        }
        if a.kind == ActionKind::RunSwitch {
            run_field_hook(self.s, Hook::EmergencyExit);
            self.emergency_exit((a.side as usize, a.slot as usize), None, orig_hp);
        }

        let mut switches = [false; SIDES * MAX_ACTIVE];
        let spots = self.s.all_actives();
        for (k, p) in spots.iter().enumerate() {
            switches[k] = self.mon_at(p).switch_flag;
        }
        for (k, p) in spots.iter().enumerate() {
            let side = p.0;
            if switches[k] && !self.can_switch(side) {
                // the request after Revival Blessing stays: it picks a fainted Pokémon
                if self.slot_cond(side, self.pos_or_first(p), conds::REVIVALBLESSING).is_some() {
                    continue;
                }
                let m = self.mon_at_mut(p);
                m.switch_flag = false;
                m.switch_flag_move = MoveId::NONE;
                switches[k] = false;
            } else if switches[k] {
                let m = self.mon_at(p);
                if m.hp > 0 && m.switch_flag && m.switch_flag_move != moves::REVIVALBLESSING {
                    self.run_pursuit_activation(p);
                    if self.s.ended {
                        return;
                    }
                }
            }
        }
        if switches.iter().any(|x| *x) {
            self.make_request(Request::Switch);
            return;
        }

        if self.s.queue.peek().map(|x| x.kind) == Some(ActionKind::Move) {
            self.update_speed();
            for i in 0..self.s.queue.len as usize {
                let mut q = self.s.queue.list[i];
                if q.has_pokemon() {
                    self.resolve_speed(&mut q);
                    self.s.queue.list[i] = q;
                }
            }
            self.sort_queue();
        }
    }

    /// battle.checkFainted: fainted actives must be replaced when their side can switch.
    fn check_fainted(&mut self) {
        for side in 0..SIDES {
            if !self.can_switch(side) {
                continue;
            }
            for p in self.s.actives(side) {
                if self.mon_at(p).fainted {
                    let m = self.mon_at_mut(p);
                    // status 'fnt'
                    m.status = Status::None;
                    m.switch_flag = true;
                }
            }
        }
    }

    /// battle.canSwitch: a benched Pokémon that has not fainted and is not already queued to switch in
    pub fn can_switch(&self, side: usize) -> bool {
        let sd = &self.s.sides[side];
        let queued = |i: usize| {
            self.s.queue.as_slice().iter().any(|a| {
                matches!(a.kind, ActionKind::Switch | ActionKind::InstaSwitch) && a.side as usize == side && a.target as usize == i
            })
        };
        sd.pokemon_left > 0 && (0..self.s.team_n as usize).any(|i| sd.pos_of_slot(i).is_none() && !sd.mons[i].fainted && !queued(i))
    }

    /// battle.makeRequest: sets the battle's request and each side's (a side with nothing to do waits).
    pub fn make_request(&mut self, kind: Request) {
        self.s.request = kind;
        for side in 0..SIDES {
            let flag = self.s.actives(side).iter().any(|p| self.s.mon(p.0, p.1).switch_flag);
            let sd = &mut self.s.sides[side];
            sd.revealed = 0;
            sd.request = match kind {
                Request::Move if sd.pokemon_left > 0 => Request::Move,
                Request::Switch if sd.pokemon_left > 0 && flag => Request::Switch,
                Request::TeamPreview => Request::TeamPreview,
                _ => Request::Wait,
            };
        }
        if kind == Request::Move {
            // getMoveRequestData: a locked Pokémon is trapped
            for side in 0..SIDES {
                if self.s.sides[side].request != Request::Move {
                    continue;
                }
                for p in self.s.actives(side) {
                    if self.locked_move(p).is_some() {
                        let m = self.mon_at_mut(p);
                        m.trapped = true;
                        m.trap_hidden = false;
                    }
                }
            }
        }
    }

    /// The flags a turn start sets on each active Pokemon (trapped, the DisableMove pass), as `end_turn`
    /// sets them, for a State built from outside that has not run a turn start. Nothing is drawn.
    pub fn turn_start_flags(&mut self) {
        for p in self.s.all_actives() {
            {
                let m = self.mon_at_mut(p);
                for ms in m.moves.iter_mut() {
                    ms.disabled = false;
                    ms.disabled_hidden = false;
                }
            }
            let mut ctx = Ctx::new(Some(p), None, Eff::None);
            self.run_event(Ev::DisableMove, &mut ctx, R::True);
            run_field_hook(self.s, Hook::DisableMove);
            self.disable_move_pass(p);
            {
                let m = self.mon_at_mut(p);
                m.trapped = false;
                m.trap_hidden = false;
            }
            let mut ctx = Ctx::new(Some(p), None, Eff::None);
            self.run_event(Ev::TrapPokemon, &mut ctx, R::True);
            run_field_hook(self.s, Hook::TrapPokemon);
            run_field_hook(self.s, Hook::MaybeTrapPokemon);
        }
        self.make_request(Request::Move);
    }

    /// The move-slot part of a turn start's DisableMove pass (Fake Out, moves that cannot be used twice).
    fn disable_move_pass(&mut self, p: Pk) {
        let nm = self.mon_at(p).nmoves as usize;
        for i in 0..nm {
            let id = self.mon_at(p).moves[i].id;
            if id == moves::FAKEOUT || id == moves::FIRSTIMPRESSION || id == moves::LASTRESORT {
                self.move_disable_move(p, id);
            } else {
                run_move_hook(self.s, id, Hook::DisableMove);
            }
            let m = self.mon_at_mut(p);
            if id.data().has_flag(flag::CANTUSETWICE) && m.last_move == id {
                m.moves[i].disabled = true;
            }
        }
    }

    /// battle.endTurn
    fn end_turn(&mut self) {
        self.s.turn += 1;
        for p in self.s.all_actives() {
            let turn = self.s.turn;
            {
                let m = self.mon_at_mut(p);
                m.move_this_turn = MoveId::NONE;
                m.newly_switched = false;
                m.move_last_turn_result = m.move_this_turn_result;
                m.move_this_turn_result = MoveResult::Undefined;
                if turn != 1 {
                    m.used_item_this_turn = false;
                    m.stats_raised_this_turn = false;
                    m.stats_lowered_this_turn = false;
                    m.hurt_this_turn = None;
                }
                for ms in m.moves.iter_mut() {
                    ms.disabled = false;
                    ms.disabled_hidden = false;
                }
            }
            let mut ctx = Ctx::new(Some(p), None, Eff::None);
            self.run_event(Ev::DisableMove, &mut ctx, R::True);
            run_field_hook(self.s, Hook::DisableMove);
            self.disable_move_pass(p);
            // attackedBy: entries of attackers still in play stay, for earlier turns
            {
                let mut keep = [Attack::default(); MAX_ATTACKS];
                let mut n = 0;
                let m = self.mon_at(p);
                let (atts, na) = (m.attacked, m.nattacked as usize);
                for &a in &atts[..na] {
                    if pk_of(a.source).map_or(false, |s| self.is_active_pk(s)) {
                        keep[n] = Attack { this_turn: false, ..a };
                        n += 1;
                    }
                }
                let m = self.mon_at_mut(p);
                m.attacked = keep;
                m.nattacked = n as u8;
            }
            {
                let m = self.mon_at_mut(p);
                m.trapped = false;
                m.trap_hidden = false;
            }
            let mut ctx = Ctx::new(Some(p), None, Eff::None);
            self.run_event(Ev::TrapPokemon, &mut ctx, R::True);
            run_field_hook(self.s, Hook::TrapPokemon);
            run_field_hook(self.s, Hook::MaybeTrapPokemon);
            if self.mon_at(p).fainted {
                continue;
            }
            self.mon_at_mut(p).active_turns += 1;
        }
        for sd in &mut self.s.sides {
            sd.fainted_last_turn = sd.fainted_this_turn;
            sd.fainted_this_turn = false;
        }
        if self.s.turn > 1000 {
            self.win(None);
            return;
        }
        let turn = self.s.turn;
        self.row(Row::Turn(turn));
        self.make_request(Request::Move);
    }

    // ------------------------------------------------------------------------------------------ switching

    /// battleActions.switchIn of team slot `slot` into position `pos`; `source` is the switch's
    /// sourceEffect (a pivot move), NONE otherwise
    pub fn switch_in(&mut self, side: usize, pos: usize, slot: usize, source: MoveId, is_drag: bool) -> bool {
        if self.s.sides[side].mons[slot].is_active {
            return false;
        }
        let prev = self.s.sides[side].slot_at(pos);
        let had_active = prev.is_some();
        let old = prev.unwrap_or(0);
        if had_active && self.s.sides[side].mons[old].hp > 0 {
            if let Some(pivot) = self.withdraw_next.take() {
                self.row(Row::Withdraw { p: (side as u8, old as u8), pivot });
            }
            self.s.sides[side].mons[old].being_called_back = true;
            let copy = if source.is_none() { SelfSwitch::No } else { source.data().self_switch };
            if !is_drag {
                self.run_pursuit_activation((side, old));
                if self.s.ended {
                    return false;
                }
            }
            run_field_hook(self.s, Hook::SwitchOut);
            if self.any_handler(Ev::SwitchOut) {
                let mut ctx = Ctx::new(Some((side, old)), None, Eff::None);
                self.run_event(Ev::SwitchOut, &mut ctx, R::True);
            }
            if self.s.sides[side].mons[old].hp == 0 {
                return false;
            }
            self.mon_hook((side, old), Hook::End);
            self.cancel_action(side as u8, old as u8);
            match copy {
                SelfSwitch::CopyVolatile | SelfSwitch::ShedTail => self.copy_volatile_from(side, old, slot, copy),
                _ => self.clear_volatile(side, old, true),
            }
        }
        if had_active {
            let sd = &mut self.s.sides[side];
            let m = &mut sd.mons[old];
            m.is_active = false;
            m.is_started = false;
            m.used_item_this_turn = false;
            m.stats_raised_this_turn = false;
            m.stats_lowered_this_turn = false;
            m.skip_pursuit = false;
            if m.fainted {
                m.status = Status::None;
            }
            // side.pokemon positions: the two swap
            let pi = sd.order.iter().position(|&x| x as usize == slot).unwrap();
            let po = sd.order.iter().position(|&x| x as usize == old).unwrap();
            sd.order.swap(pi, po);
        }
        let sd = &mut self.s.sides[side];
        sd.active[pos] = slot as u8;
        let m = &mut sd.mons[slot];
        m.is_active = true;
        m.active_turns = 0;
        m.active_move_actions = 0;
        for ms in m.moves.iter_mut() {
            ms.used = false;
        }
        // abilityState and itemState start again (the ability's id is never empty: No Ability has one)
        self.init_ability_state((side, slot));
        let order = if self.s.sides[side].mons[slot].item.is_none() {
            0
        } else {
            self.s.effect_order = self.s.effect_order.wrapping_add(1);
            self.s.effect_order
        };
        self.s.sides[side].mons[slot].item_order = order;
        self.s.sides[side].mons[slot].being_called_back = false;
        run_field_hook(self.s, Hook::BeforeSwitchIn);
        // Illusion's onBeforeSwitchIn: disguised as the last Pokémon behind it that has not fainted
        if self.has_ability((side, slot), abilities::ILLUSION) {
            let sd = &self.s.sides[side];
            let up = self.s.order(side)[pos + 1..].iter().any(|&x| !sd.mons[x as usize].fainted);
            self.s.sides[side].mons[slot].illusion = up;
        }
        self.row(Row::Enter { p: (side as u8, slot as u8), forced: is_drag });
        if is_drag {
            self.run_switch(side, slot);
        } else {
            self.insert_choice(Action {
                kind: ActionKind::RunSwitch,
                order: order::RUN_SWITCH,
                side: side as u8,
                slot: slot as u8,
                ..Default::default()
            });
        }
        self.s.sides[side].mons[slot].hp > 0
    }

    /// battle.swapPosition (doubles): the Pokémon moves to `new_pos` and the one there to its place. Volatiles
    /// and the boost view go with the Pokémon, slot conditions stay with the positions.
    pub fn swap_position(&mut self, p: Pk, new_pos: usize, by: super::log::Fx) {
        let side = p.0;
        let Some(pos) = self.s.pos_of(p) else { return };
        let target = self.s.at(side, new_pos);
        self.row(Row::Swap { p: super::log::who(p), pos: new_pos as u8, by });
        let sd = &mut self.s.sides[side];
        sd.active.swap(pos, new_pos);
        sd.order.swap(pos, new_pos);
        let (a, b) = (sd.pos[pos], sd.pos[new_pos]);
        for (at, from) in [(pos, b), (new_pos, a)] {
            let x = &mut sd.pos[at];
            x.volatiles = from.volatiles;
            x.nvolatiles = from.nvolatiles;
            x.opp_boosts = from.opp_boosts;
            x.mirror_boosts = from.mirror_boosts;
        }
        // runEvent('Swap', target, pokemon), then ('Swap', pokemon, target): Healing Wish's onSwap
        for q in [target, Some(p)].iter().flatten().copied().collect::<Vec<_>>() {
            if let Some(at) = self.s.pos_of(q) {
                if self.s.sides[side].pos[at].slot_cond(conds::HEALINGWISH).is_some() {
                    self.healing_wish_swap(q);
                }
            }
        }
    }

    /// battleActions.dragIn: a random benched Pokémon replaces the one at position `pos`
    fn drag_in(&mut self, side: usize, pos: usize) {
        let sd = &self.s.sides[side];
        let mut cand = [0i32; MAX_TEAM];
        let mut n = 0;
        for &slot in self.s.order(side) {
            if sd.pos_of_slot(slot as usize).is_some() {
                continue;
            }
            if !sd.mons[slot as usize].fainted {
                cand[n] = slot as i32;
                n += 1;
            }
        }
        if n == 0 || sd.pokemon_left == 0 {
            return;
        }
        let eff = if self.s.active_move.is_none() { MoveId::NONE } else { self.s.active_move };
        // the attacker itself dragged out: Red Card (the oracle's site)
        let red = !eff.is_none() && pk_of(self.s.active_pokemon).map_or(false, |p| p.0 == side);
        let effect = if red {
            Effect::One(EffectRef::Item(items::REDCARD))
        } else if eff.is_none() {
            Effect::DragIn
        } else {
            Effect::One(EffectRef::Move(eff))
        };
        let site = Site { effect, ..Site::new(Key::Pick, Some(side as u8)) };
        let site = match self.s.at(side, pos) {
            Some(q) => self.ds(site, q, None),
            None => site,
        };
        let pick = if n == 1 { cand[0] } else { self.o.sample(&site, &cand[..n]) } as usize;
        let Some(oldp) = self.s.at(side, pos) else { return };
        if self.mon_at(oldp).hp == 0 {
            return;
        }
        let mut ctx = Ctx::new(Some(oldp), None, Eff::None);
        if !self.run_event(Ev::DragOut, &mut ctx, R::True).truthy() {
            return;
        }
        run_field_hook(self.s, Hook::DragOut);
        self.switch_in(side, pos, pick, MoveId::NONE, true);
    }

    /// battleActions.runPursuitActivation for a Pokémon about to switch out
    fn run_pursuit_activation(&mut self, p: Pk) {
        if self.mon_at(p).skip_pursuit {
            return;
        }
        run_field_hook(self.s, Hook::BeforeSwitchOut);
        self.clear_active(false);
        self.each_event(Hook::Update);
        let m = self.mon_at_mut(p);
        m.skip_pursuit = !(m.hp > 0 && !m.switch_flag);
    }

    /// battleActions.runSwitch: every queued switch-in runs its entry effects as one batch.
    fn run_switch(&mut self, side: usize, slot: usize) {
        const N: usize = SIDES * MAX_ACTIVE;
        let mut switchers = [(side, slot); N];
        let mut n = 1;
        while self.s.queue.peek().map(|a| a.kind) == Some(ActionKind::RunSwitch) {
            let a = self.s.queue.shift().unwrap();
            if n < N {
                switchers[n] = (a.side as usize, a.slot as usize);
                n += 1;
            }
        }
        let switchers = &switchers[..n];
        // battle.speedOrder: the active Pokémon (fainted ones too) by speed, a tie drawn
        let order = self.switch_speed_order();
        // fieldEvent('SwitchIn'): each switch-in's handlers in speed order (Toxic's counter, Healing Wish,
        // hazards); abilities and items are recorded
        run_field_hook(self.s, Hook::SwitchIn);
        let mut list = [(0usize, 0usize); N];
        let mut k = 0;
        for p in order {
            if let Some(&x) = switchers.iter().find(|&&x| x == p) {
                list[k] = x;
                k += 1;
            }
        }
        if self.switch_in_handlers(&list[..k], order) {
            return;
        }
        for &(sd, sl) in switchers {
            let m = &mut self.s.sides[sd].mons[sl];
            if m.hp > 0 {
                m.is_started = true;
            }
        }
    }

    /// The per-Pokémon part of pokemon.clearVolatile (Champions).
    fn clear_mon(&mut self, side: usize, slot: usize, include_switch_flags: bool) {
        let m = &mut self.s.sides[side].mons[slot];
        m.boosts = [0; 7];
        if m.transformed {
            m.moves = m.base_moves;
            m.nmoves = m.base_moves.iter().filter(|x| !x.id.is_none()).count() as u8;
            m.transformed = false;
        }
        m.ability = m.base_ability;
        if include_switch_flags {
            m.switch_flag = false;
            m.switch_flag_move = MoveId::NONE;
            m.force_switch_flag = false;
        }
        m.last_move = MoveId::NONE;
        m.last_move_used = MoveId::NONE;
        m.last_move_used_type = Type::Typeless;
        m.move_this_turn = MoveId::NONE;
        m.move_last_turn_result = MoveResult::Undefined;
        m.move_this_turn_result = MoveResult::Undefined;
        m.last_damage = 0;
        m.nattacked = 0;
        m.hurt_this_turn = None;
        m.newly_switched = true;
        m.times_attacked = 0;
        let base = m.base_species;
        self.set_species(side, slot, base);
    }

    /// pokemon.clearVolatile (Champions): stages, volatiles (and their links), last move; base form
    pub fn clear_volatile(&mut self, side: usize, slot: usize, include_switch_flags: bool) {
        if self.s.pos_of((side, slot)).is_some() {
            self.unlink_all(side, slot);
            if let Some(x) = self.s.position_mut((side, slot)) {
                x.clear_vols();
            }
        }
        self.clear_mon(side, slot, include_switch_flags);
    }

    /// removeLinkedVolatiles for every linked volatile of a Pokémon in play
    fn unlink_all(&mut self, side: usize, slot: usize) {
        let vols: Vec<Volatile> = self.s.vols((side, slot)).iter().filter(|v| v.linked).copied().collect();
        for v in vols {
            self.remove_linked((side, slot), &v);
        }
    }

    /// pokemon.copyVolatileFrom (Baton Pass, Shed Tail) as part of a switch from `old` to `new`
    fn copy_volatile_from(&mut self, side: usize, old: usize, new: usize, why: SelfSwitch) {
        self.clear_mon(side, new, true);
        if why != SelfSwitch::ShedTail {
            let b = self.s.sides[side].mons[old].boosts;
            self.s.sides[side].mons[new].boosts = b;
        }
        let kept: Vec<Volatile> = self
            .s
            .vols((side, old))
            .iter()
            .filter(|v| if why == SelfSwitch::ShedTail { v.id == conds::SUBSTITUTE } else { !v.id.data().no_copy })
            .copied()
            .collect();
        self.unlink_all(side, old);
        // the volatiles stay at the position the new Pokémon is about to take
        let pos = self.pos_or_first((side, old));
        self.s.sides[side].pos[pos].clear_vols();
        self.clear_mon(side, old, true);
        let x = &mut self.s.sides[side].pos[pos];
        for (i, v) in kept.iter().enumerate() {
            x.volatiles[i] = *v;
        }
        x.nvolatiles = kept.len() as u8;
        for v in kept {
            self.cond_copy((side, new), v.id);
        }
    }

    /// pokemon.setSpecies: types, weight and stats of a form; speed back to the stored stat.
    pub fn set_species(&mut self, side: usize, slot: usize, sp: SpeciesId) {
        run_field_hook(self.s, Hook::ModifySpecies);
        let m = &mut self.s.sides[side].mons[slot];
        let d = sp.data();
        m.species = sp;
        let n = if d.types[1] == Type::Typeless { 1 } else { 2 };
        m.set_types(&d.types[..n]);
        m.weight_hg = d.weight_hg;
        let stats = [Stat::Atk, Stat::Def, Stat::Spa, Stat::Spd, Stat::Spe];
        for (i, st) in stats.iter().enumerate() {
            m.stats[i] = stat_from_points(d.base_stats[*st as usize], m.evs[*st as usize], *st, m.nature);
        }
        if m.maxhp == 0 {
            let hp = if d.max_hp > 0 { d.max_hp } else { stat_from_points(d.base_stats[0], m.evs[0], Stat::Hp, m.nature) };
            m.maxhp = hp;
            m.base_maxhp = hp;
            m.hp = hp;
        }
        m.speed = m.stats[4] as i32;
    }

    /// The handlers of one Pokémon's own effects (singleEvent on its ability and item).
    fn mon_hook(&mut self, p: Pk, hook: Hook) {
        let mon = *self.mon_at(p);
        let mk = masks();
        if hook == Hook::End {
            self.ability_end(p, mon.ability);
            self.item_end(p);
        }
        if mk.abilities_unimpl[mon.ability.0 as usize] & hook.bit() != 0 {
            self.s.unimpl.note(EffectRef::Ability(mon.ability), hook);
        }
        if mk.items_unimpl[mon.item.0 as usize] & hook.bit() != 0 {
            self.s.unimpl.note(EffectRef::Item(mon.item), hook);
        }
    }

    /// battleActions.runMegaEvo
    fn run_mega_evo(&mut self, side: usize, slot: usize) {
        let Some(mega) = self.s.sides[side].mons[slot].can_mega else { return };
        // formeChange(mega, item, permanent)
        self.set_species(side, slot, mega);
        self.s.sides[side].mons[slot].base_species = mega;
        if self.logging() {
            let w = (side as u8, slot as u8);
            let stone = self.s.sides[side].mons[slot].item;
            self.row(Row::MegaStone { p: w, stone });
            self.row(Row::Mega { p: w, form: mega });
        }
        self.update_max_hp(side, slot);
        let ability = mega.data().abilities[0];
        // Mega Evolution counts as an action for Truant
        self.s.sides[side].mons[slot].move_this_turn_result = MoveResult::True;
        self.set_form_ability(side, slot, ability);
        self.s.sides[side].mons[slot].base_ability = ability;
        for m in self.s.sides[side].mons.iter_mut() {
            m.can_mega = None;
        }
        self.s.sides[side].mega_spent = true;
        run_field_hook(self.s, Hook::AfterMega);
        // runEvent('AfterMega', pokemon): White Herb, Opportunist
        if self.any_handler(Ev::AfterMega) {
            let mut ctx = Ctx::new(Some((side, slot)), None, Eff::None);
            self.run_event(Ev::AfterMega, &mut ctx, R::True);
        }
    }

    /// Recomputes max HP after a form change, keeping the HP lost.
    pub fn update_max_hp(&mut self, side: usize, slot: usize) {
        let m = &mut self.s.sides[side].mons[slot];
        let d = m.species.data();
        let new = stat_from_points(d.base_stats[0], m.evs[0], Stat::Hp, m.nature);
        if new == m.base_maxhp {
            return;
        }
        m.base_maxhp = new;
        m.hp = if m.hp == 0 { 0 } else { (new as i32 - (m.maxhp as i32 - m.hp as i32)).max(1) as u16 };
        m.maxhp = new;
    }

    /// pokemon.setAbility from a form change: End of the old ability, Start of the new one.
    fn set_form_ability(&mut self, side: usize, slot: usize, ability: AbilityId) {
        self.set_ability((side, slot), ability, None, true, false);
    }

    // ------------------------------------------------------------------------------------------ fainting

    /// pokemon.faint with no source: queued, resolved by resolve_faints
    pub fn faint(&mut self, side: usize, slot: usize) -> u16 {
        self.faint_by((side, slot), None, false) as u16
    }

    /// battle.resolveFaints; returns true when the battle ended.
    pub fn resolve_faints(&mut self, last_faint_first: bool, check_win_if_no_faints: bool, mut check_win: bool) -> bool {
        if self.s.ended {
            return false;
        }
        let n = self.s.nfaints as usize;
        if n == 0 {
            return check_win_if_no_faints && self.check_win(None);
        }
        if last_faint_first {
            self.s.faint_queue[..n].rotate_right(1);
        }
        let mut last = None;
        while self.s.nfaints > 0 {
            let left = self.s.nfaints;
            let f = self.s.faint_queue[0];
            self.s.faint_queue.copy_within(1..MAX_FAINTS, 0);
            self.s.nfaints -= 1;
            last = Some(f);
            let (side, slot) = (f.side as usize, f.slot as usize);
            if self.s.sides[side].mons[slot].fainted {
                continue;
            }
            run_field_hook(self.s, Hook::BeforeFaint);
            self.row(Row::Faint { p: (side as u8, slot as u8) });
            {
                let sd = &mut self.s.sides[side];
                if sd.pokemon_left > 0 {
                    sd.pokemon_left -= 1;
                }
                sd.total_fainted = sd.total_fainted.saturating_add(1);
            }
            let mut ctx = Ctx::new(Some((side, slot)), pk_of(f.source), Eff::None);
            ctx.arg = (f.by_move && !f.future) as u16;
            self.run_event(Ev::Faint, &mut ctx, R::True);
            run_field_hook(self.s, Hook::Faint);
            if self.s.pos_of((side, slot)).is_some() {
                self.fainting = true;
                self.mon_hook((side, slot), Hook::End);
                self.fainting = false;
            }
            self.clear_volatile(side, slot, false);
            // the status stays until checkFainted or the switch-out (its residual handler is still sorted)
            let m = &mut self.s.sides[side].mons[slot];
            m.fainted = true;
            m.illusion = false;
            m.is_active = false;
            m.is_started = false;
            self.s.sides[side].fainted_this_turn = true;
            if self.s.nfaints >= left {
                check_win = true;
            }
        }
        if check_win && self.check_win(last) {
            return true;
        }
        if let Some(f) = last {
            run_field_hook(self.s, Hook::AfterFaint);
            // runEvent('AfterFaint', target, source, effect, length): Moxie and the like on the source
            if self.any_handler(Ev::AfterFaint) {
                let mut ctx = Ctx::new(Some((f.side as usize, f.slot as usize)), pk_of(f.source), Eff::None);
                ctx.arg = (f.by_move as u16) << 8;
                self.run_event_chain(Ev::AfterFaint, &mut ctx, R::Num(n as i32));
            }
        }
        false
    }

    /// battle.checkWin: when both sides are out, the side whose Pokémon fainted last wins.
    pub fn check_win(&mut self, last: Option<FaintEntry>) -> bool {
        if self.s.sides.iter().all(|s| s.pokemon_left == 0) {
            self.win(last.map(|f| f.side));
            return true;
        }
        for side in 0..SIDES {
            if self.s.sides[1 - side].pokemon_left == 0 {
                self.win(Some(side as u8));
                return true;
            }
        }
        false
    }

    /// battle.win: ends the battle with `side` the winner (None: a tie).
    pub fn win(&mut self, side: Option<u8>) {
        if self.s.ended {
            return;
        }
        self.s.winner = match side {
            Some(s) => Winner::Side(s),
            None => Winner::Tie,
        };
        self.s.ended = true;
        let winner = self.s.winner;
        self.row(Row::End { winner });
        self.s.request = Request::Wait;
        for sd in &mut self.s.sides {
            sd.request = Request::Wait;
        }
    }

    // ------------------------------------------------------------------------------------------ residual

    /// fieldEvent('Residual'): every effect with a residual handler or a duration, in Showdown's order
    /// (order, priority, speed, sub-order), durations counted down and ended.
    fn residual(&mut self) {
        let mut hs = super::residual::collect(self.s);
        super::residual::sort(self, &mut hs);
        for h in hs.iter() {
            if super::residual::run(self, h) {
                return;
            }
        }
    }

    /// runEvent('EmergencyExit', pokemon, source, null, originalHp)
    pub fn emergency_exit(&mut self, p: Pk, source: Option<Pk>, orig_hp: u16) {
        if !self.any_handler(Ev::EmergencyExit) {
            return;
        }
        let mut ctx = Ctx::new(Some(p), source, Eff::None);
        self.run_event_chain(Ev::EmergencyExit, &mut ctx, R::Num(orig_hp as i32));
    }

    /// Records an unimplemented handler of `e` at `hook`.
    pub fn note(&mut self, e: EffectRef, hook: Hook) {
        self.s.unimpl.note(e, hook);
    }
}
