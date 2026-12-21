//! The doubles observation (contracts/MODEL-DOUBLES.md): fixed-shape arrays for one decision of one seat,
//! from that seat's doubles view (`players::doubles::view::DView`) and the decision. Rows are in roster
//! order, positions are ours left, ours right, theirs left, theirs right. Unknown opposing stats follow the
//! singles rule (neutral nature, no stat points for damage; a range for speed). Constant time, no
//! allocation; the column tables are in `layout`.

/// The doubles column tables and constants.
pub mod layout;
/// The perfect-information ("open") doubles observation.
pub mod open;

use crate::{dex_hits, type_multiplier, vocab};
use cg_engine::sim::calc::stat_from_points;
use cg_engine::sim::data::*;
use layout::*;
use players::doubles::layout::{decode, DKind, TurnAction, FORCED, MEGA0, N_TURN, SWITCH0, TARGET_LOCS};
use players::doubles::max_damage::{field_view, fighter};
use players::doubles::view::{DMon, DView, Did, ItemSeen, ROSTER};
use players::doubles::Decision;
use players::estimate::{estimate_mode, move_type, priority, Hit, Mode};
use players::view::{speed, Fighter, FieldView};
use std::sync::OnceLock;

/// The left position's choice of this turn, when the right position is asked after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct First {
    /// A turn action (0..45) for what the engine will do: a locked move at its real slot and kept
    /// target; `PASS` when the position uses none of its move slots (no Pokémon, recharging, Struggle,
    /// a forced move).
    pub action: u16,
    /// The environment filled it (no Pokémon to command, a locked move, recharging, the one replace
    /// choice left).
    pub filled: bool,
}

/// One decision's arrays (C layout, in the order of `layout::ARRAYS`); each field is the array of
/// the same name there.
#[repr(C)]
#[derive(Clone, Debug, PartialEq)]
pub struct DObs {
    pub rows: [[f32; ROW]; N_ROWS],
    pub row_ids: [[i32; ROW_IDS]; N_ROWS],
    pub field: [f32; FIELD],
    pub positions: [[f32; POS]; N_POS],
    pub pos_rows: [i32; N_POS],
    pub last: [[f32; LAST]; N_ROWS],
    pub last_ids: [[i32; LAST_IDS]; N_ROWS],
    pub context: [f32; CONTEXT],
    pub context_ids: [i32; CONTEXT_IDS],
    pub actions: [[f32; ACTION]; N_ACT],
    pub action_ids: [i32; N_ACT],
    pub mask: [u8; N_PREVIEW],
}

impl Default for DObs {
    fn default() -> Self {
        DObs {
            rows: [[0.0; ROW]; N_ROWS],
            row_ids: [[0; ROW_IDS]; N_ROWS],
            field: [0.0; FIELD],
            positions: [[0.0; POS]; N_POS],
            pos_rows: [0; N_POS],
            last: [[0.0; LAST]; N_ROWS],
            last_ids: [[0; LAST_IDS]; N_ROWS],
            context: [0.0; CONTEXT],
            context_ids: [0; CONTEXT_IDS],
            actions: [[0.0; ACTION]; N_ACT],
            action_ids: [0; N_ACT],
            mask: [0; N_PREVIEW],
        }
    }
}

/// The same arrays as flat slices of one decision (e.g. one entry of a batch held by numpy), each
/// field the array of the same name in `layout::ARRAYS`.
pub struct DObsOut<'a> {
    pub rows: &'a mut [f32],
    pub row_ids: &'a mut [i32],
    pub field: &'a mut [f32],
    pub positions: &'a mut [f32],
    pub pos_rows: &'a mut [i32],
    pub last: &'a mut [f32],
    pub last_ids: &'a mut [i32],
    pub context: &'a mut [f32],
    pub context_ids: &'a mut [i32],
    pub actions: &'a mut [f32],
    pub action_ids: &'a mut [i32],
    pub mask: &'a mut [u8],
}

/// Elements per decision of each array, in the order of `layout::ARRAYS`.
pub const LENS: [usize; 12] =
    [N_ROWS * ROW, N_ROWS * ROW_IDS, FIELD, N_POS * POS, N_POS, N_ROWS * LAST, N_ROWS * LAST_IDS, CONTEXT, CONTEXT_IDS, N_ACT * ACTION, N_ACT, N_PREVIEW];

impl DObs {
    /// Borrows the arrays as flat slices.
    pub fn out(&mut self) -> DObsOut<'_> {
        DObsOut {
            rows: self.rows.as_flattened_mut(),
            row_ids: self.row_ids.as_flattened_mut(),
            field: &mut self.field,
            positions: self.positions.as_flattened_mut(),
            pos_rows: &mut self.pos_rows,
            last: self.last.as_flattened_mut(),
            last_ids: self.last_ids.as_flattened_mut(),
            context: &mut self.context,
            context_ids: &mut self.context_ids,
            actions: self.actions.as_flattened_mut(),
            action_ids: &mut self.action_ids,
            mask: &mut self.mask,
        }
    }

    /// Every float of the observation with its array name, and every int, for checks.
    pub fn floats(&self) -> [(&'static str, &[f32]); 6] {
        [
            ("rows", self.rows.as_flattened()),
            ("field", &self.field),
            ("positions", self.positions.as_flattened()),
            ("last", self.last.as_flattened()),
            ("context", &self.context),
            ("actions", self.actions.as_flattened()),
        ]
    }
}

/// Fills `out` for decision `d` of the seat whose view is `v`; `first`: the left position's choice when
/// the right one is asked after it this turn.
pub fn observe_doubles(v: &DView, d: &Decision, first: Option<First>, out: &mut DObs) {
    observe_doubles_into(v, d, first, out.out());
}

/// `observe_doubles` into flat slices.
pub fn observe_doubles_into(v: &DView, d: &Decision, first: Option<First>, o: DObsOut<'_>) {
    assert!(o.rows.len() == LENS[0] && o.row_ids.len() == LENS[1] && o.field.len() == LENS[2] && o.positions.len() == LENS[3]);
    assert!(o.pos_rows.len() == LENS[4] && o.last.len() == LENS[5] && o.last_ids.len() == LENS[6] && o.context.len() == LENS[7]);
    assert!(o.context_ids.len() == LENS[8] && o.actions.len() == LENS[9] && o.action_ids.len() == LENS[10] && o.mask.len() == LENS[11]);
    o.rows.fill(0.0);
    o.row_ids.fill(0);
    o.field.fill(0.0);
    o.positions.fill(0.0);
    o.pos_rows.fill(-1);
    o.last.fill(0.0);
    o.last_ids.fill(0);
    o.context.fill(0.0);
    o.context_ids.fill(-1);
    o.context_ids[1] = 0;
    o.actions.fill(0.0);
    o.action_ids.fill(0);
    let n = if d.kind == DKind::Preview { N_PREVIEW } else { N_TURN };
    for (i, x) in o.mask.iter_mut().enumerate() {
        *x = (i < n && d.mask[i]) as u8;
    }
    let c = Ctx::new(v);
    for r in 0..N_ROWS {
        c.row(r, &mut o.rows[r * ROW..(r + 1) * ROW], &mut o.row_ids[r * ROW_IDS..(r + 1) * ROW_IDS]);
        c.last(r, &mut o.last[r * LAST..(r + 1) * LAST], &mut o.last_ids[r * LAST_IDS..(r + 1) * LAST_IDS]);
    }
    c.field(o.field);
    for p in 0..N_POS {
        o.pos_rows[p] = c.pos_row[p].map_or(-1, |r| r as i32);
    }
    c.positions(o.positions);
    c.context(d, first, o.context, o.context_ids);
    if d.kind != DKind::Preview {
        c.actions(d, o.actions, o.action_ids);
    }
}

// ------------------------------------------------------------------ fixed lookups

/// Per condition id: its place in each list of `layout` (-1 none).
struct Codes {
    vol: Vec<i8>,
    side: Vec<i8>,
    timed: Vec<i8>,
    room: Vec<i8>,
    weather: Vec<i8>,
    terrain: Vec<i8>,
    slot: Vec<i8>,
    spikes: Cond,
    tspikes: Cond,
    strong: [Cond; 3],
}

fn table(names: &[&str]) -> Vec<i8> {
    let mut t = vec![-1i8; CONDITIONS.len()];
    for (i, n) in names.iter().enumerate() {
        if let Some(c) = Cond::from_id(n) {
            t[c.0 as usize] = i as i8;
        }
    }
    t
}

fn codes() -> &'static Codes {
    static C: OnceLock<Codes> = OnceLock::new();
    C.get_or_init(|| {
        let mut weather = vec![-1i8; CONDITIONS.len()];
        for (k, names) in WEATHERS.iter().enumerate() {
            for n in names.iter() {
                if let Some(c) = Cond::from_id(n) {
                    weather[c.0 as usize] = k as i8;
                }
            }
        }
        let get = |n: &str| Cond::from_id(n).unwrap_or(Cond::NONE);
        Codes {
            vol: table(&VOL_NAMES),
            side: table(&SIDE_FLAGS),
            timed: table(&SIDE_TIMED.map(|x| x.0)),
            room: table(&ROOMS),
            weather,
            terrain: table(&TERRAINS),
            slot: table(&SLOT_CONDS),
            spikes: get("spikes"),
            tspikes: get("toxicspikes"),
            strong: [get("desolateland"), get("primordialsea"), get("deltastream")],
        }
    })
}

#[inline]
fn code(t: &[i8], c: Cond) -> Option<usize> {
    t.get(c.0 as usize).copied().filter(|&x| x >= 0).map(|x| x as usize)
}

/// Whether the observation encodes condition `c` somewhere (the range test checks the view shows nothing
/// else).
pub fn encoded(c: Cond) -> bool {
    let k = codes();
    c.is_none()
        || [&k.vol, &k.side, &k.room, &k.weather, &k.terrain, &k.slot].iter().any(|t| code(t, c).is_some())
        || c == k.spikes
        || c == k.tspikes
        || k.strong.contains(&c)
}

/// Whether some item gives this species a Mega form.
fn has_mega(s: SpeciesId) -> bool {
    static T: OnceLock<Vec<bool>> = OnceLock::new();
    let t = T.get_or_init(|| {
        let mut v = vec![false; SPECIES.len()];
        for i in 0..ITEMS.len() {
            for (base, _) in ItemId(i as u16).data().mega_stone {
                v[base.0 as usize] = true;
            }
        }
        v
    });
    t.get(s.0 as usize).copied().unwrap_or(false)
}

/// Natures for the speed range: (lowering speed, raising speed).
fn speed_natures() -> (u8, u8) {
    static N: OnceLock<(u8, u8)> = OnceLock::new();
    *N.get_or_init(|| {
        let lo = NATURES.iter().position(|n| n.minus == Some(Stat::Spe)).unwrap_or(0) as u8;
        let hi = NATURES.iter().position(|n| n.plus == Some(Stat::Spe)).unwrap_or(0) as u8;
        (lo, hi)
    })
}

// ------------------------------------------------------------------ helpers

#[inline]
fn clip(x: f32, lo: f32, hi: f32) -> f32 {
    if x.is_finite() {
        x.clamp(lo, hi)
    } else {
        0.0
    }
}

#[inline]
fn b01(x: bool) -> f32 {
    x as u8 as f32
}

fn boost_scalar(s: i8, acc_eva: bool) -> f32 {
    let s = s.clamp(-6, 6) as f32;
    let d = if acc_eva { 3.0 } else { 2.0 };
    let m = if s >= 0.0 { (d + s) / d } else { d / (d - s) };
    clip(m.log2() / 2.0, -1.0, 1.0)
}

fn status_index(s: Status) -> Option<usize> {
    match s {
        Status::Brn => Some(0),
        Status::Frz => Some(1),
        Status::Par => Some(2),
        Status::Psn => Some(3),
        Status::Slp => Some(4),
        Status::Tox => Some(5),
        Status::None => None,
    }
}

fn item_id(i: ItemSeen) -> i32 {
    match i {
        ItemSeen::Unknown => vocab::ITEM_UNKNOWN,
        ItemSeen::Gone => vocab::ITEM_NONE,
        ItemSeen::Held(i) if i.0 == 0 => vocab::ITEM_NONE,
        ItemSeen::Held(i) => i.0 as i32 + 1,
    }
}

fn is_spread(t: Target) -> bool {
    matches!(t, Target::AllAdjacentFoes | Target::AllAdjacent)
}

fn chooses_target(t: Target) -> bool {
    matches!(t, Target::Normal | Target::Any | Target::AdjacentAlly | Target::AdjacentAllyOrSelf | Target::AdjacentFoe)
}

/// A move's share of the target's current HP: (expected, most), each clipped to 0..2.
fn shares(h: &Hit, hp: f32) -> (f32, f32) {
    if hp <= 0.0 {
        return (0.0, 0.0);
    }
    (clip(h.expected() / hp, 0.0, 2.0), clip(h.max_frac() / hp, 0.0, 2.0))
}

/// Facts of a move alone for a row's move slot (known, pp and the rest are set by the caller).
fn slot_facts(mv: MoveId, s: &mut [f32]) {
    let d = mv.data();
    s[S_KNOWN] = 1.0;
    s[S_POWER] = clip(d.base_power as f32 * dex_hits(mv) / 150.0, 0.0, 2.0);
    s[S_ACC] = if d.never_misses() { 1.0 } else { clip(d.accuracy as f32 / 100.0, 0.0, 1.0) };
    s[S_PRIO] = clip(d.priority as f32 / 5.0, -1.5, 1.5);
    s[S_SPREAD] = b01(is_spread(d.target));
    s[S_CAT + d.category as usize] = 1.0;
    if d.ty.is_real() {
        s[S_TYPE + d.ty as usize] = 1.0;
    }
}

// ------------------------------------------------------------------ the writer

/// What the writer reads, worked out once per observation: per-row fighters, positions and speed
/// ranges.
pub(super) struct Ctx<'a> {
    v: &'a DView,
    field: FieldView,
    /// By row.
    fighters: [Fighter; N_ROWS],
    /// The row at each position (fainted ones still standing included).
    pub(super) pos_row: [Option<usize>; N_POS],
    /// A Pokémon not fainted stands at the position.
    alive: [bool; N_POS],
    /// Effective speed range by position.
    speeds: [(f32, f32); N_POS],
    /// Some own Pokémon was picked (after team preview).
    picked: bool,
    opp_seen: usize,
}

#[inline]
fn mon<'a>(v: &'a DView, r: usize) -> &'a DMon {
    &v.sides[r / ROSTER].mons[r % ROSTER]
}

impl<'a> Ctx<'a> {
    pub(super) fn new(v: &'a DView) -> Ctx<'a> {
        let field = field_view(v);
        let fighters: [Fighter; N_ROWS] = std::array::from_fn(|r| fighter(v, r / ROSTER, r % ROSTER, false));
        let mut pos_row = [None; N_POS];
        let mut alive = [false; N_POS];
        for p in 0..N_POS {
            pos_row[p] = v.sides[p / 2].at(p % 2).map(|r| (p / 2) * ROSTER + r);
            alive[p] = pos_row[p].map_or(false, |r| !mon(v, r).fainted);
        }
        let mut c = Ctx {
            v,
            field,
            fighters,
            pos_row,
            alive,
            speeds: [(0.0, 0.0); N_POS],
            picked: v.sides[0].mons.iter().any(|m| m.brought),
            opp_seen: v.sides[1].mons.iter().filter(|m| m.brought).count(),
        };
        for p in 0..N_POS {
            if let Some(r) = c.pos_row[p] {
                c.speeds[p] = c.speed_range(r);
            }
        }
        c
    }

    /// (lowest, highest) effective speed of a row's Pokémon: ours exact; theirs from no points and a
    /// lowering nature to all points and a raising nature, the top x1.5 while no item is known. An open
    /// view: exact for both sides.
    fn speed_range(&self, r: usize) -> (f32, f32) {
        let f = &self.fighters[r];
        if r < ROSTER || self.v.open {
            let s = speed(f, &self.field) as f32;
            return (s, s);
        }
        let base = f.form.data().base_stats[5];
        let (minus, plus) = speed_natures();
        let mut lo = *f;
        lo.stats[5] = stat_from_points(base, 0, Stat::Spe, minus);
        let mut hi = *f;
        hi.stats[5] = stat_from_points(base, 32, Stat::Spe, plus);
        let mut top = speed(&hi, &self.field) as f32;
        if f.item.is_none() && !f.no_item {
            top *= 1.5;
        }
        (speed(&lo, &self.field) as f32, top)
    }

    /// Strictly first at equal priority, by the ranges (Trick Room counted).
    fn surely_before(&self, a: (f32, f32), b: (f32, f32)) -> bool {
        if self.field.trick_room {
            a.1 < b.0
        } else {
            a.0 > b.1
        }
    }

    fn hp(&self, r: usize) -> f32 {
        let m = mon(self.v, r);
        if m.fainted {
            0.0
        } else {
            clip(m.hp_pct / 100.0, 0.0, 1.0)
        }
    }

    fn moves(&self, r: usize) -> &'a [MoveId] {
        let m = mon(self.v, r);
        if r < ROSTER || self.v.open {
            &m.moves[..(m.nmoves as usize).min(4)]
        } else {
            m.moves()
        }
    }

    /// The row of the Pokémon standing at position `p`, not fainted.
    fn standing(&self, p: usize) -> Option<usize> {
        self.pos_row[p].filter(|_| self.alive[p])
    }

    /// `beside` (the target's partner on the field) stops a foe's priority move aimed at its side: Armor
    /// Tail, Queenly Majesty, Dazzling, as known. The holder as the target is the estimate's own check.
    fn stopped(&self, atk: &Fighter, mv: MoveId, beside: Option<usize>) -> bool {
        beside.map_or(false, |r| {
            matches!(self.fighters[r].ab(), "armortail" | "queenlymajesty" | "dazzling")
                && !mon(self.v, r).vols().contains(&conds::GASTROACID)
                && !matches!(atk.ab(), "moldbreaker" | "teravolt" | "turboblaze")
                && priority(atk, mv, &self.field) > 0
        })
    }

    /// `beside`: the partner of a foe's target on the field (None for a move aimed at the user's own ally).
    fn hit(&self, atk: &Fighter, mv: MoveId, def: usize, beside: Option<usize>, spread: bool) -> Hit {
        if self.stopped(atk, mv, beside) {
            return Hit::default();
        }
        estimate_mode(&self.field, atk, mv, &self.fighters[def], None, Mode { doubles: true, spread })
    }

    /// Best (expected, most) share of `def`'s current HP over `atk`'s known moves, single target; `beside`
    /// as in `hit`.
    fn best(&self, atk: usize, def: usize, beside: Option<usize>) -> (f32, f32) {
        let hp = self.hp(def);
        let mut b = (0.0f32, 0.0f32);
        for &mv in self.moves(atk) {
            if mv.is_none() {
                continue;
            }
            let (e, m) = shares(&self.hit(&self.fighters[atk], mv, def, beside, false), hp);
            b = (b.0.max(e), b.1.max(m));
        }
        b
    }

    pub(super) fn row(&self, r: usize, f: &mut [f32], ids: &mut [i32]) {
        let v = self.v;
        let own = r < ROSTER;
        let side = &v.sides[r / ROSTER];
        let m = mon(v, r);
        f[R_OWN] = b01(own);
        for t in m.types {
            if t.is_real() {
                f[R_TYPES + t as usize] = 1.0;
            }
        }
        let base = m.form.data().base_stats;
        for i in 0..6 {
            f[R_BASE + i] = clip(base[i] as f32 / 255.0, 0.0, 1.0);
        }
        let brought = if own {
            match (self.picked, m.brought) {
                (false, _) => 2,
                (true, true) => 0,
                (true, false) => 1,
            }
        } else if m.brought {
            0
        } else if self.opp_seen >= 4 {
            1
        } else {
            2
        };
        f[R_BROUGHT + brought] = 1.0;
        if own && (0..4).contains(&m.slot) {
            f[R_SLOT + m.slot as usize] = 1.0;
        }
        if m.position >= 0 {
            f[R_FIELD] = 1.0;
            f[R_FIELD + 1 + (m.position as usize).min(1)] = 1.0;
        }
        f[R_FAINTED] = b01(m.fainted);
        f[R_HP] = self.hp(r);
        if let Some(i) = status_index(m.status) {
            f[R_STATUS + i] = 1.0;
        }
        if own || v.open {
            for i in 0..6 {
                f[R_STATS + i] = clip(m.stats[i] as f32 / 400.0, 0.0, 2.0);
            }
        }
        if m.position >= 0 {
            for i in 0..7 {
                f[R_BOOSTS + i] = boost_scalar(m.boosts[i], i >= 5);
            }
            let k = codes();
            for &c in m.vols() {
                if let Some(i) = code(&k.vol, c) {
                    f[R_VOLS + i] = 1.0;
                }
            }
        }
        f[R_MEGA] = b01(m.mega);
        f[R_MEGA + 1] = if v.open {
            assert!(m.item != ItemSeen::Unknown, "an open view knows every item");
            b01(m.can_mega.is_some() && !side.mega_used)
        } else if side.mega_used || m.mega {
            0.0
        } else {
            match m.item {
                ItemSeen::Held(it) => b01(battle::items::mega_form(it, m.form).is_some()),
                ItemSeen::Unknown if !own && has_mega(m.form) => 0.5,
                _ => 0.0,
            }
        };
        f[R_KNOWN] = b01(m.item != ItemSeen::Unknown);
        f[R_KNOWN + 1] = b01(matches!(m.item, ItemSeen::Gone) || matches!(m.item, ItemSeen::Held(i) if i.0 == 0));
        f[R_KNOWN + 2] = b01(m.ability.is_some());
        for (k, &mv) in self.moves(r).iter().enumerate().take(4) {
            if mv.is_none() {
                continue;
            }
            let s = &mut f[R_MOVES + SLOT_W * k..R_MOVES + SLOT_W * (k + 1)];
            slot_facts(mv, s);
            if own || v.open {
                let max = m.max_pp[k];
                s[S_PP] = if max > 0 { clip(m.pp[k] as f32 / max as f32, 0.0, 1.0) } else { 0.0 };
            }
            ids[4 + k] = vocab::mv(Some(mv));
        }
        ids[0] = vocab::species(Some(m.species));
        ids[1] = vocab::species(Some(m.form));
        ids[2] = item_id(m.item);
        ids[3] = vocab::ability(m.ability);
        if own || v.open {
            ids[8] = vocab::ability(m.ability);
        } else {
            let mut k = 0;
            for ab in m.form.data().abilities {
                let id = vocab::ability(Some(ab));
                if ab.0 != 0 && k < 3 && !ids[8..8 + k].contains(&id) {
                    ids[8 + k] = id;
                    k += 1;
                }
            }
        }
    }

    pub(super) fn last(&self, r: usize, f: &mut [f32], ids: &mut [i32]) {
        let side = &self.v.sides[r / ROSTER];
        let i = r % ROSTER;
        ids[1] = -1;
        match side.last[i] {
            Did::Nothing => f[L_DID] = 1.0,
            Did::Move { mv, target } => {
                f[L_DID + 1] = 1.0;
                ids[0] = vocab::mv(Some(mv));
                if let Some((rel, t)) = target {
                    let tr = rel as usize * ROSTER + t as usize % ROSTER;
                    let k = if tr == r {
                        0
                    } else if tr / ROSTER == r / ROSTER {
                        1
                    } else {
                        2
                    };
                    f[L_AIM + k] = 1.0;
                    ids[1] = tr as i32;
                }
            }
            Did::Switch => f[L_DID + 2] = 1.0,
            Did::Cant { mv, .. } => {
                f[L_DID + 3] = 1.0;
                ids[0] = vocab::mv(Some(mv));
            }
        }
        f[L_MEGA] = b01(side.last_mega[i]);
    }

    pub(super) fn field(&self, f: &mut [f32]) {
        let v = self.v;
        let k = codes();
        let since = |t: u16| v.turn.saturating_sub(t) as f32;
        f[F_TURN] = clip(v.turn as f32 / 30.0, 0.0, 1.0);
        if !v.weather.c.is_none() {
            if let Some(i) = code(&k.weather, v.weather.c) {
                f[F_WEATHER + i] = 1.0;
            }
            f[F_WEATHER_X] = b01(k.strong.contains(&v.weather.c));
            f[F_WEATHER_T] = clip(since(v.weather.since) / 8.0, 0.0, 1.0);
        }
        if !v.terrain.c.is_none() {
            if let Some(i) = code(&k.terrain, v.terrain.c) {
                f[F_TERRAIN + i] = 1.0;
            }
            f[F_TERRAIN_T] = clip(since(v.terrain.since) / 8.0, 0.0, 1.0);
        }
        for x in v.rooms() {
            if let Some(i) = code(&k.room, x.c) {
                f[F_ROOMS + i] = 1.0;
                f[F_ROOMS_T + i] = clip(since(x.since) / 5.0, 0.0, 1.0);
            }
        }
        for (rel, (flags, layers, timed)) in [(0, (F_SIDE_OWN, F_LAYERS_OWN, F_TIMED_OWN)), (1, (F_SIDE_OPP, F_LAYERS_OPP, F_TIMED_OPP))] {
            for x in v.sides[rel].conds() {
                if let Some(i) = code(&k.side, x.c) {
                    f[flags + i] = 1.0;
                }
                if let Some(i) = code(&k.timed, x.c) {
                    f[timed + i] = clip(since(x.since) / SIDE_TIMED[i].1, 0.0, 1.0);
                }
                if x.c == k.spikes {
                    f[layers] = clip(x.layers as f32 / 3.0, 0.0, 1.0);
                } else if x.c == k.tspikes {
                    f[layers + 1] = clip(x.layers as f32 / 2.0, 0.0, 1.0);
                }
            }
        }
        f[F_MEGA] = b01(v.sides[0].mega_used);
        f[F_MEGA + 1] = b01(v.sides[1].mega_used);
        for rel in 0..2 {
            let fainted = v.sides[rel].mons.iter().filter(|m| m.fainted).count() as f32;
            f[F_ALIVE + rel] = clip((4.0 - fainted) / 4.0, 0.0, 1.0);
        }
        f[F_SEEN] = clip(self.opp_seen as f32 / 4.0, 0.0, 1.0);
    }

    pub(super) fn positions(&self, out: &mut [f32]) {
        let k = codes();
        for p in 0..N_POS {
            let f = &mut out[p * POS..(p + 1) * POS];
            let side = &self.v.sides[p / 2];
            for &c in &side.slot_conds[p % 2] {
                if let Some(i) = code(&k.slot, c) {
                    f[P_SLOT + i] = 1.0;
                }
            }
            if !self.alive[p] {
                continue;
            }
            let r = self.pos_row[p].unwrap_or(0);
            f[P_OCC] = 1.0;
            f[P_SPEED] = clip(self.speeds[p].0 / 500.0, 0.0, 4.0);
            f[P_SPEED + 1] = clip(self.speeds[p].1 / 500.0, 0.0, 4.0);
            for q in 0..N_POS {
                if q == p || !self.alive[q] {
                    continue;
                }
                f[P_BEFORE + q] = b01(self.surely_before(self.speeds[p], self.speeds[q]));
                f[P_AFTER + q] = b01(self.surely_before(self.speeds[q], self.speeds[p]));
            }
            let foes = if p < 2 { 2 } else { 0 };
            for j in 0..2 {
                if !self.alive[foes + j] {
                    continue;
                }
                let (e, m) = self.best(r, self.pos_row[foes + j].unwrap_or(0), self.standing(foes + 1 - j));
                f[P_BEST + j] = e;
                f[P_BEST + 2 + j] = m;
            }
        }
    }

    fn context(&self, d: &Decision, first: Option<First>, f: &mut [f32], ids: &mut [i32]) {
        f[C_KIND + d.kind.code() as usize] = 1.0;
        if d.kind == DKind::Preview {
            return;
        }
        let pos = (d.pos as usize).min(1);
        f[C_POS + pos] = 1.0;
        ids[0] = self.pos_row[pos].map_or(-1, |r| r as i32);
        let Some(x) = first.filter(|_| pos == 1) else { return };
        f[C_FIRST] = 1.0;
        f[C_FIRST_FILLED] = b01(x.filled);
        match decode(x.action) {
            Some(TurnAction::Move { slot, loc, mega }) => {
                f[C_FIRST_KIND] = 1.0;
                f[C_FIRST_SLOT + slot as usize % 4] = 1.0;
                f[C_FIRST_LOC + (loc + 2) as usize] = 1.0;
                f[C_FIRST_MEGA] = b01(mega);
                if let Some(r) = self.pos_row[0] {
                    ids[1] = self.moves(r).get(slot as usize).map_or(0, |&m| vocab::mv(Some(m)));
                }
            }
            Some(TurnAction::Switch(s)) => {
                f[C_FIRST_KIND + 1] = 1.0;
                f[C_FIRST_SWITCH + s as usize % 4] = 1.0;
                ids[2] = self.v.sides[0].mons.iter().position(|m| m.slot == s as i8).map_or(-1, |r| r as i32);
            }
            Some(TurnAction::Pass) | None => f[C_FIRST_KIND + 2] = 1.0,
        }
    }

    pub(super) fn actions(&self, d: &Decision, out: &mut [f32], ids: &mut [i32]) {
        let mask = &d.mask[..N_TURN];
        let pos = (d.pos as usize).min(1);
        // switches: the incoming Pokémon against the foes on the field
        for s in 0..4u16 {
            let a = (SWITCH0 + s) as usize;
            if !mask[a] {
                continue;
            }
            let Some(r) = self.v.sides[0].mons.iter().position(|m| m.slot == s as i8) else { continue };
            let f = &mut out[a * ACTION..(a + 1) * ACTION];
            let me = self.speed_range(r);
            for j in 0..2 {
                if !self.alive[2 + j] {
                    continue;
                }
                let foe = self.pos_row[2 + j].unwrap_or(ROSTER);
                f[A_SW_OUT + j] = self.best(r, foe, self.standing(3 - j)).0;
                f[A_SW_IN + j] = self.best(foe, r, self.standing(1 - pos)).0;
                f[A_SW_FAST + j] = b01(self.surely_before(me, self.speeds[2 + j]));
                f[A_SW_SLOW + j] = b01(self.surely_before(self.speeds[2 + j], me));
            }
        }
        let Some(me) = self.pos_row[pos].filter(|_| self.alive[pos]) else { return };
        let moves = self.moves(me);
        // Struggle or a move outside the slots (the engine's options): action 2 alone, its row and id left zero
        let forced = d.forced;
        let ally = self.pos_row[1 - pos].filter(|_| self.alive[1 - pos]);
        let foes = [self.pos_row[2].filter(|_| self.alive[2]), self.pos_row[3].filter(|_| self.alive[3])];
        let nfoes = foes.iter().flatten().count();
        // a commanding Tatsugiri is never hit (it still makes a move spread): a move aimed at it goes to the
        // other foe
        let hit_ok = |r: Option<usize>| r.filter(|&r| !mon(self.v, r).vols().contains(&conds::COMMANDING));
        let (hfoes, hally) = ([hit_ok(foes[0]), hit_ok(foes[1])], hit_ok(ally));
        let nhit = hfoes.iter().flatten().count();
        // an open view: a locked move's one action (no target chosen) is aimed where the engine keeps it
        let kept = if self.v.open { mon(self.v, me).kept_loc } else { 0 };
        for slot in 0..4usize {
            let Some(&mv) = moves.get(slot) else { continue };
            if mv.is_none() {
                continue;
            }
            for mega in [false, true] {
                let base = slot * 5 + if mega { MEGA0 as usize } else { 0 };
                if !(0..5).any(|t| mask[base + t]) || (forced && base + 2 == FORCED as usize) {
                    continue;
                }
                let dm = mv.data();
                let atk = fighter(self.v, 0, me, mega);
                let (ty, _) = move_type(&atk, mv, &self.field);
                let spread = match dm.target {
                    Target::AllAdjacentFoes => nfoes > 1,
                    Target::AllAdjacent => nfoes + ally.is_some() as usize > 1,
                    _ => false,
                };
                // hits on foe left, foe right, ally; computed once for the slot
                let mut hit: [Option<(f32, f32)>; 3] = [None; 3];
                let mut on = |k: usize, this: &Self| -> (f32, f32) {
                    *hit[k].get_or_insert_with(|| {
                        let t = if k < 2 { hfoes[k] } else { hally };
                        let beside = if k < 2 { foes[1 - k] } else { None };
                        t.map_or((0.0, 0.0), |t| shares(&this.hit(&atk, mv, t, beside, spread), this.hp(t)))
                    })
                };
                for t in 0..5usize {
                    let a = base + t;
                    if !mask[a] {
                        continue;
                    }
                    let loc = if kept != 0 && t == 2 && !mega { kept } else { TARGET_LOCS[t] };
                    let f = &mut out[a * ACTION..(a + 1) * ACTION];
                    ids[a] = vocab::mv(Some(mv));
                    // damage by target: foe left, foe right, ally
                    let mut dmg = [(0.0f32, 0.0f32); 3];
                    let mut aim = 3;
                    if loc > 0 {
                        aim = 0;
                        let j = (loc - 1) as usize;
                        let k = if hfoes[j].is_some() { Some(j) } else if hfoes[1 - j].is_some() { Some(1 - j) } else { None };
                        if let Some(k) = k {
                            dmg[k] = on(k, self);
                        }
                    } else if loc < 0 {
                        let p = (-loc - 1) as usize;
                        if p == pos {
                            aim = 2;
                        } else {
                            aim = 1;
                            dmg[2] = on(2, self);
                        }
                    } else if is_spread(dm.target) {
                        for k in 0..2 {
                            dmg[k] = on(k, self);
                        }
                        if dm.target == Target::AllAdjacent {
                            dmg[2] = on(2, self);
                        }
                    } else if matches!(dm.target, Target::RandomNormal) || chooses_target(dm.target) {
                        let n = nhit.max(1) as f32;
                        for k in 0..2 {
                            let (e, m) = on(k, self);
                            dmg[k] = (e / n, m);
                        }
                    }
                    for k in 0..3 {
                        f[A_DMG + k] = dmg[k].0;
                        f[A_DMG_MAX + k] = dmg[k].1;
                    }
                    f[A_PRIO] = clip(priority(&atk, mv, &self.field) as f32 / 5.0, -1.5, 1.5);
                    f[A_ACC] = if dm.never_misses() { 1.0 } else { clip(dm.accuracy as f32 / 100.0, 0.0, 1.0) };
                    f[A_POWER] = clip(dm.base_power as f32 * dex_hits(mv) / 150.0, 0.0, 2.0);
                    f[A_CAT + dm.category as usize] = 1.0;
                    if ty.is_real() {
                        f[A_TYPE + ty as usize] = 1.0;
                    }
                    if dm.category != Category::Status {
                        for k in 0..2 {
                            if let Some(t) = foes[k] {
                                f[A_EFF + k] = clip(type_multiplier(ty, mon(self.v, t).types) / 4.0, 0.0, 1.0);
                            }
                        }
                    }
                    f[A_SPREAD] = b01(spread);
                    f[A_AIM + aim] = 1.0;
                    f[A_MEGA] = b01(mega);
                }
            }
        }
    }
}
