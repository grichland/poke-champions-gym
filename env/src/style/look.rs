//! The style pilots' shared reads of one decision: KO chance from the roll spread, their likely
//! moves (revealed ones, then `lookahead`'s fixed placeholder fill), turn order, the matchup score,
//! switch-in safety and the predicted move. Everything comes from the pilot's own Battle through
//! the shared estimate; unknown opposing stats, items and abilities follow CG's fixed rule (neutral
//! nature, no points, no item).

use crate::lookahead::placeholder_moves;
use battle::track::is_protect;
use battle::{Act, Battle, Legal, Side, Who};
use cg_engine::sim::data::*;
use players::estimate::{priority, Estimator, Hit};
use players::lists::{self, class};
use players::matchup::entry_hazard_fraction;
use players::max_damage::{action_move, move_actions};
use players::threat::left;
use players::view::{has_vol, speed, Fighter};
use players::Options;

/// A likely KO.
pub const LIKELY: f32 = 0.7;
/// A possible KO.
pub const POSSIBLE: f32 = 0.25;
/// The matchup below which we are losing.
pub const LOSING: f32 = -0.25;
/// Matchup bonus (penalty) for moving first with a likely KO (theirs moving first with one).
pub const KO_BONUS: f32 = 0.5;

/// How many hits a move lands, for the KO chance.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Dist {
    /// one hit, scaled (Parental Bond 1.25)
    One(f32),
    Fixed(f32),
    /// 2 to 5 hits: 35%, 35%, 15%, 15%
    TwoFive,
}

fn crit_chance(d: &MoveData, atk: &Fighter, def: &Fighter) -> f32 {
    if matches!(def.ab(), "battlearmor" | "shellarmor") {
        return 0.0;
    }
    if d.will_crit == Some(true) {
        return 1.0;
    }
    let mut stage = d.crit_ratio.max(1) as i32 - 1;
    if atk.ab() == "superluck" {
        stage += 1;
    }
    if matches!(atk.it(), "scopelens" | "razorclaw") {
        stage += 1;
    }
    match stage {
        0 => 1.0 / 24.0,
        1 => 1.0 / 8.0,
        2 => 0.5,
        _ => 1.0,
    }
}

fn dist(d: &MoveData, atk: &Fighter, h: &Hit) -> Dist {
    let (lo, hi) = d.multihit;
    if hi == 0 {
        return Dist::One(if atk.ab() == "parentalbond" && !d.has_flag(flag::NOPARENTALBOND) { 1.25 } else { 1.0 });
    }
    if lo == hi || atk.ab() == "skilllink" || d.multiaccuracy {
        return Dist::Fixed(h.hits.max(1.0));
    }
    if (lo, hi) == (2, 5) {
        return Dist::TwoFive;
    }
    Dist::Fixed(h.hits.max(1.0))
}

/// Share of the 16 rolls (spread linearly between the lowest and highest) whose `n` hits reach
/// `hp`.
fn roll_share(h: &Hit, n: f32, scale: f32, hp: f32) -> f32 {
    let (lo, hi) = (h.min as f32 * n * scale, h.max as f32 * n * scale);
    if hi < hp {
        return 0.0;
    }
    if lo >= hp {
        return 1.0;
    }
    let mut k = 0;
    for r in 0..16 {
        if lo + (hi - lo) * r as f32 / 15.0 >= hp {
            k += 1;
        }
    }
    k as f32 / 16.0
}

/// Chance one use of the move KOs from `hp` HP points: rolls, accuracy, crits and hit counts. A
/// Focus Sash or Sturdy known at full HP stops a one-hit KO. `mult` scales the damage (boosts,
/// screens to come).
fn ko_from(h: &Hit, dd: Dist, crit: f32, hp: f32, sash: bool, mult: f32) -> f32 {
    if h.max == 0 || hp <= 0.0 {
        return 0.0;
    }
    let fixed;
    let parts: &[(f32, f32)] = match dd {
        Dist::One(s) => {
            if sash {
                return 0.0;
            }
            return h.accuracy * ((1.0 - crit) * roll_share(h, s, mult, hp) + crit * roll_share(h, s, mult * 1.5, hp));
        }
        Dist::Fixed(n) => {
            fixed = [(n, 1.0)];
            &fixed
        }
        Dist::TwoFive => &[(2.0, 0.35), (3.0, 0.35), (4.0, 0.15), (5.0, 0.15)],
    };
    let mut p = 0.0;
    for &(n, w) in parts {
        p += w * ((1.0 - crit) * roll_share(h, n, mult, hp) + crit * roll_share(h, n, mult * 1.5, hp));
    }
    h.accuracy * p
}

/// KO chance of `atk` (Mega form when `mega`) using `mv` on `def`, from `def`'s current HP or
/// `hp_frac`.
pub fn ko_chance(b: &Battle, est: &mut Estimator, atk: Who, mega: bool, mv: MoveId, def: Who, mult: f32, hp_frac: Option<f32>) -> f32 {
    let d = mv.data();
    if d.category == Category::Status {
        return 0.0;
    }
    let h = est.hit(b, atk, mega, mv, def);
    let fa = est.fighter(b, atk, mega);
    let fd = est.fighter(b, def, false);
    let frac = hp_frac.unwrap_or(fd.hp.clamp(0.0, 100.0) / 100.0).clamp(0.0, 1.0);
    let hp = (frac * fd.max_hp() as f32).ceil();
    let sash = frac >= 0.999 && (fd.it() == "focussash" || fd.ab() == "sturdy");
    let mut m = mult;
    if d.id == "infernalparade" && fd.status != Status::None {
        m *= 2.0;
    }
    ko_from(&h, dist(d, &fa, &h), crit_chance(d, &fa, &fd), hp, sash, m)
}

/// Expected fraction of the defender's max HP, with what the estimate leaves out (Infernal Parade).
pub fn expected(b: &Battle, est: &mut Estimator, atk: Who, mega: bool, mv: MoveId, def: Who) -> f32 {
    let h = est.hit(b, atk, mega, mv, def);
    let mut e = h.expected();
    if mv.data().id == "infernalparade" && b.mon(def).status != Status::None {
        e *= 2.0;
    }
    e
}

/// The stage multiplier from stage `s` to stage `s + k`.
pub fn stage_ratio(s: i8, k: i8) -> f32 {
    let f = |x: i32| {
        let x = x.clamp(-6, 6) as f32;
        if x >= 0.0 {
            (2.0 + x) / 2.0
        } else {
            2.0 / (2.0 - x)
        }
    };
    f(s as i32 + k as i32) / f(s as i32)
}

/// The opposing Pokémon's likely moves: revealed ones first, then the fixed placeholder fill (a
/// STAB move per type and one coverage move from public species data), at most four; with whether
/// each was revealed.
pub fn likely_moves(b: &Battle, w: Who) -> Vec<(MoveId, bool)> {
    let m = b.mon(w);
    let revealed: Vec<MoveId> = m.moves.iter().flatten().copied().filter(|x| *x != moves::STRUGGLE).collect();
    let sp = m.form.or(m.species).or(m.preview);
    let all = match sp {
        Some(sp) => placeholder_moves(sp, &revealed, true),
        None => revealed.clone(),
    };
    all.into_iter().map(|mv| (mv, revealed.contains(&mv))).collect()
}

/// One of our move actions.
#[derive(Clone, Copy, Debug)]
pub struct Opt {
    /// the action
    pub a: usize,
    /// its move
    pub mv: MoveId,
    /// with Mega Evolution
    pub mega: bool,
    /// expected fraction of the foe's max HP
    pub exp: f32,
    /// KO chance
    pub p_ko: f32,
    /// priority
    pub prio: i8,
    /// makes contact
    pub contact: bool,
    /// a status move
    pub status: bool,
    /// C3: why it would do nothing
    pub dead: Option<&'static str>,
}

/// One of the foe's likely moves against our active Pokémon.
#[derive(Clone, Copy, Debug)]
pub struct FoeMove {
    /// the move
    pub mv: MoveId,
    /// expected fraction of our max HP
    pub exp: f32,
    /// KO chance
    pub p_ko: f32,
    /// priority
    pub prio: i8,
    /// a physical move
    pub physical: bool,
    /// revealed rather than a placeholder
    pub revealed: bool,
}

/// The opponent's most likely action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pred {
    /// index into `Look::foes`
    Move(usize),
    /// a switch to this preview slot
    Switch(u8),
    /// nothing predicted
    Unknown,
}

/// A bench Pokémon of ours coming in against their active one.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    /// the switch action
    pub a: usize,
    /// its team slot
    pub slot: u8,
    /// hazard fraction on entry
    pub hazard: f32,
    /// what it takes coming in (their predicted move, or their best on it, plus hazards), fraction
    /// of max HP
    pub taken: f32,
    /// chance that hit KOs it
    pub ko: f32,
    /// its HP fraction after coming in
    pub hp_after: f32,
    /// its matchup against their active after coming in
    pub m: f32,
}

/// The reads of one decision with both actives on the field.
pub struct Look {
    /// our active Pokemon
    pub me: Who,
    /// their active Pokemon
    pub foe: Who,
    /// our move options
    pub opts: Vec<Opt>,
    /// their likely moves
    pub foes: Vec<FoeMove>,
    /// their revealed status moves
    pub foe_status: Vec<MoveId>,
    /// HP fractions
    pub hp: f32,
    pub foe_hp: f32,
    /// chance we act first at equal priority
    pub first: f32,
    /// both actives' Speed as estimated
    pub our_speed: u32,
    pub their_speed: u32,
    /// their best expected hit on us (fraction of our max HP) and the best KO chance of their moves
    pub t: f32,
    pub t_ko: f32,
    /// index into `foes` of their best move
    pub best_foe: Option<usize>,
    /// the matchup score (below `LOSING`: we are losing)
    pub m: f32,
    /// their predicted action
    pub pred: Pred,
    /// voluntary switches: entries taking their predicted move
    pub entries: Vec<Entry>,
}

/// Turn order seen last turn between these same two Pokémon at equal priority (true: we moved
/// first).
fn observed_first(b: &Battle, est: &mut Estimator, me: Who, foe: Who) -> Option<bool> {
    let (o, t) = (b.side(Side::Own).last, b.side(Side::Opp).last);
    if o.act != Act::Move || t.act != Act::Move || o.order == 0 || t.order == 0 || o.order == t.order {
        return None;
    }
    if o.mon != Some(me.slot) || t.mon != Some(foe.slot) || o.called.is_some() || t.called.is_some() {
        return None;
    }
    let (om, tm) = (o.mv?, t.mv?);
    let (fo, ft) = (est.fighter(b, me, false), est.fighter(b, foe, false));
    let field = est.field;
    if priority(&fo, om, &field) != priority(&ft, tm, &field) {
        return None;
    }
    Some(o.order < t.order)
}

/// Chance side A acts before side B: priority, then speed (`a_first` at equal priority).
pub fn before(pa: i8, pb: i8, a_first: f32) -> f32 {
    if pa > pb {
        1.0
    } else if pa < pb {
        0.0
    } else {
        a_first
    }
}

/// Moves that return damage taken.
pub const COUNTERS: [&str; 5] = ["counter", "mirrorcoat", "metalburst", "bide", "comeuppance"];
/// Status moves that force a switch.
pub const PHAZE_STATUS: [&str; 2] = ["roar", "whirlwind"];

/// C3: why our move would do nothing (or surely fail) by what the Battle shows; None when it may
/// work.
pub fn dead_reason(b: &Battle, est: &mut Estimator, opts: &Options, me: Who, foe: Who, mv: MoveId, mega: bool, h: &Hit) -> Option<&'static str> {
    let d = mv.data();
    let user = est.fighter(b, me, mega);
    let target = est.fighter(b, foe, false);
    let hp = b.mon(me).hp / 100.0;
    if mv == moves::STRUGGLE {
        return None;
    }
    if d.category != Category::Status {
        let fixed = d.base_power > 0 || d.damage != FixedDamage::None || d.ohko != Ohko::No || matches!(d.id, "superfang" | "ruination" | "endeavor" | "finalgambit");
        if h.is_zero() && fixed && !COUNTERS.contains(&d.id) {
            return Some("no effect");
        }
    }
    if !players::tower::usable(b, est, opts, me, foe, mv, &user, &target) {
        return Some("tower filter");
    }
    let a = &b.side(Side::Own).active;
    let id = d.id;
    if id == "substitute" && (has_vol(b, Side::Own, conds::SUBSTITUTE).is_some() || hp <= 0.25) {
        return Some("substitute fails");
    }
    if id == "shedtail" && hp <= 0.5 {
        return Some("shed tail fails");
    }
    if (is_protect(mv) || id == "endure") && b.track.sides[0].stall_streak > 0 {
        return Some("protect twice");
    }
    if !d.weather.is_none() && b.field.weather.map_or(false, |w| w.cond == d.weather) {
        return Some("weather up");
    }
    if !d.terrain.is_none() && b.field.terrain.map_or(false, |w| w.cond == d.terrain) {
        return Some("terrain up");
    }
    if id == "auroraveil" && !est.field.snow() {
        return Some("no snow");
    }
    if (PHAZE_STATUS.contains(&id) || lists::is(mv, class::HAZARD)) && left(b, Side::Opp) <= 1 {
        return Some("no bench to hit");
    }
    if id == "haze" && a.boosts.iter().all(|&x| x == 0) && b.side(Side::Opp).active.boosts.iter().all(|&x| x == 0) {
        return Some("no stages");
    }
    if id == "wish" && b.track.sides[0].wish_turn.is_some() {
        return Some("wish pending");
    }
    if id == "sleeptalk" && b.mon(me).status != Status::Slp {
        return Some("awake");
    }
    if id == "bellydrum" && hp <= 0.5 {
        return Some("belly drum fails");
    }
    if matches!(id, "healingwish" | "batonpass") && left(b, Side::Own) <= 1 {
        return Some("no bench to come in");
    }
    let own_types = b.types(me).unwrap_or(user.types);
    if (id == "burnup" && !own_types.contains(&Type::Fire)) || (id == "doubleshock" && !own_types.contains(&Type::Electric)) {
        return Some("type already lost");
    }
    if id == "destinybond" && b.side(Side::Own).active.last_move == Some(mv) {
        return Some("destiny bond twice");
    }
    if id == "tailwind" && b.side(Side::Own).conds[3].is_some() {
        return Some("tailwind up");
    }
    None
}

impl Look {
    /// The reads for a turn decision with both actives in; None without one of them.
    pub fn new(b: &Battle, l: &Legal, opts: &Options, est: &mut Estimator, me: Who, foe: Who) -> Look {
        let field = est.field;
        let hp = (b.mon(me).hp / 100.0).clamp(0.0, 1.0);
        let foe_hp = (b.mon(foe).hp / 100.0).clamp(0.0, 1.0);
        let (cands, n) = move_actions(l, opts);
        let mega_on = n > 0 && cands[0] >= 4;
        let me_f = est.fighter(b, me, mega_on);
        let foe_f = est.fighter(b, foe, false);
        let (ours, theirs) = (speed(&me_f, &field), speed(&foe_f, &field));
        let mut first = if ours == theirs {
            0.5
        } else if (ours > theirs) != field.trick_room {
            1.0
        } else {
            0.0
        };
        if first != 0.5 {
            if let Some(f) = observed_first(b, est, me, foe) {
                first = if f { 1.0 } else { 0.0 };
            }
        }
        let mut opts_v = Vec::with_capacity(4);
        for &a in &cands[..n] {
            let Some(mv) = action_move(b, l, me, a) else { continue };
            let mega = a >= 4;
            let h = est.hit(b, me, mega, mv, foe);
            let d = mv.data();
            let user = est.fighter(b, me, mega);
            let dead = dead_reason(b, est, opts, me, foe, mv, mega, &h);
            opts_v.push(Opt {
                a,
                mv,
                mega,
                exp: expected(b, est, me, mega, mv, foe),
                p_ko: ko_chance(b, est, me, mega, mv, foe, 1.0, None),
                prio: priority(&user, mv, &field),
                contact: d.has_flag(flag::CONTACT) && user.ab() != "longreach",
                status: d.category == Category::Status,
                dead,
            });
        }
        let mut foes = Vec::with_capacity(4);
        let mut foe_status = Vec::new();
        for (mv, revealed) in likely_moves(b, foe) {
            let d = mv.data();
            if d.category == Category::Status {
                if revealed {
                    foe_status.push(mv);
                }
                continue;
            }
            foes.push(FoeMove {
                mv,
                exp: expected(b, est, foe, false, mv, me),
                p_ko: ko_chance(b, est, foe, false, mv, me, 1.0, None),
                prio: priority(&foe_f, mv, &field),
                physical: d.category == Category::Physical,
                revealed,
            });
        }
        let t = foes.iter().map(|f| f.exp).fold(0.0, f32::max);
        let t_ko = foes.iter().map(|f| f.p_ko).fold(0.0, f32::max);
        let best_foe = (0..foes.len()).max_by(|&x, &y| {
            let k = |i: usize| ((foes[i].p_ko >= LIKELY) as u8, foes[i].exp);
            k(x).partial_cmp(&k(y)).unwrap_or(std::cmp::Ordering::Equal).then(y.cmp(&x))
        });
        let mut look = Look {
            me,
            foe,
            opts: opts_v,
            foes,
            foe_status,
            hp,
            foe_hp,
            first,
            our_speed: ours,
            their_speed: theirs,
            t,
            t_ko,
            best_foe,
            m: 0.0,
            pred: Pred::Unknown,
            entries: Vec::new(),
        };
        look.m = look.matchup();
        look.pred = look.predict(b, est);
        look.entries = entries(b, l, est, &look, true);
        look
    }

    /// Chance their move `j` lands before ours of priority `prio`.
    pub fn they_first(&self, j: usize, prio: i8) -> f32 {
        before(self.foes[j].prio, prio, 1.0 - self.first)
    }
    /// Chance they KO us before an action of ours of priority `prio` acts.
    pub fn ko_before(&self, prio: i8) -> f32 {
        (0..self.foes.len()).map(|j| self.foes[j].p_ko * self.they_first(j, prio)).fold(0.0, f32::max)
    }
    /// Chance our action of priority `prio` acts before their predicted (or best) move.
    pub fn we_first(&self, prio: i8) -> f32 {
        match self.best_foe {
            Some(j) => 1.0 - self.they_first(j, prio),
            None => 1.0,
        }
    }
    /// Our best damaging option that does something.
    pub fn best_exp(&self) -> f32 {
        self.opts.iter().filter(|o| !o.status && o.dead.is_none()).map(|o| o.exp).fold(0.0, f32::max)
    }
    fn matchup(&self) -> f32 {
        let ours = (self.best_exp() / self.foe_hp.max(0.01)).min(1.0);
        let theirs = (self.t / self.hp.max(0.01)).min(1.0);
        let mut m = ours - theirs;
        if let Some(o) = self.opts.iter().filter(|o| o.dead.is_none() && o.p_ko >= LIKELY).max_by(|x, y| x.prio.cmp(&y.prio)) {
            m += KO_BONUS * self.we_first(o.prio);
        }
        if let Some(j) = self.best_foe {
            if self.foes[j].p_ko >= LIKELY {
                let p = self.opts.iter().filter(|o| o.dead.is_none()).map(|o| o.prio).max().unwrap_or(0);
                m -= KO_BONUS * self.they_first(j, p);
            }
        }
        m
    }
    /// They move first with a likely KO, whatever we do (our highest priority).
    pub fn ko_first(&self) -> bool {
        let p = self.opts.iter().filter(|o| o.dead.is_none() && !o.status).map(|o| o.prio).max().unwrap_or(0);
        self.ko_before(p) >= LIKELY
    }
    /// Whether we are losing: a matchup below `LOSING`, or they likely KO us first.
    pub fn losing(&self) -> bool {
        self.m < LOSING || self.ko_first()
    }
    /// Their KO move if they have one, else their best damage; a switch if their active is losing
    /// to ours and a Pokémon they have shown takes under half from our best move.
    fn predict(&self, b: &Battle, est: &mut Estimator) -> Pred {
        if self.m > -LOSING {
            let mut best: Option<(f32, u8)> = None;
            for j in 0..6u8 {
                let w = Who { side: Side::Opp, slot: j };
                let m = b.mon(w);
                if j == self.foe.slot || !m.seen || m.fainted {
                    continue;
                }
                let worst = self.opts.iter().filter(|o| !o.status).map(|o| expected(b, est, self.me, o.mega, o.mv, w)).fold(0.0, f32::max);
                let share = worst / (m.hp / 100.0).max(0.01);
                if share < 0.5 && best.map_or(true, |(s, _)| share < s) {
                    best = Some((share, j));
                }
            }
            if let Some((_, j)) = best {
                return Pred::Switch(j);
            }
        }
        match self.best_foe {
            Some(j) => Pred::Move(j),
            None => Pred::Unknown,
        }
    }
    /// The predicted move is an attack (a placeholder counts).
    pub fn pred_attack(&self) -> bool {
        matches!(self.pred, Pred::Move(_))
    }
    /// The option of action `a`.
    pub fn opt(&self, a: usize) -> Option<&Opt> {
        self.opts.iter().find(|o| o.a == a)
    }
}

/// Each legal switch, coming in now: with `hit`, it takes their predicted move (their best on it
/// when the prediction is a switch); without, only hazards (a replacement).
pub fn entries(b: &Battle, l: &Legal, est: &mut Estimator, k: &Look, hit: bool) -> Vec<Entry> {
    let mut out = Vec::new();
    for a in 8..battle::N_ACTIONS {
        if !l.mask[a] {
            continue;
        }
        let Some(slot) = b.picks[a - 8] else { continue };
        out.push(entry(b, est, k.foe, a, slot, if hit { Some(k) } else { None }));
    }
    out
}

/// One bench Pokémon coming in against `foe`; `k` when it takes the predicted hit.
pub fn entry(b: &Battle, est: &mut Estimator, foe: Who, a: usize, slot: u8, k: Option<&Look>) -> Entry {
    let x = Who { side: Side::Own, slot };
    let fx = est.fighter(b, x, false);
    let hp = (b.mon(x).hp / 100.0).clamp(0.0, 1.0);
    let hazard = entry_hazard_fraction(b, &fx);
    let theirs: Vec<MoveId> = likely_moves(b, foe).into_iter().map(|m| m.0).filter(|m| m.data().category != Category::Status).collect();
    let mut on_x: Vec<(MoveId, f32)> = theirs.iter().map(|&mv| (mv, expected(b, est, foe, false, mv, x))).collect();
    on_x.sort_by(|p, q| q.1.partial_cmp(&p.1).unwrap_or(std::cmp::Ordering::Equal));
    let (mut taken, mut ko) = (hazard, 0.0);
    if let Some(k) = k {
        let mv = match k.pred {
            Pred::Move(j) => Some(k.foes[j].mv),
            _ => on_x.first().map(|x| x.0),
        };
        if let Some(mv) = mv {
            taken += expected(b, est, foe, false, mv, x);
            ko = ko_chance(b, est, foe, false, mv, x, 1.0, Some((hp - hazard).max(0.0)));
        }
    }
    if hazard >= hp {
        ko = 1.0;
    }
    let hp_after = (hp - taken).max(0.0);
    let foe_hp = (b.mon(foe).hp / 100.0).max(0.01);
    let mut best = 0.0f32;
    let mut best_ko = 0.0f32;
    for mv in b.mon(x).moves.iter().flatten() {
        best = best.max(expected(b, est, x, false, *mv, foe));
        best_ko = best_ko.max(ko_chance(b, est, x, false, *mv, foe, 1.0, None));
    }
    let their_best = on_x.first().map_or(0.0, |x| x.1);
    let their_ko = on_x.first().map_or(0.0, |&(mv, _)| ko_chance(b, est, foe, false, mv, x, 1.0, Some(hp_after)));
    let field = est.field;
    let ff = est.fighter(b, foe, false);
    let (s1, s2) = (speed(&fx, &field), speed(&ff, &field));
    let first = if s1 == s2 {
        0.5
    } else if (s1 > s2) != field.trick_room {
        1.0
    } else {
        0.0
    };
    let mut m = (best / foe_hp).min(1.0) - (their_best / hp_after.max(0.01)).min(1.0);
    if best_ko >= LIKELY {
        m += KO_BONUS * first;
    }
    if their_ko >= LIKELY {
        m -= KO_BONUS * (1.0 - first);
    }
    Entry { a, slot, hazard, taken, ko, hp_after, m }
}
