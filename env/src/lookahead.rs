//! `lookahead`: a built-in Player that plays each of its legal actions against each action it thinks the
//! opponent may take, on an engine State built from its own Battle (`from_battle`), samples the turn's
//! outcomes with the engine's probabilities, scores each line by the rewards along it and keeps the action
//! whose worst replies are best. Unknown opposing sets follow `from_battle`'s fixed rule (revealed moves,
//! item and ability; Serious, no points) with one fixed fill for unrevealed moves (`placeholder_moves`, from
//! public species data), or with `worlds` above 1 are drawn from a static build table (`sets::BuildTable`).
//!
//! - Position: per side, for each Pokemon not fainted, its HP fraction plus a standing value
//!   10 x (share + (1 - share) x sqrt(HP fraction)); ours minus theirs; a won game +100, a lost one -100.
//!   Opposing Pokemon not yet shown stand at full HP (as the State has them).
//! - Reward of a turn: the change of the position over it. A line scores the sum of its rewards, a gain at
//!   turn t (1 for the first) times discount^(t-1), a loss in full; then, unless the game is over, less the
//!   one hit (`onehit`): the value our active would lose to the opposing active's strongest attack next turn
//!   (`players::estimate` on the line's last State, times its accuracy).
//! - Opponent: every choice its State offers (moves, Mega, switches), except switches to Pokemon it has
//!   not shown. Unseen brought Pokemon are the lowest unseen preview indices.
//! - Ours: every legal action, a move and its Mega variant both when both are legal (the Mega one listed
//!   first, so it wins an exact tie); `megaonly`: at the first turn the Mega variants only, as before.
//! - Score of an action: the mean over its `replies` worst opponent actions of the mean over `samples`
//!   draws of the line's score (1 reply: maximin). Ties go to the lower action index. Draws share seeds
//!   across our actions (common random numbers).
//! - Deeper (`depth` 2 and up): the best `width` actions of the one-turn search, each against its `width`
//!   worst replies, are re-scored from each drawn position by a search one turn shorter with one draw per
//!   pair, which narrows the same way below; a line ends where we do not choose a turn (a faint).
//! - Replace: each replacement is scored by a search of `depth` - 1 turns (at least 1, one draw per pair)
//!   from where it leads; the replacement and the next turn both count as turn 1.
//! - Worlds (`worlds` N above 1): N draws of a build for each opposing Pokemon whose build is not given,
//!   from the builds that agree with all it revealed (moves, item, ability, Mega), weighted by count, no
//!   item another of theirs holds or was drawn (when that leaves none, the item rule is dropped); species
//!   with no candidate keep the fixed rule. Action scores are averaged over the worlds; deeper search takes
//!   the best actions by the averaged one-turn score. The table: `builds` (a file) else the pool in use (the
//!   shipped one in a live Session).
//! - Team preview: the three with the best worst-case matchup (`players::matchup`) over the six shown,
//!   the one with the best worst case leading.
//! - No State (a replace request before its rows with nobody left, ...): max damage decides.
//! - Defaults: depth 2, width 3, five worlds (`sets=` or `oracle=1` without `worlds`: one world).

use crate::batch::{battle_options, choice_of, each_turn_action};
use crate::from_battle::{state_from_battle, OppGuess};
use crate::sets::BuildTable;
use crate::teams::mix;
use battle::{legal, Battle, ItemState, MonState, ReqKind, Side, Who};
use cg_engine::sim::data::*;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{Mon, State, Winner, SINGLES_TEAM as TEAM};
use cg_engine::sim::{Choice, Kind, MonSpec};
use players::estimate::{estimate, Estimator};
use players::fired::Fired;
use players::matchup::{matchup, HeuristicParams};
use players::max_damage::single;
use players::view::{Fighter, FieldView};
use players::{MaxDamagePlayer, Player, Rng};
use std::sync::{Arc, OnceLock};

/// Deepest search `depth` allows (width 3 at depth 5 already takes about a second per decision).
pub const MAX_DEPTH: u8 = 6;
/// Most worlds `worlds` allows.
pub const MAX_WORLDS: u8 = 16;
/// A Pokemon's standing value at full HP, and a won or lost game.
pub const STAND: f64 = 10.0;
pub const WIN: f64 = 100.0;

/// Options, from the name: `lookahead`, optionally followed by `@key=value,...`; see `Config::check`. The
/// default is depth 2 with five worlds; `builtin::lookahead_config` resolves `sets=` and `oracle=1` to one
/// world unless `worlds` is given.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// turns searched, 1..=MAX_DEPTH (default 2)
    pub depth: u8,
    /// actions, and replies of each, searched deeper, 1..=11
    pub width: u8,
    /// draws per (our action, opponent action) pair
    pub samples: u8,
    /// opponent actions averaged per action, worst first (1: maximin)
    pub replies: u8,
    /// mixed into every draw's seed
    pub seed: u64,
    /// unrevealed opposing moves: 1 a STAB placeholder per type, 2 also one coverage placeholder (without
    /// them a Pokemon that has shown no move has none, no State can be built and max damage decides)
    pub fill: u8,
    /// part of the standing value lost only at the faint, 0..=1 (1: flat)
    pub share: f64,
    /// factor per turn on gains, 0 < discount <= 1
    pub discount: f64,
    /// a line's end takes the opposing active's strongest hit on ours
    pub onehit: bool,
    /// guessed builds averaged, 1..=MAX_WORLDS (1: the single fill; default 5)
    pub worlds: u8,
    /// a builds file (`sets::BuildTable::from_json`) for `worlds`
    pub builds: Option<String>,
    /// at the first turn, with Mega Evolution offered, only the Mega variants of the moves (the former rule)
    pub megaonly: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config { depth: 2, width: 3, samples: 4, replies: 2, seed: 0, fill: 2, share: 0.25, discount: 0.9, onehit: true, worlds: 5, builds: None, megaonly: false }
    }
}

/// The options `Config::check` reads.
pub const OPTIONS: &str = "depth 1..6, width 1..11, samples 1..16, replies 1..11, seed, fill 1..2, share 0..1, discount above 0 to 1, onehit 0|1, worlds 1..16, builds=FILE (with worlds 2 or more), megaonly 0|1; and sets, oracle";

impl Config {
    /// The options a built-in name stands for; None when it is not a lookahead name or an option is bad.
    pub fn parse(name: &str) -> Option<Config> {
        Config::check(name).ok()
    }

    /// `parse` with the reason a name is refused. Options: `depth`, `width`, `samples`, `replies`, `seed`,
    /// `fill`, `share`, `discount`, `onehit`, `worlds`, `builds` (a file path without commas, read here).
    pub fn check(name: &str) -> Result<Config, String> {
        let (head, opts) = match name.split_once('@') {
            Some((h, o)) => (h, o),
            None => (name, ""),
        };
        if head != "lookahead" {
            return Err(format!("{:?} is not a lookahead name", name));
        }
        let mut c = Config::default();
        for kv in opts.split(',').filter(|s| !s.trim().is_empty()) {
            let (k, v) = kv.split_once('=').map(|(k, v)| (k.trim(), v.trim())).ok_or_else(|| format!("lookahead option {:?}: need key=value", kv))?;
            let bad = |want: &str| format!("lookahead option {}={}: need {}", k, v, want);
            let int = |lo: u64, hi: u64| v.parse::<u64>().ok().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| bad(&format!("a whole number {}..{}", lo, hi)));
            let real = |ok: &dyn Fn(f64) -> bool, want: &str| v.parse::<f64>().ok().filter(|x| x.is_finite() && ok(*x)).ok_or_else(|| bad(want));
            match k {
                "depth" => c.depth = int(1, MAX_DEPTH as u64)? as u8,
                "width" => c.width = int(1, 11)? as u8,
                "samples" => c.samples = int(1, 16)? as u8,
                "replies" => c.replies = int(1, 11)? as u8,
                "seed" => c.seed = int(0, u64::MAX)?,
                "fill" => c.fill = int(1, 2)? as u8,
                "share" => c.share = real(&|x| (0.0..=1.0).contains(&x), "a number 0..1")?,
                "discount" => c.discount = real(&|x| x > 0.0 && x <= 1.0, "a number above 0, at most 1")?,
                "onehit" => c.onehit = int(0, 1)? == 1,
                "worlds" => c.worlds = int(1, MAX_WORLDS as u64)? as u8,
                "megaonly" => c.megaonly = int(0, 1)? == 1,
                "builds" => {
                    if v.is_empty() {
                        return Err(bad("a file path"));
                    }
                    crate::sets::builds_file(v).map_err(|e| format!("lookahead option builds: {}", e))?;
                    c.builds = Some(v.to_string());
                }
                _ => return Err(format!("lookahead has no option {:?} ({})", k, OPTIONS)),
            }
        }
        if c.builds.is_some() && c.worlds < 2 {
            return Err("lookahead option builds: needs worlds=2 or more (worlds=1 is the single fixed fill)".into());
        }
        Ok(c)
    }
}

/// What one Pokemon not fainted at HP fraction `h` is worth: `h` plus its standing value.
pub fn mon_value(h: f64, share: f64) -> f64 {
    if h <= 0.0 {
        return 0.0;
    }
    h + STAND * (share + (1.0 - share) * h.sqrt())
}

fn hp_frac(m: &Mon) -> f64 {
    if m.fainted || m.hp == 0 {
        0.0
    } else {
        m.hp as f64 / m.maxhp.max(1) as f64
    }
}

fn side_value(st: &State, side: usize, share: f64) -> f64 {
    st.team(side).iter().map(|m| mon_value(hp_frac(m), share)).sum()
}

/// The position for side `us`: its side's value less the other's, and +-`WIN` for a finished game.
pub fn position(st: &State, us: usize, share: f64) -> f64 {
    let v = side_value(st, us, share) - side_value(st, 1 - us, share);
    if !st.ended {
        return v;
    }
    v + match st.winner {
        Winner::Side(s) if s as usize == us => WIN,
        Winner::Side(_) => -WIN,
        _ => 0.0,
    }
}

/// A turn's reward as a line counts it: a gain at turn `t` (1 for the first) times discount^(t-1), a loss
/// in full.
pub fn counted(r: f64, t: u32, discount: f64) -> f64 {
    if r > 0.0 {
        r * discount.powi(t.saturating_sub(1) as i32)
    } else {
        r
    }
}

fn has_cond(st: &State, side: usize, c: Cond) -> bool {
    st.sides[side].conds().iter().any(|x| x.id == c)
}

/// The field as the estimate reads it, with `us` as its own side.
fn field_view(st: &State, us: usize) -> FieldView {
    let mut f = FieldView::default();
    let suppressed = (0..2).any(|s| {
        let sd = &st.sides[s];
        sd.single_occupied() && !sd.single_mon().fainted && sd.single_mon().ability.data().suppress_weather
    });
    if !st.field.weather.id.is_none() && !suppressed {
        f.weather = Some(st.field.weather.id);
    }
    if !st.field.terrain.id.is_none() {
        f.terrain = Some(st.field.terrain.id);
    }
    for c in &st.field.pseudo[..st.field.npseudo as usize] {
        f.trick_room |= c.id == conds::TRICKROOM;
        f.wonder_room |= c.id == conds::WONDERROOM;
        f.gravity |= c.id == conds::GRAVITY;
    }
    for (s, side) in [(0, us), (1, 1 - us)] {
        for (i, c) in [conds::REFLECT, conds::LIGHTSCREEN, conds::AURORAVEIL, conds::TAILWIND, conds::SAFEGUARD].into_iter().enumerate() {
            f.screens[s][i] = has_cond(st, side, c);
        }
    }
    f
}

/// An active Pokemon of the State as the estimate reads it.
fn fighter(m: &Mon, side: Side) -> Fighter {
    Fighter {
        side,
        who: None,
        form: m.species,
        types: [m.types[0], if m.ntypes > 1 { m.types[1] } else { Type::Typeless }],
        stats: [m.maxhp, m.stats[0], m.stats[1], m.stats[2], m.stats[3], m.stats[4]],
        boosts: m.boosts,
        ability: (m.ability.0 != 0).then_some(m.ability),
        item: (!m.item.is_none()).then_some(m.item),
        no_item: m.item.is_none(),
        status: m.status,
        hp: (100.0 * hp_frac(m)) as f32,
        vols: 0,
        active: true,
    }
}

/// The value our active would lose to the opposing active's strongest attack next turn: per usable move,
/// its accuracy times the value lost to one hit at the fixed roll (HP, and the standing value at a faint);
/// the most of these. 0 when the game is over, either active is missing or fainted, or ours is behind a
/// Substitute.
pub fn one_hit(st: &State, us: usize, share: f64) -> f64 {
    let (a, b) = (&st.sides[us], &st.sides[1 - us]);
    if st.ended || !a.single_occupied() || !b.single_occupied() {
        return 0.0;
    }
    let (me, foe) = (a.single_mon(), b.single_mon());
    let h = hp_frac(me);
    if h <= 0.0 || hp_frac(foe) <= 0.0 || a.single_pos().vol(conds::SUBSTITUTE).is_some() {
        return 0.0;
    }
    let field = field_view(st, us);
    let (fm, ff) = (fighter(me, Side::Own), fighter(foe, Side::Opp));
    let lock = b.single_pos().vol(conds::CHOICELOCK).map(|v| v.mv).filter(|m| !m.is_none());
    let v0 = mon_value(h, share);
    let mut worst = 0.0f64;
    for ms in &foe.moves[..foe.nmoves as usize] {
        if ms.id.is_none() || ms.disabled || ms.pp == 0 || lock.map_or(false, |l| l != ms.id) {
            continue;
        }
        let hit = estimate(&field, &ff, ms.id, &fm, None);
        if hit.is_zero() {
            continue;
        }
        let left = h - (hit.frac() * hit.hits) as f64;
        let loss = v0 - if left <= 0.0 { 0.0 } else { mon_value(left, share) };
        worst = worst.max(hit.accuracy as f64 * loss);
    }
    worst
}

/// For each species, learnable damaging moves standing in for unrevealed attacks: one per type and one of
/// another type (coverage), each the strongest plain one (power 100 or less, 90% accuracy or more, no
/// recoil, charge, recharge, self-KO, fixed damage, multiple hits or priority) in the category of its
/// higher attacking base stat, else in the other.
fn placeholder_table() -> &'static Vec<[MoveId; 3]> {
    static T: OnceLock<Vec<[MoveId; 3]>> = OnceLock::new();
    T.get_or_init(|| {
        (0..SPECIES.len())
            .map(|s| {
                let sp = SpeciesId(s as u16);
                let d = sp.data();
                let phys = d.base_stats[1] >= d.base_stats[3];
                let mut out = [MoveId::NONE; 3];
                // slots 0 and 1: each type; slot 2: the strongest of any other type (coverage)
                for k in 0..3 {
                    let ty = if k < 2 { d.types[k] } else { Type::Typeless };
                    if k < 2 && (!ty.is_real() || (k == 1 && ty == d.types[0])) {
                        continue;
                    }
                    let mut best: Option<(bool, u16, MoveId)> = None;
                    for i in 1..MOVES.len() {
                        let mv = MoveId(i as u16);
                        let m = mv.data();
                        let type_ok = if k < 2 { m.ty == ty } else { !d.types.contains(&m.ty) };
                        if !type_ok || m.category == Category::Status || m.base_power == 0 || m.base_power > 100 {
                            continue;
                        }
                        let acc_ok = m.accuracy == ACC_ALWAYS || m.accuracy >= 90;
                        let plain = m.recoil.0 == 0
                            && m.flags & (flag::CHARGE | flag::RECHARGE) == 0
                            && m.selfdestruct == SelfDestruct::No
                            && m.damage == FixedDamage::None
                            && m.ohko == Ohko::No
                            && m.multihit == (0, 0)
                            && m.priority == 0;
                        if !acc_ok || !plain || !obs::can_learn(sp, mv) {
                            continue;
                        }
                        let pref = (m.category == Category::Physical) == phys;
                        let key = (pref, m.base_power, mv);
                        if best.map_or(true, |b| (key.0, key.1) > (b.0, b.1)) {
                            best = Some(key);
                        }
                    }
                    if let Some((_, _, mv)) = best {
                        out[k] = mv;
                    }
                }
                out
            })
            .collect()
    })
}

/// The fixed fill for an opposing Pokemon's moves: its revealed moves, then a placeholder for each of its
/// types no revealed damaging move has, then (`coverage`) the coverage one unless a revealed damaging move
/// is of another type; at most four.
pub fn placeholder_moves(sp: SpeciesId, revealed: &[MoveId], coverage: bool) -> Vec<MoveId> {
    let mut v: Vec<MoveId> = revealed.to_vec();
    let t = placeholder_table();
    let types = sp.data().types;
    let attacks = |pred: &dyn Fn(Type) -> bool| revealed.iter().any(|r| r.data().category != Category::Status && pred(r.data().ty));
    for (k, &mv) in t.get(sp.0 as usize).map_or(&[MoveId::NONE; 3][..], |x| &x[..]).iter().enumerate() {
        if mv.is_none() || v.len() >= 4 || v.contains(&mv) || (k == 2 && !coverage) {
            continue;
        }
        let ty = mv.data().ty;
        let has = if k < 2 { attacks(&|t| t == ty) } else { attacks(&|t| !types.contains(&t)) };
        if !has {
            v.push(mv);
        }
    }
    v
}

/// The opponent's three for `state_from_battle`: the lead, the others it has shown, then the lowest unseen
/// preview indices; and which of the three it has shown.
pub fn opponent_three(b: &Battle, fill: u8) -> (Vec<OppGuess>, [bool; TEAM]) {
    let opp = &b.sides[1];
    let mut slots: Vec<u8> = Vec::with_capacity(TEAM);
    if let Some(l) = (0..6u8).find(|&i| opp.team[i as usize].was_lead) {
        slots.push(l);
    }
    for i in 0..6u8 {
        if opp.team[i as usize].seen && !slots.contains(&i) {
            slots.push(i);
        }
    }
    let mut shown = [false; TEAM];
    for k in 0..slots.len().min(TEAM) {
        shown[k] = true;
    }
    for i in 0..6u8 {
        if slots.len() >= TEAM {
            break;
        }
        let m = &opp.team[i as usize];
        if !slots.contains(&i) && (m.preview.is_some() || m.species.is_some()) {
            slots.push(i);
        }
    }
    let guesses = slots
        .iter()
        .take(TEAM)
        .map(|&i| {
            let m = &opp.team[i as usize];
            let revealed: Vec<MoveId> = m.moves.iter().flatten().copied().filter(|x| *x != moves::STRUGGLE).collect();
            let moves = match (fill, m.species.or(m.preview)) {
                (1..=2, Some(sp)) => placeholder_moves(sp, &revealed, fill == 2),
                _ => revealed,
            };
            let (nature, points) = match players::view::opp_build(i as usize) {
                Some((n, p)) => (Some(n), Some(p)),
                None => (None, None),
            };
            OppGuess { slot: i, moves, nature, points, ..OppGuess::default() }
        })
        .collect();
    (guesses, shown)
}

/// Whether build `c` agrees with all an opposing Pokemon revealed: every move it used, the item shown or
/// lost (unless items may have changed hands, `free`), its Mega Stone when it Mega Evolved, and the ability
/// shown (not a Mega form's own).
pub fn agrees(m: &MonState, c: &MonSpec, free: bool) -> bool {
    let mv = &c.moves[..(c.nmoves as usize).min(4)];
    if m.moves.iter().flatten().any(|x| *x != moves::STRUGGLE && !mv.contains(x)) {
        return false;
    }
    if let Some(stone) = m.form.filter(|f| f.data().is_mega).and_then(|f| f.data().mega_stone) {
        if c.item != stone {
            return false;
        }
    }
    let shown_item = match m.item {
        ItemState::Held(i) | ItemState::Gone(Some(i)) => Some(i),
        _ => None,
    };
    if !free && shown_item.map_or(false, |i| i != c.item) {
        return false;
    }
    let shown_ab = m.base_ability.or(m.ability).filter(|a| !crate::from_battle::mega_form_ability(m, *a));
    shown_ab.map_or(true, |a| a == c.ability)
}

/// The opponent's three for each world (see the header), from `opponent_three`'s guesses: a Pokemon whose
/// build the caller gives (`players::view::opp_build`: the oracle, `sets=pool`) keeps its guess. One world
/// when `n` is 1 or no Pokemon has a candidate.
pub fn opponent_worlds(b: &Battle, fill: u8, table: &BuildTable, n: usize, seed: u64) -> (Vec<Vec<OppGuess>>, [bool; TEAM]) {
    let (base, shown) = opponent_three(b, fill);
    let opp = &b.sides[1];
    let free = crate::from_battle::items_may_move(b);
    // per guess: the agreeing candidates, or none (the guess stays)
    let cands: Vec<Vec<&crate::sets::Cand>> = base
        .iter()
        .map(|g| {
            let m = &opp.team[g.slot as usize];
            match m.species.or(m.preview) {
                Some(sp) if players::view::opp_build(g.slot as usize).is_none() => table.get(sp).iter().filter(|c| agrees(m, &c.spec, free)).collect(),
                _ => Vec::new(),
            }
        })
        .collect();
    if n <= 1 || cands.iter().all(|c| c.is_empty()) {
        return (vec![base], shown);
    }
    // items the other opposing Pokemon are known to hold
    let known = |slot: u8| -> Vec<ItemId> {
        (0..6u8)
            .filter(|&j| j != slot)
            .filter_map(|j| match opp.team[j as usize].item {
                ItemState::Held(i) | ItemState::Gone(Some(i)) if !i.is_none() => Some(i),
                _ => None,
            })
            .collect()
    };
    let mut worlds = Vec::with_capacity(n);
    for w in 0..n {
        let mut rng = Seeded::new(mix(seed, 0x3000 + w as u64));
        let mut drawn: Vec<ItemId> = Vec::new();
        let mut world = Vec::with_capacity(base.len());
        for (g, cs) in base.iter().zip(&cands) {
            if cs.is_empty() {
                world.push(g.clone());
                continue;
            }
            let taken = known(g.slot);
            let free_item = |c: &&&crate::sets::Cand| c.spec.item.is_none() || !(taken.contains(&c.spec.item) || drawn.contains(&c.spec.item));
            let ok: Vec<&crate::sets::Cand> = cs.iter().filter(free_item).copied().collect();
            let pool = if ok.is_empty() { cs.clone() } else { ok };
            let total: u64 = pool.iter().map(|c| c.count as u64).sum();
            let mut r = rng.next_u64() % total.max(1);
            let mut pick = pool[pool.len() - 1];
            for c in &pool {
                if r < c.count as u64 {
                    pick = *c;
                    break;
                }
                r -= c.count as u64;
            }
            let s = pick.spec;
            if !s.item.is_none() {
                drawn.push(s.item);
            }
            world.push(OppGuess { slot: g.slot, moves: s.moves[..s.nmoves as usize].to_vec(), item: Some(s.item), ability: Some(s.ability), nature: Some(s.nature), points: Some(s.evs), gender: None });
        }
        worlds.push(world);
    }
    (worlds, shown)
}

pub const RULES: &[&str] = &["decisions", "single", "search", "search_replace", "depth2", "fallback", "preview", "worlds"];
const R_DECISIONS: usize = 0;
const R_SINGLE: usize = 1;
const R_SEARCH: usize = 2;
const R_REPLACE: usize = 3;
const R_DEEP: usize = 4;
const R_FALLBACK: usize = 5;
const R_PREVIEW: usize = 6;
const R_WORLDS: usize = 7;

/// The `lookahead` Player. Keeps nothing between decisions but its rule counts and its build table (one
/// may serve many games).
pub struct LookaheadPlayer {
    pub cfg: Config,
    fallback: MaxDamagePlayer,
    est: Estimator,
    /// the builds file's table, else the pool's (set by `use_pool`), else the shipped pool's
    table: Option<Arc<BuildTable>>,
    pub fired: Fired,
}

impl LookaheadPlayer {
    pub fn new(cfg: Config) -> LookaheadPlayer {
        let table = cfg.builds.as_deref().and_then(|p| crate::sets::builds_file(p).ok());
        LookaheadPlayer { cfg, fallback: MaxDamagePlayer::default(), est: Estimator::default(), table, fired: Fired::new(RULES) }
    }
    pub fn by_name(name: &str) -> Option<LookaheadPlayer> {
        Config::parse(name).map(LookaheadPlayer::new)
    }
    fn table(&mut self) -> Arc<BuildTable> {
        static NONE: OnceLock<Arc<BuildTable>> = OnceLock::new();
        if self.cfg.worlds < 2 {
            return NONE.get_or_init(|| Arc::new(BuildTable::default())).clone();
        }
        self.table.get_or_insert_with(crate::sets::default_builds).clone()
    }
}

/// One side's choices at a State: `None` alone when it does not choose.
fn side_choices(st: &State, side: usize, shown: Option<&[bool; TEAM]>) -> Vec<Option<Choice>> {
    let o = st.options()[side];
    if !matches!(o.kind, Kind::Turn | Kind::Replace) {
        return vec![None];
    }
    let mut v = Vec::with_capacity(11);
    each_turn_action(&o, |a| {
        let ok = match (a, shown) {
            (8..=10, Some(s)) => s[(a - 8) as usize],
            _ => true,
        };
        if ok {
            if let Some(c) = choice_of(&o, a) {
                v.push(Some(c));
            }
        }
    });
    if v.is_empty() {
        // only unshown Pokemon to send in: they stand in
        each_turn_action(&o, |a| v.extend(choice_of(&o, a).map(Some)));
    }
    if v.is_empty() {
        v.push(None);
    }
    v
}

/// Mean of the `k` smallest of `row` (NaN entries, failed steps, are left out). None when all failed.
fn worst_mean(row: &[f64], k: usize) -> Option<f64> {
    let mut v: Vec<f64> = row.iter().copied().filter(|x| !x.is_nan()).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let k = k.clamp(1, v.len());
    Some(v[..k].iter().sum::<f64>() / k as f64)
}

/// The index of the best score; ties to the first (the lower action).
fn best_of(scores: &[Option<f64>]) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (i, s) in scores.iter().enumerate() {
        if let Some(x) = *s {
            if best.map_or(true, |(_, b)| x > b) {
                best = Some((i, x));
            }
        }
    }
    best.map(|b| b.0)
}

struct Search<'a> {
    cfg: &'a Config,
    us: usize,
    shown: [bool; TEAM],
}

impl Search<'_> {
    fn step(&self, st: &State, ours: Option<Choice>, theirs: Option<Choice>, seed: u64) -> Option<State> {
        let mut s = *st;
        let mut ch = [None, None];
        ch[self.us] = ours;
        ch[1 - self.us] = theirs;
        let mut r = Seeded::new(seed);
        s.step(ch, &mut r).ok().map(|_| s)
    }

    fn position(&self, st: &State) -> f64 {
        position(st, self.us, self.cfg.share)
    }

    /// The end of a line: the one hit taken, unless the game is over.
    fn leaf(&self, st: &State) -> f64 {
        if self.cfg.onehit {
            -one_hit(st, self.us, self.cfg.share)
        } else {
            0.0
        }
    }

    /// matrix[our i][their j]: the mean over `n` draws of the turn's counted reward (turn `t`) plus
    /// `cont` of the position reached (NaN when the step failed).
    #[allow(clippy::too_many_arguments)]
    fn matrix(&self, st: &State, ours: &[Option<Choice>], theirs: &[Option<Choice>], n: usize, seed: u64, t: u32, cont: &mut dyn FnMut(&State, u64) -> f64) -> Vec<Vec<f64>> {
        let p0 = self.position(st);
        let mut m = vec![vec![0.0; theirs.len()]; ours.len()];
        for (i, &a) in ours.iter().enumerate() {
            for (j, &o) in theirs.iter().enumerate() {
                let mut sum = 0.0;
                for k in 0..n {
                    let s0 = mix(seed, (j * 64 + k) as u64);
                    match self.step(st, a, o, s0) {
                        Some(s) => sum += counted(self.position(&s) - p0, t, self.cfg.discount) + cont(&s, s0),
                        None => {
                            sum = f64::NAN;
                            break;
                        }
                    }
                }
                m[i][j] = sum / n as f64;
            }
        }
        m
    }

    /// Re-scores our actions `order`, each against its `width` worst replies in `m`, one turn deeper: the
    /// turn's reward plus a search of `d` - 1 turns from each of `n` drawn positions (the draws of `m`).
    #[allow(clippy::too_many_arguments)]
    fn deeper(&self, st: &State, ours: &[Option<Choice>], theirs: &[Option<Choice>], m: &[Vec<f64>], order: &[usize], n: usize, seed: u64, t: u32, d: u8) -> Vec<Option<f64>> {
        let p0 = self.position(st);
        let width = self.cfg.width as usize;
        let mut deep: Vec<Option<f64>> = vec![None; ours.len()];
        for &i in order {
            let mut js: Vec<usize> = (0..theirs.len()).filter(|&j| !m[i][j].is_nan()).collect();
            js.sort_by(|&x, &y| m[i][x].partial_cmp(&m[i][y]).unwrap().then(x.cmp(&y)));
            js.truncate(width);
            let mut row = Vec::with_capacity(js.len());
            for &j in &js {
                let mut sum = 0.0;
                let mut ok = true;
                for k in 0..n {
                    let s0 = mix(seed, (j * 64 + k) as u64);
                    match self.step(st, ours[i], theirs[j], s0) {
                        Some(s) => sum += counted(self.position(&s) - p0, t, self.cfg.discount) + self.value(&s, t + 1, d - 1, mix(s0, 11)),
                        None => ok = false,
                    }
                }
                row.push(if ok { sum / n as f64 } else { f64::NAN });
            }
            deep[i] = worst_mean(&row, self.cfg.replies as usize);
        }
        deep
    }

    /// The value of the next `d` turns from `st` (turn `t` first), one draw per pair: the best action's
    /// score as at the root; the leaf where the game is over or we do not choose a turn.
    fn value(&self, st: &State, t: u32, d: u8, seed: u64) -> f64 {
        if st.ended || d == 0 || !matches!(st.options()[self.us].kind, Kind::Turn) {
            return self.leaf(st);
        }
        let ours = side_choices(st, self.us, None);
        let theirs = side_choices(st, 1 - self.us, Some(&self.shown));
        let m = self.matrix(st, &ours, &theirs, 1, seed, t, &mut |s, _| self.leaf(s));
        let first: Vec<Option<f64>> = m.iter().map(|r| worst_mean(r, self.cfg.replies as usize)).collect();
        let best = |v: &[Option<f64>]| v.iter().flatten().copied().fold(None, |b: Option<f64>, x| Some(b.map_or(x, |b| b.max(x))));
        if d >= 2 && ours.len() > 1 {
            let order = top(&first, self.cfg.width as usize);
            if let Some(x) = best(&self.deeper(st, &ours, &theirs, &m, &order, 1, seed, t, d)) {
                return x;
            }
        }
        best(&first).unwrap_or_else(|| self.leaf(st))
    }
}

/// The indices of the `k` best scores (ties to the lower index).
fn top(scores: &[Option<f64>], k: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..scores.len()).filter(|&i| scores[i].is_some()).collect();
    order.sort_by(|&x, &y| scores[y].partial_cmp(&scores[x]).unwrap().then(x.cmp(&y)));
    order.truncate(k);
    order
}

/// Per action, the mean of the worlds' scores that exist.
fn mean_scores(per_world: &[Vec<Option<f64>>], n: usize) -> Vec<Option<f64>> {
    (0..n)
        .map(|i| {
            let v: Vec<f64> = per_world.iter().filter_map(|w| w[i]).collect();
            (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
        })
        .collect()
}

/// What `LookaheadPlayer::analyse` saw: our actions, the opponent's choices and the one-turn matrix of line
/// scores (NaN: the step failed) and State in the first world, each action's final score (the mean over
/// the worlds) and the number of worlds.
#[derive(Clone, Debug)]
pub struct Analysis {
    pub actions: Vec<usize>,
    pub theirs: Vec<Option<Choice>>,
    pub matrix: Vec<Vec<f64>>,
    pub scores: Vec<Option<f64>>,
    pub state: State,
    pub worlds: usize,
}


impl LookaheadPlayer {
    /// The search's choice, or None when no State can be built or every step failed.
    fn search(&mut self, b: &Battle, kind: ReqKind, seed: u64) -> Option<usize> {
        let a = self.analyse(b, kind, seed).ok()?;
        best_of(&a.scores).map(|i| a.actions[i])
    }

    /// The search in full: our actions, the opponent's choices, the one-turn matrix and the final scores.
    pub fn analyse(&mut self, b: &Battle, kind: ReqKind, seed: u64) -> Result<Analysis, String> {
        let table = self.table();
        let (worlds, shown) = opponent_worlds(b, self.cfg.fill, &table, self.cfg.worlds as usize, seed);
        // a world whose State cannot be built is left out; none: the first one's error
        let mut states: Vec<(State, u64)> = Vec::with_capacity(worlds.len());
        let mut err = None;
        for (w, g) in worlds.iter().enumerate() {
            match state_from_battle(b, kind, 0, g, &[None; 6], seed) {
                Ok((st, _)) => states.push((st, if w == 0 { seed } else { mix(seed, 0x5000 + w as u64) })),
                Err(e) => err = err.or(Some(e)),
            }
        }
        if states.is_empty() {
            return Err(err.unwrap_or_else(|| "no world".into()));
        }
        if states.len() > 1 {
            self.fired.hit(R_WORLDS);
        }
        let us = 0;
        let l = legal(b, kind);
        let bo = battle_options(b, if kind == ReqKind::Replace { Kind::Replace } else { Kind::Turn });
        let mut acts: Vec<usize> = Vec::with_capacity(11);
        let mut ours: Vec<Option<Choice>> = Vec::with_capacity(11);
        let mega_only = self.cfg.megaonly && (4..8).any(|i| l.mask[i]);
        each_turn_action(&bo, |a| {
            if l.mask[a as usize] && !(mega_only && a < 4) {
                if let Some(c) = choice_of(&bo, a) {
                    acts.push(a as usize);
                    ours.push(Some(c));
                }
            }
        });
        if !self.cfg.megaonly {
            // Mega variants first: an exact tie (first best, lower index) goes to the Mega one
            let mut both: Vec<(usize, Option<Choice>)> = acts.iter().copied().zip(ours.iter().copied()).collect();
            both.sort_by_key(|&(a, _)| match a {
                4..=7 => 0,
                0..=3 => 1,
                _ => 2,
            });
            acts = both.iter().map(|x| x.0).collect();
            ours = both.iter().map(|x| x.1).collect();
        }
        if ours.is_empty() {
            return Err("no legal action maps to a choice".into());
        }
        let cfg = self.cfg.clone();
        let sr = Search { cfg: &cfg, us, shown };
        let n = cfg.samples as usize;
        let replies = cfg.replies as usize;
        let replace = kind == ReqKind::Replace;
        self.fired.hit(if replace { R_REPLACE } else { R_SEARCH });
        // per world: the opponent's choices and the one-turn matrix
        let mut runs: Vec<(Vec<Option<Choice>>, Vec<Vec<f64>>)> = Vec::with_capacity(states.len());
        for (st, ws) in &states {
            let theirs = side_choices(st, 1 - us, Some(&shown));
            let m = if replace {
                let d = cfg.depth.saturating_sub(1).max(1);
                sr.matrix(st, &ours, &theirs, n, *ws, 1, &mut |s, _| sr.value(s, 1, d, mix(*ws, 7)))
            } else {
                sr.matrix(st, &ours, &theirs, n, *ws, 1, &mut |s, _| sr.leaf(s))
            };
            runs.push((theirs, m));
        }
        let first: Vec<Vec<Option<f64>>> = runs.iter().map(|(_, m)| m.iter().map(|r| worst_mean(r, replies)).collect()).collect();
        let mut scores = mean_scores(&first, ours.len());
        if cfg.depth >= 2 && !replace && ours.len() > 1 {
            self.fired.hit(R_DEEP);
            // the best few by the one-turn score, each against its worst few replies, searched deeper
            let order = top(&scores, cfg.width as usize);
            let deep: Vec<Vec<Option<f64>>> = states.iter().zip(&runs).map(|((st, ws), (theirs, m))| sr.deeper(st, &ours, theirs, m, &order, n, *ws, 1, cfg.depth)).collect();
            scores = mean_scores(&deep, ours.len());
        }
        let (theirs, matrix) = runs.swap_remove(0);
        Ok(Analysis { actions: acts, theirs, matrix, scores, state: states[0].0, worlds: states.len() })
    }

    /// Team preview: the three whose best answer to each of the six shown is best in the worst case
    /// (then on average), lead first: the member with the best worst case.
    fn preview(&mut self, b: &Battle) -> [u8; 3] {
        let n = (b.n_own as usize).clamp(1, 6);
        let opp: Vec<u8> = (0..6u8).filter(|&j| b.sides[1].team[j as usize].preview.or(b.sides[1].team[j as usize].species).is_some()).collect();
        if n < 3 || opp.is_empty() {
            return players::max_damage::preview_picks(b);
        }
        self.est.reset(b);
        let p = HeuristicParams::default();
        let mut mu = [[0f32; 6]; 6];
        for i in 0..n {
            for &j in &opp {
                mu[i][j as usize] = matchup(b, &mut self.est, Who { side: Side::Own, slot: i as u8 }, Who { side: Side::Opp, slot: j }, &p);
            }
        }
        let mut best: Option<((f32, f32), [u8; 3])> = None;
        for x in 0..n {
            for y in x + 1..n {
                for z in y + 1..n {
                    let set = [x, y, z];
                    let ans: Vec<f32> = opp.iter().map(|&j| set.iter().map(|&i| mu[i][j as usize]).fold(f32::NEG_INFINITY, f32::max)).collect();
                    let worst = ans.iter().copied().fold(f32::INFINITY, f32::min);
                    let mean = ans.iter().sum::<f32>() / ans.len() as f32;
                    let key = (worst, mean);
                    if best.map_or(true, |(k, _)| key > k) {
                        best = Some((key, [x as u8, y as u8, z as u8]));
                    }
                }
            }
        }
        let (_, mut set) = best.expect("three of at least three");
        let lead_key = |i: u8| {
            let r: Vec<f32> = opp.iter().map(|&j| mu[i as usize][j as usize]).collect();
            (r.iter().copied().fold(f32::INFINITY, f32::min), r.iter().sum::<f32>())
        };
        let mut li = 0;
        for k in 1..3 {
            if lead_key(set[k]) > lead_key(set[li]) {
                li = k;
            }
        }
        set.swap(0, li);
        set
    }
}

impl Player for LookaheadPlayer {
    fn name(&self) -> &'static str {
        "lookahead"
    }
    fn teampreview(&mut self, b: &Battle, _rng: &mut Rng) -> [u8; 3] {
        self.fired.hit(R_PREVIEW);
        self.preview(b)
    }
    fn choose_move(&mut self, b: &Battle, kind: ReqKind, rng: &mut Rng) -> usize {
        self.fired.hit(R_DECISIONS);
        let l = legal(b, kind);
        if l.count() == 0 {
            return 0;
        }
        if let Some(a) = single(&l) {
            self.fired.hit(R_SINGLE);
            return a;
        }
        let seed = mix(rng.next_u64(), self.cfg.seed);
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.search(b, kind, seed))).ok().flatten();
        match found {
            Some(a) if l.mask[a] => a,
            _ => {
                self.fired.hit(R_FALLBACK);
                self.fallback.choose_move(b, kind, rng)
            }
        }
    }
    fn fired(&self) -> Vec<(&'static str, u64)> {
        self.fired.list()
    }
    fn use_pool(&mut self, teams: &[[MonSpec; 6]]) {
        // the pool's table, unless a builds file was given
        if self.cfg.worlds >= 2 && self.cfg.builds.is_none() && !teams.is_empty() {
            self.table = Some(crate::sets::builds_for(teams));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// equal at the examples' one decimal (two for share 1)
    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.05
    }

    #[test]
    fn a_pokemon_is_worth_its_hp_and_standing() {
        for (h, quarter, flat) in [(1.0, 11.0, 11.0), (0.5, 8.3, 10.5), (0.25, 6.5, 10.25), (0.05, 4.2, 10.05)] {
            assert!(close(mon_value(h, 0.25), quarter), "{} share 0.25: {}", h, mon_value(h, 0.25));
            assert!(close(mon_value(h, 1.0), flat), "{} share 1: {}", h, mon_value(h, 1.0));
        }
        assert!((mon_value(0.05, 0.25) - (0.05 + 2.5 + 7.5 * 0.05f64.sqrt())).abs() < 1e-12);
        assert_eq!(mon_value(0.0, 0.25), 0.0);
        // share 0: the standing value is all in sqrt(HP)
        assert!(close(mon_value(0.25, 0.0), 0.25 + 5.0));
    }

    #[test]
    fn gains_are_discounted_and_losses_are_not() {
        assert_eq!(counted(4.0, 1, 0.5), 4.0);
        assert_eq!(counted(4.0, 3, 0.5), 1.0);
        assert_eq!(counted(-4.0, 3, 0.5), -4.0);
        // discount 1: the sum of a line's rewards is its last position less its first
        let p = [3.0, 7.5, -2.0, 1.25, 30.0];
        let sum: f64 = p.windows(2).enumerate().map(|(t, w)| counted(w[1] - w[0], t as u32 + 1, 1.0)).sum();
        assert!((sum - (p[4] - p[0])).abs() < 1e-12);
        // below 1, only the gains shrink
        let d: f64 = p.windows(2).enumerate().map(|(t, w)| counted(w[1] - w[0], t as u32 + 1, 0.8)).sum();
        let want = 4.5 - 9.5 + 3.25 * 0.64 + 28.75 * 0.512;
        assert!((d - want).abs() < 1e-12, "{} {}", d, want);
    }

    fn mon(sp: &str) -> MonState {
        let s = SpeciesId::from_id(sp).unwrap();
        MonState { species: Some(s), preview: Some(s), ..MonState::default() }
    }

    fn spec(sp: &str, item: &str, ability: &str, mv: &[&str]) -> MonSpec {
        let mut moves = [MoveId::NONE; 4];
        for (i, m) in mv.iter().enumerate() {
            moves[i] = MoveId::from_id(m).unwrap();
        }
        MonSpec { species: SpeciesId::from_id(sp).unwrap(), item: ItemId::from_id(item).unwrap_or(ItemId::NONE), ability: AbilityId::from_id(ability).unwrap(), moves, nmoves: mv.len() as u8, nature: 0, evs: [0; 6], gender: 1 }
    }

    #[test]
    fn a_build_must_agree_with_the_reveals() {
        let c = spec("garchomp", "choicescarf", "roughskin", &["earthquake", "dragonclaw", "stoneedge", "firefang"]);
        assert!(agrees(&mon("garchomp"), &c, false));
        let mut m = mon("garchomp");
        m.moves[0] = Some(MoveId::from_id("earthquake").unwrap());
        assert!(agrees(&m, &c, false));
        m.moves[1] = Some(MoveId::from_id("swordsdance").unwrap());
        assert!(!agrees(&m, &c, false), "a move it did not have");
        let m = MonState { item: ItemState::Held(ItemId::from_id("leftovers").unwrap()), ..mon("garchomp") };
        assert!(!agrees(&m, &c, false), "another item shown");
        assert!(agrees(&m, &c, true), "items may have changed hands");
        let m = MonState { item: ItemState::Gone(Some(ItemId::from_id("choicescarf").unwrap())), ..mon("garchomp") };
        assert!(agrees(&m, &c, false), "the item it lost");
        let m = MonState { ability: Some(AbilityId::from_id("sandveil").unwrap()), ..mon("garchomp") };
        assert!(!agrees(&m, &c, false), "another ability shown");
        // a Mega held its stone
        let mega = MonState { form: SpeciesId::from_id("garchompmega"), mega: true, ..mon("garchomp") };
        assert!(!agrees(&mega, &c, false));
        let st = spec("garchomp", "garchompite", "roughskin", &["earthquake", "dragonclaw", "stoneedge", "firefang"]);
        assert!(agrees(&mega, &st, false));
    }
}
