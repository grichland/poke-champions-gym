//! What the estimate and the Players read of one Pokémon and of the field, filled from a Battle by
//! fixed rules (PROJECT.md D7): own Pokémon from the set, the opponent's from what was revealed, with
//! neutral nature, no stat points and no item for everything unrevealed.

use battle::{items, Active, Battle, ItemState, Side, VolDetail, Who, N_BOOSTS, R_GRAVITY, R_MAGICROOM};
use cg_engine::sim::calc::{apply_stage, chain, modify, stat_from_points};
use cg_engine::sim::data::*;

/// Volatile conditions the estimate reads.
pub mod vf {
    /// Magnet Rise (ungrounded).
    pub const MAGNETRISE: u16 = 1 << 0;
    /// Smack Down (grounded).
    pub const SMACKDOWN: u16 = 1 << 1;
    /// Ingrain (grounded).
    pub const INGRAIN: u16 = 1 << 2;
    /// Flash Fire activated (Fire moves x1.5).
    pub const FLASHFIRE: u16 = 1 << 3;
    /// Charge (the next Electric move doubled).
    pub const CHARGE: u16 = 1 << 4;
    /// Behind a Substitute.
    pub const SUBSTITUTE: u16 = 1 << 5;
    /// Confused.
    pub const CONFUSION: u16 = 1 << 6;
    /// Drowsy from Yawn.
    pub const YAWN: u16 = 1 << 7;
    /// Taunted.
    pub const TAUNT: u16 = 1 << 8;
    /// Unburden doubling its Speed: its item was lost since it entered and it holds none.
    pub const UNBURDEN: u16 = 1 << 9;
    /// Slow Start halving its Speed (the 5 turns after entering).
    pub const SLOWSTART: u16 = 1 << 10;
    /// Protosynthesis or Quark Drive raising Speed (x1.5).
    pub const SPEED_BOOST: u16 = 1 << 11;
    /// Unburden may be doubling its Speed: its item is gone but the Battle cannot date the loss (it has
    /// left the field since its first entry); `speed` leaves it out, turn order takes both.
    pub const UNBURDEN_MAYBE: u16 = 1 << 12;
    /// The bits that follow the ability (dropped when it changes, e.g. by Mega Evolution).
    pub const ABILITY_BITS: u16 = UNBURDEN | SLOWSTART | SPEED_BOOST | UNBURDEN_MAYBE;
}

/// One Pokémon as an attacker or a defender.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fighter {
    /// Its side.
    pub side: Side,
    /// Its place in the Battle; None for a species known only from preview.
    pub who: Option<Who>,
    /// The current form (a Mega form after Mega Evolution).
    pub form: SpeciesId,
    /// Current types (the second is Typeless for a single type).
    pub types: [Type; 2],
    /// HP, Atk, Def, SpA, SpD, Spe: own exact, the opponent's by the fixed rule.
    pub stats: [u16; 6],
    /// Stat stages, -6..=6.
    pub boosts: [i8; N_BOOSTS],
    /// Own, or revealed; None when unknown.
    pub ability: Option<AbilityId>,
    /// Held and known, and not suppressed (Magic Room, Klutz).
    pub item: Option<ItemId>,
    /// It is known to hold no item (own with none, or the opponent's was used up or removed).
    pub no_item: bool,
    /// Its major status.
    pub status: Status,
    /// Percent of max HP, 0..=100.
    pub hp: f32,
    /// Volatile bits ([`vf`]).
    pub vols: u16,
    /// It is on the field.
    pub active: bool,
}

/// Nature and stat points of opposing Pokémon by preview slot, for a caller that knows more than the fixed
/// rule (`with_opp_builds`); none outside such a call.
pub type OppBuilds = [Option<(u8, [u8; 6])>; 6];

thread_local! {
    /// The builds, and the preview slots whose item the caller's fill wrote without it being shown.
    static OPP_BUILDS: std::cell::Cell<Option<(OppBuilds, [bool; 6])>> = const { std::cell::Cell::new(None) };
}

/// Runs `f` with the opponent's stats taken from `builds` where given (restored afterwards, also on a panic).
pub fn with_opp_builds<R>(builds: OppBuilds, f: impl FnOnce() -> R) -> R {
    with_opp_fill(builds, [false; 6], f)
}

/// `with_opp_builds` for a Battle whose opposing items were filled from a guess or the truth: `unshown`
/// (`items_unshown` of the Battle before the fill) marks the preview slots whose item the real Battle never
/// showed, so a filled "no item" there is not a lost one (no Unburden).
pub fn with_opp_fill<R>(builds: OppBuilds, unshown: [bool; 6], f: impl FnOnce() -> R) -> R {
    struct Restore(Option<(OppBuilds, [bool; 6])>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OPP_BUILDS.with(|c| c.set(self.0));
        }
    }
    let _r = Restore(OPP_BUILDS.with(|c| c.replace(Some((builds, unshown)))));
    f()
}

/// The nature and points given for an opposing preview slot by `with_opp_builds`.
pub fn opp_build(slot: usize) -> Option<(u8, [u8; 6])> {
    OPP_BUILDS.with(|c| c.get()).and_then(|b| b.0[slot % 6])
}

/// The opposing preview slots whose item `b` has not shown (`ItemState::Unknown`).
pub fn items_unshown(b: &Battle) -> [bool; 6] {
    std::array::from_fn(|i| b.sides[1].team[i].item == ItemState::Unknown)
}

/// The item of this opposing preview slot was filled by the caller of `with_opp_fill`, never shown.
fn item_unshown(slot: usize) -> bool {
    OPP_BUILDS.with(|c| c.get()).map_or(false, |b| b.1[slot % 6])
}

/// Stats of a form with a nature and stat points.
pub fn build_stats(sp: SpeciesId, nature: u8, points: [u8; 6]) -> [u16; 6] {
    let base = sp.data().base_stats;
    let mut out = [0u16; 6];
    for (i, st) in [Stat::Hp, Stat::Atk, Stat::Def, Stat::Spa, Stat::Spd, Stat::Spe].into_iter().enumerate() {
        out[i] = stat_from_points(base[i], points[i], st, nature);
    }
    out
}

/// Stats of a species with neutral nature and no stat points (the fixed rule for unknown sets).
pub fn neutral_stats(sp: SpeciesId) -> [u16; 6] {
    let base = sp.data().base_stats;
    let neutral = nature_from_id("serious").unwrap_or(0);
    let mut out = [0u16; 6];
    for (i, st) in [Stat::Hp, Stat::Atk, Stat::Def, Stat::Spa, Stat::Spd, Stat::Spe].into_iter().enumerate() {
        out[i] = stat_from_points(base[i], 0, st, neutral);
    }
    out
}

/// Own stats in a form other than the set's species (Mega): exact when nature and points were read,
/// otherwise the shown stat plus the change in base stat (exact for a neutral nature).
pub fn own_form_stats(b: &Battle, slot: usize, form: SpeciesId) -> [u16; 6] {
    let set = &b.sets[slot];
    if form == set.species || set.stats[0] == 0 {
        return set.stats;
    }
    let base = set.species.data().base_stats;
    let fb = form.data().base_stats;
    let mut out = set.stats;
    for i in 1..6 {
        let st = [Stat::Hp, Stat::Atk, Stat::Def, Stat::Spa, Stat::Spd, Stat::Spe][i];
        out[i] = match (set.nature, set.points) {
            (Some(n), Some(p)) => stat_from_points(fb[i], p[i], st, n),
            _ => (set.stats[i] as i32 + fb[i] as i32 - base[i] as i32).max(1) as u16,
        };
    }
    out
}

/// The Mega form `w` would take by Mega Evolving at the start of this turn: its side has not Mega Evolved,
/// it is not a Mega, and its item (`stone` when given, else the held one the Battle shows) is a stone for
/// its current form.
pub fn mega_form_now(b: &Battle, w: Who, stone: Option<ItemId>) -> Option<SpeciesId> {
    let m = b.mon(w);
    if b.side(w.side).mega_used || m.mega || m.fainted {
        return None;
    }
    let held = match m.item {
        ItemState::Held(i) => Some(i),
        _ => None,
    };
    let it = if w.side == Side::Own { held } else { stone.or(held) }?;
    let form = if w.side == Side::Own { m.form.unwrap_or(b.sets[w.slot as usize].species) } else { m.form.or(m.species).or(m.preview)? };
    items::mega_form(it, form)
}

/// `f` as it would be after Mega Evolving with `stone`: the Mega form, its types and first ability, the
/// stone held, and stats from `build` (nature, points; HP kept) or else `f`'s stats plus the change in base
/// stat (exact for a neutral nature). The speed bits that follow the old ability are dropped. None when
/// the stone gives `f.form` no Mega.
pub fn mega_fighter(f: &Fighter, stone: ItemId, build: Option<(u8, [u8; 6])>) -> Option<Fighter> {
    let form = items::mega_form(stone, f.form)?;
    let mut o = *f;
    o.form = form;
    o.types = form.data().types;
    let ab = form.data().abilities[0];
    if ab.0 != 0 {
        o.ability = Some(ab);
    }
    o.item = Some(stone);
    o.no_item = false;
    o.stats = match build {
        Some((n, p)) => build_stats(form, n, p),
        None => {
            let (bb, mb) = (f.form.data().base_stats, form.data().base_stats);
            let mut s = f.stats;
            for i in 1..6 {
                s[i] = (f.stats[i] as i32 + mb[i] as i32 - bb[i] as i32).max(1) as u16;
            }
            s
        }
    };
    o.stats[0] = f.stats[0];
    if o.ability != f.ability {
        o.vols &= !vf::ABILITY_BITS;
    }
    Some(o)
}

/// HP lost on switching in now to `f`'s side, as a fraction of its max HP: Stealth Rock (max HP x 2^Rock
/// effectiveness / 8) and Spikes (3, 4, 6 x max HP / 24 for 1-3 layers) when grounded, each rounded down
/// and at least 1 as the engine deals it; 0 with Magic Guard or Heavy-Duty Boots. Toxic Spikes and Sticky Web
/// deal nothing. Read as it enters: the form's own types, no volatiles.
pub fn hazard_loss(b: &Battle, f: &Fighter, field: &FieldView) -> f32 {
    if f.ab() == "magicguard" || f.it() == "heavydutyboots" {
        return 0.0;
    }
    let conds = &b.side(f.side).conds;
    let idx = |id: &str| battle::SIDE_CONDS.iter().position(|c| *c == id).unwrap();
    let entering = Fighter { types: f.form.data().types, vols: 0, ..*f };
    let max = f.max_hp() as f64;
    let mut lost = 0.0;
    if conds[idx("stealthrock")].is_some() {
        let tm: i32 = entering.types.iter().filter(|t| t.is_real()).map(|&t| effectiveness(Type::Rock, t)).sum();
        lost += (max * 2f64.powi(tm.clamp(-6, 6)) / 8.0).floor().max(1.0);
    }
    if let Some(c) = conds[idx("spikes")] {
        if grounded(&entering, field) {
            let n = [0.0, 3.0, 4.0, 6.0][c.layers.clamp(1, 3) as usize];
            lost += (n * max / 24.0).floor().max(1.0);
        }
    }
    (lost / max) as f32
}

fn vol_flags(a: &Active) -> u16 {
    let mut f = 0;
    for v in a.vols.iter().flatten() {
        f |= match v.cond {
            c if c == conds::MAGNETRISE => vf::MAGNETRISE,
            c if c == conds::SMACKDOWN => vf::SMACKDOWN,
            c if c == conds::INGRAIN => vf::INGRAIN,
            c if c == conds::FLASHFIRE => vf::FLASHFIRE,
            c if c == conds::CHARGE => vf::CHARGE,
            c if c == conds::SUBSTITUTE => vf::SUBSTITUTE,
            c if c == conds::CONFUSION => vf::CONFUSION,
            c if c == conds::YAWN => vf::YAWN,
            c if c == conds::TAUNT => vf::TAUNT,
            // Detail: the boosted stat, 0 atk 1 def 2 spa 3 spd 4 spe.
            c if (c == conds::PROTOSYNTHESIS || c == conds::QUARKDRIVE) && v.detail == VolDetail::Num(4) => vf::SPEED_BOOST,
            _ => 0,
        };
    }
    f
}

/// It has lost a held item: a used-up or removed item the Battle names, or (ours) any item gone from a set
/// that held one. Theirs with no named item counts only as the Battle's own unnamed loss (a Trick or a
/// theft); a Battle filled from a set with no item (`obs::reveal`, a usage fill) also writes `Gone(None)`,
/// so a fill must say which items it wrote (`with_opp_fill`) or clear the Unburden bits itself (obs).
pub fn item_lost(b: &Battle, w: Who) -> bool {
    match b.mon(w).item {
        ItemState::Gone(Some(_)) => true,
        ItemState::Gone(None) if w.side == Side::Own => b.sets[w.slot as usize].item.is_some(),
        ItemState::Gone(None) => !item_unshown(w.slot as usize),
        _ => false,
    }
}

/// The speed bits of an active Pokémon that follow its ability `ab` (the engine's Unburden volatile, Slow
/// Start's counter, the Protosynthesis / Quark Drive volatile with Speed as the best stat).
fn ability_bits(b: &Battle, w: Who, ab: Option<AbilityId>, vols: u16) -> u16 {
    let m = b.mon(w);
    match ab.map(|a| a.id()) {
        Some("unburden") => {
            // The Battle does not date the loss: counted only while it has never left the field since its
            // first entry (an item is lost only on the field).
            match (item_lost(b, w), m.entries <= 1) {
                (true, true) => vf::UNBURDEN,
                (true, false) => vf::UNBURDEN_MAYBE,
                _ => 0,
            }
        }
        Some("slowstart") if slow_start(b, w) => vf::SLOWSTART,
        Some("protosynthesis") | Some("quarkdrive") => vols & vf::SPEED_BOOST,
        _ => 0,
    }
}

/// The turn the active `w` came in: a lead counts as turn 0, before turn 1, also when its entry is written
/// under turn 1's heading (as the environment and the live game write it).
pub fn entry_turn(b: &Battle, w: Who) -> u16 {
    let (a, m) = (&b.side(w.side).active, b.mon(w));
    if m.was_lead && m.entries == 1 && a.entered <= 1 {
        0
    } else {
        a.entered
    }
}

/// Slow Start's counter for the active `w` at this turn's decision (the engine's): 5 when the ability
/// starts, lowered at each end of turn once it has been on the field a whole turn. From entry on turn e
/// (`entry_turn`): 5 on turn e + 1, on to the end of turn e + 5. Gained on the field later (Skill Swap,
/// Role Play, Trace, Entrainment, Doodle: an `ability_change` row on turn s), the counter starts then and is
/// lowered at that turn's end too: on to the end of turn s + 4.
pub fn slow_start_counter(b: &Battle, w: Who) -> u16 {
    let a = &b.side(w.side).active;
    let e = entry_turn(b, w);
    let end = match a.ability_turn {
        Some(s) if s > e => s.saturating_add(4),
        _ => e.saturating_add(5),
    };
    end.saturating_add(1).saturating_sub(b.turn).min(5)
}

fn slow_start_left(b: &Battle, w: Who) -> bool {
    slow_start_counter(b, w) > 0
}

/// The active `w` has Slow Start (as the Battle shows its ability), not suppressed by Gastro Acid
/// (Neutralizing Gas has no legal holder in Reg M-D), and its halving is still on.
pub fn slow_start(b: &Battle, w: Who) -> bool {
    let a = &b.side(w.side).active;
    let suppressed = a.vols.iter().flatten().any(|v| v.cond == conds::GASTROACID);
    b.active(w.side) == Some(w) && b.mon(w).ability.map(|a| a.id()) == Some("slowstart") && !suppressed && slow_start_left(b, w)
}

/// Volatile bits of an active Pokémon with ability `ab`.
fn active_flags(b: &Battle, w: Who, ab: Option<AbilityId>) -> u16 {
    let v = vol_flags(&b.side(w.side).active);
    (v & !vf::ABILITY_BITS) | ability_bits(b, w, ab, v)
}

/// The volatile condition `c` on the active Pokémon of a side.
pub fn has_vol(b: &Battle, side: Side, c: Cond) -> Option<VolDetail> {
    b.side(side).active.vols.iter().flatten().find(|v| v.cond == c).map(|v| v.detail)
}

impl Fighter {
    /// A Pokémon of either side as the Battle shows it now. `mega`: our active one as it would be after
    /// Mega Evolving this turn.
    pub fn of(b: &Battle, w: Who, mega: bool) -> Fighter {
        match w.side {
            Side::Own => Fighter::own(b, w.slot as usize, mega),
            Side::Opp => Fighter::opp(b, w.slot as usize),
        }
    }

    /// Our Pokémon of team slot `slot`, exact from the set and the Battle. `mega`: as it would be after
    /// Mega Evolving this turn.
    pub fn own(b: &Battle, slot: usize, mega: bool) -> Fighter {
        let w = Who { side: Side::Own, slot: slot as u8 };
        let m = b.mon(w);
        let set = &b.sets[slot];
        let side = b.side(Side::Own);
        let active = b.active(Side::Own) == Some(w);
        let mut form = m.form.unwrap_or(set.species);
        let mut mega_form = None;
        if mega {
            if let ItemState::Held(it) = m.item {
                mega_form = items::mega_form(it, form);
            }
        }
        if let Some(f) = mega_form {
            form = f;
        }
        let mut stats = own_form_stats(b, slot, form);
        let mut types = form.data().types;
        if active && mega_form.is_none() {
            if let Some(t) = b.types(w) {
                types = t;
            }
            if let Some(sp) = side.active.transformed {
                // Transform copies everything but HP; the target's stats are known only if it was ours.
                let hp = stats[0];
                stats = neutral_stats(sp);
                stats[0] = hp;
                form = sp;
            }
        }
        let mut ability = m.ability;
        if let Some(f) = mega_form {
            let ab = f.data().abilities;
            if ab[0].0 != 0 {
                ability = Some(ab[0]);
            }
        }
        let (item, no_item) = item_of(b, m.item, ability);
        Fighter {
            side: Side::Own,
            who: Some(w),
            form,
            types,
            stats,
            boosts: if active { side.active.boosts } else { [0; N_BOOSTS] },
            ability,
            item,
            no_item,
            status: m.status,
            hp: m.hp,
            vols: if active { active_flags(b, w, ability) } else { 0 },
            active,
        }
    }

    /// The opposing Pokémon of preview slot `slot`, from what was revealed and the fixed rule (or the
    /// builds of `with_opp_builds`).
    pub fn opp(b: &Battle, slot: usize) -> Fighter {
        let w = Who { side: Side::Opp, slot: slot as u8 };
        let m = b.mon(w);
        let side = b.side(Side::Opp);
        let active = b.active(Side::Opp) == Some(w);
        let mut form = m.form.or(m.species).or(m.preview).unwrap_or_default();
        if active {
            if let Some(sp) = side.active.transformed {
                form = sp;
            }
        }
        let stats = match opp_build(slot) {
            Some((n, p)) => build_stats(form, n, p),
            None => neutral_stats(form),
        };
        let types = if active { b.types(w).unwrap_or(form.data().types) } else { form.data().types };
        let (item, no_item) = item_of(b, m.item, m.ability);
        Fighter {
            side: Side::Opp,
            who: Some(w),
            form,
            types,
            stats,
            boosts: if active { side.active.boosts } else { [0; N_BOOSTS] },
            ability: m.ability,
            item,
            no_item,
            status: m.status,
            hp: m.hp,
            vols: if active { active_flags(b, w, m.ability) } else { 0 },
            active,
        }
    }

    /// Our or their Pokémon as it would be after Mega Evolving at the start of this turn; None when it
    /// cannot now (`mega_form_now`). Ours: exact (`own` with `mega`). Theirs: `stone` stands for the held item
    /// when given (a truth), `build` for nature and points (else `opp_build`, else the fixed rule).
    pub fn mega_now(b: &Battle, w: Who, stone: Option<ItemId>, build: Option<(u8, [u8; 6])>) -> Option<Fighter> {
        mega_form_now(b, w, stone)?;
        match w.side {
            Side::Own => Some(Fighter::own(b, w.slot as usize, true)),
            Side::Opp => {
                let it = stone.or(match b.mon(w).item {
                    ItemState::Held(i) => Some(i),
                    _ => None,
                })?;
                mega_fighter(&Fighter::opp(b, w.slot as usize), it, build.or(opp_build(w.slot as usize)))
            }
        }
    }

    /// A species known only by name (opponent's preview): neutral stats, nothing revealed, full HP.
    pub fn species(sp: SpeciesId, side: Side) -> Fighter {
        Fighter {
            side,
            who: None,
            form: sp,
            types: sp.data().types,
            stats: neutral_stats(sp),
            boosts: [0; N_BOOSTS],
            ability: None,
            item: None,
            no_item: false,
            status: Status::None,
            hp: 100.0,
            vols: 0,
            active: false,
        }
    }

    /// Max HP (at least 1).
    pub fn max_hp(&self) -> u32 {
        self.stats[0].max(1) as u32
    }
    /// Current HP from the percentage, rounded; at least 1 while it has any HP.
    pub fn cur_hp(&self) -> u32 {
        ((self.hp.clamp(0.0, 100.0) as f64 * self.max_hp() as f64 / 100.0).round() as u32).max(if self.hp > 0.0 { 1 } else { 0 })
    }
    /// Whether `t` is one of its current types.
    pub fn has_type(&self, t: Type) -> bool {
        self.types.contains(&t)
    }
    /// The ability id ("" when unknown).
    pub fn ab(&self) -> &'static str {
        self.ability.map_or("", |a| a.id())
    }
    /// The item id ("" when none or unknown).
    pub fn it(&self) -> &'static str {
        self.item.map_or("", |i| i.id())
    }
    /// Weight in hectograms, doubled by Heavy Metal and halved by Light Metal (at least 1).
    pub fn weight_hg(&self) -> u32 {
        let w = self.form.data().weight_hg.max(1);
        match self.ab() {
            "heavymetal" => w * 2,
            "lightmetal" => (w / 2).max(1),
            _ => w,
        }
    }
}

/// The usable item and whether it is known to hold none, from the Battle's item state.
fn item_of(b: &Battle, st: ItemState, ability: Option<AbilityId>) -> (Option<ItemId>, bool) {
    match st {
        ItemState::Held(i) => {
            let suppressed = b.field.rooms[R_MAGICROOM].is_some() || ability.map(|a| a.id()) == Some("klutz");
            (if suppressed { None } else { Some(i) }, false)
        }
        ItemState::Gone(_) => (None, true),
        ItemState::Unknown => (None, false),
    }
}

/// Weather, terrain, rooms and side conditions as the estimate reads them.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct FieldView {
    /// The weather; None while a revealed Cloud Nine or Air Lock is on the field.
    pub weather: Option<Cond>,
    /// The terrain.
    pub terrain: Option<Cond>,
    /// Gravity is up.
    pub gravity: bool,
    /// Trick Room is up.
    pub trick_room: bool,
    /// Wonder Room is up.
    pub wonder_room: bool,
    /// Per side (0 own, 1 opponent): Reflect, Light Screen, Aurora Veil, Tailwind, Safeguard.
    pub screens: [[bool; 5]; 2],
}

impl FieldView {
    /// The field as the Battle shows it now.
    pub fn of(b: &Battle) -> FieldView {
        let mut f = FieldView::default();
        let suppressed = [Side::Own, Side::Opp].iter().any(|&s| {
            b.active(s).and_then(|w| b.mon(w).ability).map_or(false, |a| a.data().suppress_weather)
        });
        if !suppressed {
            f.weather = b.field.weather.map(|t| t.cond);
        }
        f.terrain = b.field.terrain.map(|t| t.cond);
        f.trick_room = b.field.rooms[0].is_some();
        f.wonder_room = b.field.rooms[2].is_some();
        f.gravity = b.field.rooms[R_GRAVITY].is_some();
        for s in 0..2 {
            for i in 0..5 {
                f.screens[s][i] = b.sides[s].conds[i].is_some();
            }
        }
        f
    }
    /// Sun or harsh sun is up.
    pub fn sun(&self) -> bool {
        matches!(self.weather.map(|c| c.id()), Some("sunnyday") | Some("desolateland"))
    }
    /// Rain or heavy rain is up.
    pub fn rain(&self) -> bool {
        matches!(self.weather.map(|c| c.id()), Some("raindance") | Some("primordialsea"))
    }
    /// Sandstorm is up.
    pub fn sand(&self) -> bool {
        self.weather == Some(conds::SANDSTORM)
    }
    /// Snow (or hail) is up.
    pub fn snow(&self) -> bool {
        matches!(self.weather.map(|c| c.id()), Some("snowscape") | Some("hail"))
    }
    /// Whether the terrain is the one with id `id` (e.g. "electricterrain").
    pub fn terrain_is(&self, id: &str) -> bool {
        self.terrain.map(|c| c.id()) == Some(id)
    }
}

/// Showdown's isGrounded from what is known.
pub fn grounded(f: &Fighter, field: &FieldView) -> bool {
    if field.gravity || f.it() == "ironball" || f.vols & (vf::SMACKDOWN | vf::INGRAIN) != 0 {
        return true;
    }
    !(f.has_type(Type::Flying) || f.ab() == "levitate" || f.it() == "airballoon" || f.vols & vf::MAGNETRISE != 0)
}

/// Effective speed (getActionSpeed without the random tie): stage, then the known modifiers.
pub fn speed(f: &Fighter, field: &FieldView) -> u32 {
    let mut s = apply_stage(f.stats[5] as u32, f.boosts[Stat::Spe.boost_index()]);
    let mut m = 4096;
    let doubled = match f.ab() {
        "swiftswim" => field.rain(),
        "chlorophyll" => field.sun(),
        "sandrush" => field.sand(),
        "slushrush" => field.snow(),
        "surgesurfer" => field.terrain_is("electricterrain"),
        _ => false,
    };
    if doubled {
        m = chain(m, 8192);
    }
    if f.ab() == "quickfeet" && f.status != Status::None {
        m = chain(m, 6144);
    }
    if f.vols & vf::UNBURDEN != 0 {
        m = chain(m, 8192);
    }
    if f.vols & vf::SLOWSTART != 0 {
        m = chain(m, 2048);
    }
    if f.vols & vf::SPEED_BOOST != 0 {
        m = chain(m, 6144);
    }
    match f.it() {
        "choicescarf" => m = chain(m, 6144),
        "ironball" => m = chain(m, 2048),
        _ => {}
    }
    let side = if f.side == Side::Own { 0 } else { 1 };
    if field.screens[side][3] {
        m = chain(m, 8192);
    }
    s = modify(s, m);
    if f.status == Status::Par && f.ab() != "quickfeet" {
        s = s / 2;
    }
    s.min(10000)
}

/// (lowest, highest) effective speed: an Unburden the Battle cannot date (`vf::UNBURDEN_MAYBE`) may be
/// doubling it.
pub fn speed_range(f: &Fighter, field: &FieldView) -> (u32, u32) {
    let s = speed(f, field);
    if f.vols & vf::UNBURDEN_MAYBE != 0 && f.vols & vf::UNBURDEN == 0 {
        let mut d = *f;
        d.vols |= vf::UNBURDEN;
        (s, speed(&d, field))
    } else {
        (s, s)
    }
}

/// T-13: strictly faster after Trick Room; equal speed is faster for neither.
pub fn outspeeds(a: &Fighter, d: &Fighter, field: &FieldView) -> bool {
    let (x, y) = (speed(a, field), speed(d, field));
    if field.trick_room {
        x < y
    } else {
        x > y
    }
}
