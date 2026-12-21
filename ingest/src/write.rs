//! An engine doubles game written as Showdown-style lines: the header from the teams and picks, then per step
//! the lines of the engine's rows, with the step structure (blank markers, the weather's upkeep line,
//! `upkeep`) from the State and the phase. Positions are tracked here: rows name a Pokémon by brought slot.

use crate::hp;
use crate::line::*;
use cg_engine::sim::data::*;
use cg_engine::sim::log::{Detail, Fx, How, ItemWhat, Reset, Row, SideWhat, Who};
use cg_engine::sim::state::{ActionKind, State, Winner, MAX_ACTIVE, NO_SLOT, SIDES};
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::MonSpec;

/// How HP fields are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HpMode {
    /// `hp/maxhp` for both sides, as the tapes show
    Exact,
    /// The percent form of a public log (`crate::hp::public`), both sides.
    Public,
    /// `hp/maxhp` for the side given (0 for `p1`), the percent form for the other: what a player of that side
    /// sees
    Mixed(u8),
}

const TEAM: usize = 4;

/// What the writer follows inside a step.
#[derive(Clone, Copy, Debug, Default)]
struct Track {
    /// The brought slot at each position.
    at: [[Option<u8>; MAX_ACTIVE]; SIDES],
    /// On the field and not fainted (Showdown's isActive).
    active: [[bool; TEAM]; SIDES],
    hp: [[u16; TEAM]; SIDES],
    maxhp: [[u16; TEAM]; SIDES],
    status: [[Status; TEAM]; SIDES],
    species: [[SpeciesId; TEAM]; SIDES],
    /// Showdown's side.pokemon order (Illusion takes the last Pokémon in it)
    order: [[u8; TEAM]; SIDES],
}

impl Track {
    fn of(s: &State) -> Track {
        let mut t = Track::default();
        for side in 0..SIDES {
            for pos in 0..MAX_ACTIVE {
                t.at[side][pos] = s.sides[side].slot_at(pos).map(|x| x as u8);
            }
            for slot in 0..TEAM {
                let m = &s.sides[side].mons[slot];
                t.hp[side][slot] = m.hp;
                t.maxhp[side][slot] = m.maxhp;
                t.status[side][slot] = m.status;
                t.species[side][slot] = m.species;
                t.active[side][slot] = s.sides[side].pos_of_slot(slot).is_some() && !m.fainted && m.hp > 0;
                t.order[side][slot] = s.sides[side].order[slot];
            }
        }
        t
    }
    fn pos_of(&self, w: Who) -> Option<u8> {
        (0..MAX_ACTIVE).find(|&p| self.at[w.0 as usize][p] == Some(w.1)).map(|p| p as u8)
    }
}

/// Counts of what the writer could not write (for the gates).
#[derive(Clone, Debug, Default)]
pub struct WriterCounts {
    /// HP rows with no change (Disguise, Ice Face): no line
    pub hp_no_line: usize,
}

/// A line where Showdown picks at random among equal choices and no row names the pick: the line written
/// (the first choice) and the lines of the other choices.
#[derive(Clone, Debug)]
pub struct Alt {
    pub line: Line,
    pub others: Vec<Line>,
    pub why: &'static str,
}

/// The random picks the writer cannot know.
pub const ALT_TRACE: &str = "random pick: Trace's foe among foes with the copied ability";
pub const ALT_FOREWARN: &str = "random pick: Forewarn's move among moves of equal warning power";
pub const ALT_SHELLSIDEARM: &str = "random pick: Shell Side Arm's category when both scores are equal";

/// A line that no row of its own names, written (or placed) by a rule that reads the State and the rows.
#[derive(Clone, Debug)]
pub struct Inferred {
    pub rule: &'static str,
    pub line: Line,
}

/// The inference rules, as printed.
pub const INF_RESIDUAL_END: &str = "silent end in the residual: Throat Chop, Syrup Bomb or Yawn running out";
pub const INF_TRAP_SOURCE: &str = "silent end in the residual: a partial trap whose source left";
pub const INF_SOURCE_GONE: &str = "silent end at an update: Syrup Bomb or Attract whose source left";
pub const INF_CHARGE: &str = "Charge's silent end: after the Electric move, or a move that did not happen";
pub const INF_SLOW_START: &str = "Slow Start's silent end: its holder fainted or lost the ability";
pub const INF_FALLEN: &str = "Supreme Overlord's silent count: start and end";
pub const INF_MIMICRY: &str = "Mimicry's typechange end";
pub const INF_NATURAL_CURE: &str = "Natural Cure's silent cure on the way out";
pub const INF_REGENERATOR: &str = "Regenerator's silent heal on the way out";
pub const INF_TYPES: &str = "types shown at the turn's end, an added type put back";
pub const INF_THROAT_CHOP: &str = "Throat Chop's silent start";
pub const INF_PERISH_FAINTS: &str = "upkeep placed against Perish Song faints (faints_resolved_after)";
pub const INF_BERRY: &str = "upkeep placed before a Berry eaten in the update after it";
pub const INF_LEPPA: &str = "Leppa Berry's move: PP before the step less the moves used since";
pub const INF_ENTRANT: &str = "an entrant's position when it is dragged out later in the step";
pub const INF_EXPANDING_FORCE: &str = "Expanding Force spread in Psychic Terrain: no [miss] tag";
/// Every inference rule, in printing order.
pub const INFERRED_RULES: [&str; 16] = [
    INF_RESIDUAL_END,
    INF_TRAP_SOURCE,
    INF_SOURCE_GONE,
    INF_CHARGE,
    INF_SLOW_START,
    INF_FALLEN,
    INF_MIMICRY,
    INF_NATURAL_CURE,
    INF_REGENERATOR,
    INF_TYPES,
    INF_THROAT_CHOP,
    INF_PERISH_FAINTS,
    INF_BERRY,
    INF_LEPPA,
    INF_ENTRANT,
    INF_EXPANDING_FORCE,
];

/// Writes one engine doubles game as lines.
pub struct Writer {
    mode: HpMode,
    teams: [Vec<MonSpec>; SIDES],
    picks: [[u8; TEAM]; SIDES],
    prev: Option<State>,
    tr: Track,
    /// Who started Magic Room (its end line names the setter).
    room_setter: Option<Who>,
    /// Rows already written as part of an earlier row's line.
    skip: Vec<usize>,
    /// The choices of the step being written.
    choices: [Option<[PosChoice; MAX_ACTIVE]>; SIDES],
    /// Syrup Bombs and attractions ended in this step because their source left
    syrup_gone: Vec<(Who, Cond)>,
    /// `start` is writing: the State held is the one after the rows
    starting: bool,
    /// Each Pokémon's last chosen move target location (Showdown's lastMoveTargetLoc; 0 = none).
    last_loc: [[i8; TEAM]; SIDES],
    /// The slot an Illusion user is disguised as.
    disguise: [[Option<u8>; TEAM]; SIDES],
    /// Supreme Overlord's count shown at entry
    fallen: [[u8; TEAM]; SIDES],
    /// Slow Start is counting (its end not yet written)
    slow: [[bool; TEAM]; SIDES],
    /// Lines to write after a row (derived lines with no row of their own), with their inference rule.
    pending: Vec<(usize, Line, Option<&'static str>)>,
    /// The row the end-of-turn residual starts at, in the step being written.
    res_at: Option<usize>,
    /// Residual lines with no row (silent ends), by their handler's residual order.
    res_lines: Vec<ResLine>,
    /// The `Enter` rows whose position came from a rule rather than the State after the step.
    enter_inferred: Vec<bool>,
    /// The pivot move (U-turn, Baton Pass) of each side's last withdrawal, for the switch that follows.
    pivot: [Option<(u8, MoveId)>; SIDES],
    /// A Pokémon that fainted keeps its position for the lines of its faint (Destiny Bond, Receiver).
    fainting: Option<Who>,
    /// The types each Pokémon is shown to have (Showdown's apparentType): Reflect Type from a foe changes the
    /// types unseen until the turn's end.
    apparent: [[[Type; 2]; TEAM]; SIDES],
    pub counts: WriterCounts,
    /// The random picks of the last `start` or `step`.
    pub alts: Vec<Alt>,
    /// The lines of the last `start` or `step` that an inference rule wrote or placed.
    pub inferred: Vec<Inferred>,
}

/// A residual line with no row: (residual order, speed), holder, a source that must be gone, the line, and
/// its inference rule.
type ResLine = ((f64, i32), Who, Option<Who>, Line, &'static str);

// --------------------------------------------------------------------------------------------- names

/// Showdown's name of a species or form.
pub fn species_name(s: SpeciesId) -> &'static str {
    s.data().name
}

/// The species name in a Pokémon's details: Greninja-Bond and Rockruff-Dusk show their base species.
pub fn details_name(s: SpeciesId) -> &'static str {
    let n = species_name(s);
    if n == "Greninja-Bond" || n == "Rockruff-Dusk" {
        base_name(s)
    } else {
        n
    }
}

/// Showdown's base species name of a form (`Floette` for `Floette-Eternal`).
pub fn base_name(s: SpeciesId) -> &'static str {
    let d = s.data();
    if d.forme.is_empty() {
        return d.name;
    }
    d.name.strip_suffix(d.forme).and_then(|x| x.strip_suffix('-')).unwrap_or(d.name)
}

/// Showdown's name of a move.
pub fn move_name(m: MoveId) -> &'static str {
    m.data().name
}

/// Showdown's name of an item.
pub fn item_name(i: ItemId) -> &'static str {
    i.data().name
}

/// Showdown's name of an ability.
pub fn ability_name(a: AbilityId) -> &'static str {
    a.data().name
}

/// A weather's name in `-weather` lines.
fn weather_name(c: Cond) -> &'static str {
    match c {
        c if c == conds::RAINDANCE => "RainDance",
        c if c == conds::SUNNYDAY => "SunnyDay",
        c if c == conds::SANDSTORM => "Sandstorm",
        c if c == conds::SNOWSCAPE => "Snowscape",
        c if c == conds::HAIL => "Hail",
        c if c == conds::PRIMORDIALSEA => "PrimordialSea",
        c if c == conds::DESOLATELAND => "DesolateLand",
        c if c == conds::DELTASTREAM => "DeltaStream",
        _ => "none",
    }
}

fn is_weather(c: Cond) -> bool {
    weather_name(c) != "none"
}

/// A condition's full name (Showdown's `effect.fullname`): a move's condition is `move: Name`; the
/// conditions of their own are named by their id or name.
fn cond_fullname(c: Cond) -> String {
    if c == conds::HEALBLOCK {
        return "move: Heal Block".to_string();
    }
    if is_weather(c) {
        return weather_name(c).to_string();
    }
    if let Some(st) = cg_engine::sim::log::status_of(c) {
        return st.id().to_string();
    }
    let id = c.id();
    if let Some(m) = MoveId::from_id(id) {
        return format!("move: {}", move_name(m));
    }
    if let Some(a) = AbilityId::from_id(id) {
        return format!("ability: {}", ability_name(a));
    }
    id.to_string()
}

/// A move's plain name for a condition named by its move (`Encore`, `Substitute`).
fn cond_plain(c: Cond) -> String {
    match MoveId::from_id(c.id()) {
        Some(m) => move_name(m).to_string(),
        None => match AbilityId::from_id(c.id()) {
            Some(a) => ability_name(a).to_string(),
            None => c.id().to_string(),
        },
    }
}

/// `[from]` text of an effect.
fn fx_from(fx: Fx) -> Option<String> {
    Some(match fx {
        Fx::None | Fx::HpFull => return None,
        Fx::Move(m) => format!("move: {}", move_name(m)),
        Fx::Ability(a) => format!("ability: {}", ability_name(a)),
        Fx::Item(i) => format!("item: {}", item_name(i)),
        Fx::Cond(c) => cond_fullname(c),
        // toxic's damage is named as poison's
        Fx::Status(Status::Tox) => "psn".to_string(),
        Fx::Status(st) => st.id().to_string(),
        Fx::Recoil(m) => {
            if m == moves::STRUGGLE {
                "recoil".to_string()
            } else {
                "Recoil".to_string()
            }
        }
        Fx::Drain(_) => "drain".to_string(),
        Fx::Crash(m) => m.id().to_string(),
        Fx::Cost(m) => m.id().to_string(),
        Fx::Confusion => "confusion".to_string(),
    })
}

// --------------------------------------------------------------------------------------------- writer

impl Writer {
    /// A writer for a game of these teams and picks, writing HP in `mode`.
    pub fn new(teams: [&[MonSpec]; SIDES], picks: [[u8; TEAM]; SIDES], mode: HpMode) -> Writer {
        Writer {
            mode,
            teams: [teams[0].to_vec(), teams[1].to_vec()],
            picks,
            prev: None,
            tr: Track::default(),
            room_setter: None,
            skip: Vec::new(),
            choices: [None; SIDES],
            last_loc: [[0; TEAM]; SIDES],
            starting: false,
            syrup_gone: Vec::new(),
            disguise: [[None; TEAM]; SIDES],
            fallen: [[0; TEAM]; SIDES],
            slow: [[false; TEAM]; SIDES],
            pending: Vec::new(),
            res_at: None,
            res_lines: Vec::new(),
            enter_inferred: Vec::new(),
            pivot: [None; SIDES],
            fainting: None,
            apparent: [[[Type::Typeless; 2]; TEAM]; SIDES],
            counts: WriterCounts::default(),
            alts: Vec::new(),
            inferred: Vec::new(),
        }
    }

    /// Writes a line an inference rule gives, and records it.
    fn infer(&mut self, rule: &'static str, line: Line, out: &mut Vec<Line>) {
        self.inferred.push(Inferred { rule, line: line.clone() });
        out.push(line);
    }

    fn spec(&self, w: Who) -> &MonSpec {
        &self.teams[w.0 as usize][self.picks[w.0 as usize][w.1 as usize] as usize]
    }

    /// The name in an ident: the base species of the set, or of the set an Illusion shows.
    fn name(&self, w: Who) -> &'static str {
        match self.disguise[w.0 as usize][w.1 as usize] {
            Some(d) => base_name(self.spec((w.0, d)).species),
            None => base_name(self.spec(w).species),
        }
    }

    /// The real name, whatever an Illusion shows.
    fn real_name(&self, w: Who) -> &'static str {
        base_name(self.spec(w).species)
    }

    fn of_tag(&self, w: Who) -> Tag {
        Tag::spaced(TagKind::Of, &self.ident(w).to_string())
    }

    /// The last move row before row `i`.
    fn last_move_before(rows: &[Row], i: usize) -> Option<MoveId> {
        rows[..i].iter().rev().find_map(|r| match r {
            Row::Move { mv, .. } => Some(*mv),
            _ => None,
        })
    }

    /// The last move row of `p` before row `i`.
    fn last_move_of(rows: &[Row], i: usize, p: Who) -> Option<MoveId> {
        rows[..i].iter().rev().find_map(|r| match r {
            Row::Move { p: q, mv, .. } if *q == p => Some(*mv),
            _ => None,
        })
    }

    fn ident(&self, w: Who) -> Ident {
        let (s, k) = (w.0 as usize, w.1 as usize);
        let pos = if self.tr.active[s][k] { self.tr.pos_of(w) } else { None };
        Ident::new(w.0, pos, self.name(w))
    }

    fn gender(g: u8) -> Option<char> {
        match g {
            1 => Some('M'),
            2 => Some('F'),
            _ => None,
        }
    }

    fn details(&self, w: Who, species: SpeciesId) -> Details {
        Details { species: details_name(species).to_string(), level: Some(50), gender: Self::gender(self.spec(w).gender), ..Default::default() }
    }

    fn hp_of(&self, w: Who) -> HpStatus {
        let (s, k) = (w.0 as usize, w.1 as usize);
        let h = self.tr.hp[s][k];
        let m = self.tr.maxhp[s][k];
        let st = self.tr.status[s][k];
        if h == 0 {
            return HpStatus { hp: Hp::Fainted, status: Status::None };
        }
        let hp = match self.mode {
            HpMode::Exact => Hp::Value { hp: h, max: m, color: None },
            HpMode::Public => hp::public(h, m),
            HpMode::Mixed(own) if own as usize == s => Hp::Value { hp: h, max: m, color: None },
            HpMode::Mixed(_) => hp::public(h, m),
        };
        HpStatus { hp, status: st }
    }

    /// The header and the lead entry: the lines of a tape's `new` record that the reader keeps.
    pub fn start(&mut self, st: &State, rows: &[Row]) -> Vec<Line> {
        self.alts.clear();
        self.inferred.clear();
        let mut out = vec![Line::ClearPoke];
        for side in 0..SIDES {
            for spec in &self.teams[side] {
                let d = Details { species: details_name(spec.species).to_string(), level: Some(50), gender: Self::gender(spec.gender), ..Default::default() };
                out.push(Line::Poke { side: side as u8, details: d, item: String::new() });
            }
        }
        out.push(Line::TeamPreview { n: Some(TEAM as u8) });
        out.push(Line::Blank);
        for side in 0..SIDES {
            out.push(Line::TeamSize { side: side as u8, n: TEAM as u8 });
        }
        out.push(Line::Start);
        // nothing stands on the field before the leads come in
        let mut tr = Track::of(st);
        tr.at = [[None; MAX_ACTIVE]; SIDES];
        tr.active = [[false; TEAM]; SIDES];
        for side in 0..SIDES {
            for slot in 0..TEAM {
                let m = &st.sides[side].mons[slot];
                tr.species[side][slot] = m.base_species;
                self.apparent[side][slot] = m.base_species.data().types;
                tr.hp[side][slot] = m.maxhp;
                tr.status[side][slot] = Status::None;
            }
        }
        self.tr = tr;
        let (enter, enter_inferred) = enter_positions(rows, st);
        self.enter_inferred = enter_inferred;
        self.res_at = None;
        self.pending.clear();
        self.prev = Some(*st);
        self.starting = true;
        for (i, r) in rows.iter().enumerate() {
            self.row(rows, i, r, &enter, st, &mut out);
            self.flush(i, &mut out);
        }
        self.starting = false;
        self.prev = Some(*st);
        self.tr = Track::of(st);
        out
    }

    /// The lines of one step: the choices made, the engine's rows of the step and the State after it.
    pub fn step(&mut self, choices: &[Option<[PosChoice; MAX_ACTIVE]>; SIDES], rows: &[Row], after: &State) -> Vec<Line> {
        let before = self.prev.expect("start first");
        let rows = &boost_order(rows)[..];
        self.alts.clear();
        self.inferred.clear();
        self.choices = *choices;
        self.tr = Track::of(&before);
        self.skip.clear();
        let mut out = vec![];
        let (enter, enter_inferred) = enter_positions(rows, after);
        self.enter_inferred = enter_inferred;
        let (blank_at, upkeep_at, upkeep_rules) = residual_marks(&before, rows, after);
        let upkeep = |w: &mut Writer, out: &mut Vec<Line>| {
            out.push(Line::Upkeep);
            for &rule in &upkeep_rules {
                w.inferred.push(Inferred { rule, line: Line::Upkeep });
            }
        };
        self.res_at = blank_at;
        self.pending.clear();
        self.syrup_gone.clear();
        for side in 0..SIDES {
            for slot in 0..TEAM {
                if !before.sides[side].mons[slot].illusion {
                    self.disguise[side][slot] = None;
                }
            }
        }
        let weather_at_residual = |i: usize| -> Cond {
            // the weather when the residual starts: the one before, changed by the rows before it
            let mut w = before.field.weather.id;
            for r in &rows[..i] {
                if let Row::Weather { w: x, .. } = r {
                    w = *x;
                }
            }
            w
        };
        // Quick Claw and Quick Draw announce themselves before the turn's first marker
        let lead = rows.iter().take_while(|r| is_quick(r)).count();
        for (i, r) in rows.iter().enumerate() {
            if i == lead {
                out.push(Line::Blank);
            }
            if blank_at == Some(i) {
                self.residual_start(rows, i, weather_at_residual(i), &mut out);
                self.res_lines = self.silent_residual_ends(rows, i, &before, after);
            }
            if blank_at.map_or(false, |b| i >= b) && upkeep_at.map_or(true, |u| i < u) {
                // handlers of the same order go by speed
                let o = residual_order(&rows[i]);
                let sp = row_subject(&rows[i]).map_or(-1, |w| after.sides[w.0 as usize].mons[w.1 as usize].speed);
                self.flush_residual(|(x, s)| x < o || (x == o && s > sp), &mut out);
            }
            if upkeep_at == Some(i) {
                self.flush_residual(|_| true, &mut out);
                upkeep(self, &mut out);
            }
            self.row(rows, i, r, &enter, after, &mut out);
            if let Row::Cant { p, .. } | Row::Hp { p, cause: Fx::Confusion, .. } = *r {
                self.charge_abort(rows, i, p, after, &mut out);
            }
            // the update after a switch or the faints: a Syrup Bomb whose source is gone ends
            let switched = matches!(r, Row::Enter { .. });
            let fainted = matches!(r, Row::Faint { .. }) && !matches!(rows.get(i + 1), Some(Row::Faint { .. }));
            if switched || fainted {
                self.syrup_ends(rows, i, &mut out);
            }
            self.flush(i, &mut out);
        }
        if lead == rows.len() {
            out.push(Line::Blank);
        }
        if blank_at == Some(rows.len()) {
            self.residual_start(rows, rows.len(), weather_at_residual(rows.len()), &mut out);
            self.res_lines = self.silent_residual_ends(rows, rows.len(), &before, after);
        }
        if upkeep_at == Some(rows.len()) {
            self.flush_residual(|_| true, &mut out);
        }
        self.res_lines.clear();
        if upkeep_at == Some(rows.len()) {
            upkeep(self, &mut out);
        }
        // a pivot move that ends the step: its switch comes in the next step
        self.pivot = [None; SIDES];
        if after.mid_turn {
            let last = rows.iter().rev().find(|r| matches!(r, Row::Move { .. } | Row::Enter { .. } | Row::Cant { .. }));
            if let Some(Row::Move { p, mv, .. }) = last {
                if mv.data().self_switch != SelfSwitch::No && after.sides[p.0 as usize].mons[p.1 as usize].hp > 0 {
                    self.pivot[p.0 as usize] = Some((p.1, *mv));
                }
            }
        }
        self.prev = Some(*after);
        self.tr = Track::of(after);
        out
    }

    fn residual_start(&mut self, rows: &[Row], i: usize, w: Cond, out: &mut Vec<Line>) {
        out.push(Line::Blank);
        // a weather that goes on shows its upkeep line; one that ends shows its end row
        let ends = rows[i..].iter().any(|r| matches!(r, Row::Weather { w, by: Fx::None, .. } if w.is_none()));
        if is_weather(w) && !ends {
            let mut tags = Tags::none();
            tags.push(Tag::flag(TagKind::Upkeep));
            out.push(Line::Weather(FieldLine { effect: weather_name(w).to_string(), tags }));
        }
    }

    fn row(&mut self, rows: &[Row], i: usize, r: &Row, enter: &[Option<u8>], after: &State, out: &mut Vec<Line>) {
        if let Some(w) = self.fainting {
            // the lines of a faint name the Pokémon at its position; the next other row ends that
            let keeps = match *r {
                Row::VolatileActed { p, .. } => p == w,
                Row::AbilityChange { by: Fx::Ability(a), .. } => a == abilities::RECEIVER || a == abilities::POWEROFALCHEMY,
                _ => false,
            };
            if !keeps {
                self.tr.active[w.0 as usize][w.1 as usize] = false;
                self.fainting = None;
            }
        }
        if self.skip.contains(&i) {
            return;
        }
        match *r {
            Row::Turn(n) => {
                self.show_types(after, out);
                out.push(Line::Turn(n as u32));
            }
            Row::Enter { p, forced } => {
                let (side, slot) = (p.0 as usize, p.1 as usize);
                let pos = enter[i].or_else(|| self.free_pos(side)).unwrap_or(0);
                let pos_inferred = enter[i].is_none() || self.enter_inferred.get(i).copied().unwrap_or(false);
                let old_at = self.tr.at[side][pos as usize];
                // a Pokémon dragged out has no withdrawal row
                if let (true, Some(old)) = (forced, old_at) {
                    if old != p.1 && self.tr.active[side][old as usize] {
                        self.regenerate(rows, i, (p.0, old), after, out);
                    }
                }
                if let Some(old) = old_at {
                    if old != p.1 {
                        self.tr.active[side][old as usize] = false;
                        // side.pokemon: the two swap
                        let o = &mut self.tr.order[side];
                        if let (Some(a), Some(b)) = (o.iter().position(|&x| x == p.1), o.iter().position(|&x| x == old)) {
                            o.swap(a, b);
                        }
                    }
                }
                self.tr.at[side][pos as usize] = Some(p.1);
                self.tr.active[side][slot] = true;
                self.apparent[side][slot] = self.tr.species[side][slot].data().types;
                // Illusion: disguised as the last Pokémon after it in side.pokemon that has not fainted
                self.disguise[side][slot] = None;
                if after.sides[side].mons[slot].ability == abilities::ILLUSION {
                    let o = self.tr.order[side];
                    self.disguise[side][slot] = o[pos as usize + 1..].iter().rev().copied().find(|&x| (x as usize) < TEAM && self.tr.hp[side][x as usize] > 0);
                }
                let details = match self.disguise[side][slot] {
                    Some(d) => self.details((p.0, d), self.tr.species[side][d as usize]),
                    None => self.details(p, self.tr.species[side][slot]),
                };
                let mut tags = Tags::none();
                if let (Some((u, m)), false) = (self.pivot[side], forced) {
                    // the switch of a pivot move takes the user's place
                    if old_at == Some(u) {
                        tags.push(Tag::spaced(TagKind::From, move_name(m)));
                    }
                }
                self.pivot[side] = None;
                let kind = if forced { SwitchKind::Drag } else { SwitchKind::Switch };
                let line = Line::Switch { kind, who: self.ident(p), details, hp: Some(self.hp_of(p)), tags };
                if pos_inferred {
                    self.infer(INF_ENTRANT, line, out);
                } else {
                    out.push(line);
                }
            }
            Row::Withdraw { p, pivot } => {
                let (side, slot) = (p.0 as usize, p.1 as usize);
                self.pivot[side] = pivot.map(|m| (p.1, m));
                // a Pokémon called back ends its count with no line
                self.fallen[side][slot] = 0;
                self.slow[side][slot] = false;
                self.regenerate(rows, i, p, after, out);
                self.tr.active[side][slot] = false;
                self.tr.species[side][slot] = after.sides[side].mons[slot].base_species;
                self.disguise[side][slot] = None;
            }
            Row::Move { p, mv, target, called_by, .. } => {
                let mut tags = Tags::none();
                // an earlier Round that went ahead moved this one up (an instructed Round its own user's too)
                let run_now = matches!(i.checked_sub(1).map(|j| &rows[j]), Some(Row::Once { p: Some(q), fx: Fx::Move(x), .. }) if *q == p && *x == moves::INSTRUCT);
                let round_before = mv == moves::ROUND
                    && !run_now
                    && (0..i).any(|j| matches!(rows[j], Row::Move { p: q, mv: m, .. } if m == moves::ROUND && !matches!(rows.get(j + 1), Some(Row::Fail { p: Some(u), why: Fx::None }) if *u == q)));
                if let Some(f) = fx_from(called_by) {
                    tags.push(Tag::spaced(TagKind::From, &f));
                } else if self.locked(p, mv, rows, i) {
                    tags.push(Tag::spaced(TagKind::From, "lockedmove"));
                } else if round_before {
                    // an earlier Round moved this one up
                    tags.push(Tag::spaced(TagKind::From, "move: Round"));
                }
                let end = move_end(rows, i, self.res_at);
                let failed = matches!(rows.get(i + 1), Some(Row::Fail { p: Some(u), why: Fx::None }) if *u == p);
                // an instructed move goes at the last target's position, which may stand empty
                let instructed = matches!(i.checked_sub(1).map(|j| &rows[j]), Some(Row::Once { p: Some(q), fx: Fx::Move(x), .. }) if *q == p && *x == moves::INSTRUCT);
                // aimed at its own position: no target
                let at_self = matches!(mv.data().target, Target::AdjacentAlly | Target::Any | Target::Normal)
                    && self.tr.pos_of(p).map_or(false, |x| self.last_loc[p.0 as usize][p.1 as usize] == -(x as i8) - 1);
                let none_left = target.is_none() && failed && ((instructed && at_self) || self.aimed_at_nobody(p, mv));
                if !instructed && called_by == Fx::None {
                    if let Some(PosChoice::Move { target: loc, .. }) = self.prev.as_ref().and_then(|b| b.sides[p.0 as usize].pos_of_slot(p.1 as usize)).and_then(|x| self.choices[p.0 as usize].map(|c| c[x])) {
                        self.last_loc[p.0 as usize][p.1 as usize] = loc;
                    }
                }
                let t = match target {
                    Some(t) => MoveTarget::Who(self.ident(t)),
                    None if none_left => MoveTarget::Null,
                    None => MoveTarget::None,
                };
                if none_left {
                    tags.push(Tag::flag(TagKind::NoTarget));
                } else if target.is_none() {
                    // a hidden target: one [still] per failure the move wrote
                    let fails = rows[i + 1..end]
                        .iter()
                        .filter(|x| matches!(x, Row::Fail { p: Some(u), why } if *why == Fx::HpFull || *u == p))
                        .count();
                    for _ in 0..fails.max(1) {
                        tags.push(Tag::flag(TagKind::Still));
                    }
                }
                // before the accuracy check
                let mut ssa_tie = false;
                if mv == moves::SHELLSIDEARM {
                    // onModifyMove sees the chosen foe, before Follow Me and the like redirect the move
                    let loc = self.last_loc[p.0 as usize][p.1 as usize];
                    let chosen = (loc > 0 && !instructed && called_by == Fx::None)
                        .then(|| self.tr.at[1 - p.0 as usize][loc as usize - 1].map(|k| (1 - p.0, k)))
                        .flatten()
                        .filter(|w| self.tr.active[w.0 as usize][w.1 as usize] && self.tr.hp[w.0 as usize][w.1 as usize] > 0);
                    if let Some(t) = target.map(|t| chosen.unwrap_or(t)) {
                        // its onPrepareHit names the category against a foe
                        if t.0 != p.0 {
                            let phys = self.ssa_physical(rows, i, p, t, after);
                            ssa_tie = phys.is_none();
                            let cat = if phys == Some(true) { "Physical" } else { "Special" };
                            tags.push(Tag::spaced(TagKind::Anim, &format!("Shell Side Arm {}", cat)));
                        }
                    }
                }
                // a miss of a move with one target (a spread move's misses are not tagged)
                let misses = rows[i + 1..end].iter().filter(|x| matches!(x, Row::Miss { by, .. } if *by == p)).count();
                // Expanding Force spreads in Psychic Terrain: seen as more than one Pokémon hit or missed
                let mut named: Vec<Who> = rows[i + 1..end]
                    .iter()
                    .filter_map(|x| match *x {
                        Row::Miss { p: q, by } if by == p => Some(q),
                        Row::Hp { p: q, cause: Fx::Move(m), .. } if m == mv && q != p => Some(q),
                        _ => None,
                    })
                    .collect();
                named.sort();
                named.dedup();
                // a target that was immune was one of its targets too, though its tag leaves it out
                let mut aimed = named.clone();
                for x in &rows[i + 1..end] {
                    if let Row::Result { how: How::Immune, p: Some(q) } = *x {
                        if q != p && !aimed.contains(&q) {
                            aimed.push(q);
                        }
                    }
                }
                let spread_now = mv == moves::EXPANDINGFORCE && aimed.len() > 1;
                // Expanding Force's spread is not in the move table: its tag lists the positions it went at
                if spread_now {
                    let at: Vec<String> = named.iter().filter_map(|&w| self.tr.pos_of(w).map(|q| format!("p{}{}", w.0 + 1, if q == 0 { 'a' } else { 'b' }))).collect();
                    tags.push(Tag::spaced(TagKind::Spread, &at.join(",")));
                }
                let miss_tag = misses > 0 && !self.spread_hit(p, mv) && !is_field_target(mv);
                if miss_tag && !spread_now {
                    tags.push(Tag::flag(TagKind::Miss));
                }
                if let (Some(t), true) = (target, failed) {
                    if t != p {
                        tags.push(Tag::flag(TagKind::NoTarget));
                    }
                }
                // Fickle Beam's doubled power shows on its line
                if mv == moves::FICKLEBEAM && rows[i + 1..end].iter().any(|r| matches!(r, Row::Once { p: Some(q), fx: Fx::Move(m), .. } if *q == p && *m == mv)) {
                    tags.push(Tag::spaced(TagKind::Anim, "Fickle Beam All Out"));
                }
                let line = Line::Move { user: self.ident(p), mv: move_name(mv).to_string(), target: t, tags };
                if ssa_tie {
                    // an equal score is a coin flip: the other category
                    let mut other = line.clone();
                    if let Some(tg) = other.tags_mut().and_then(|ts| ts.0.iter_mut().find(|x| x.kind == TagKind::Anim)) {
                        tg.value = " Shell Side Arm Physical".into();
                    }
                    self.alts.push(Alt { line: line.clone(), others: vec![other], why: ALT_SHELLSIDEARM });
                }
                if miss_tag && spread_now {
                    self.infer(INF_EXPANDING_FORCE, line, out);
                } else {
                    out.push(line);
                }
                // lines the engine writes no row for
                if mv == moves::PERISHSONG {
                    self.perish_starts(rows, i, end, after);
                }
                self.charge_end(rows, i, p, mv, end);
                if mv == moves::GLAIVERUSH {
                    if let Some(j) = rows[i + 1..end].iter().position(|x| matches!(x, Row::Hp { cause: Fx::Move(m), .. } if *m == mv)) {
                        let mut t = Tags::none();
                        t.push(Tag::flag(TagKind::Silent));
                        let who = self.ident(p);
                        let line = Line::SingleMove(EffectLine { who, effect: "Glaive Rush".into(), args: vec![], tags: t });
                        self.pending.push((i + 1 + j, line, None));
                    }
                }
            }
            Row::Prepare { p, mv } => out.push(Line::Prepare(EffectLine { who: self.ident(p), effect: move_name(mv).to_string(), args: vec![], tags: Tags::none() })),
            Row::Cant { p, why, mv } => {
                let reason = match why {
                    Fx::Status(st) => st.id().to_string(),
                    Fx::Cond(c) if c == conds::MUSTRECHARGE => "recharge".to_string(),
                    Fx::Cond(c) if c == conds::FLINCH => "flinch".to_string(),
                    Fx::Cond(c) if c == conds::DISABLE => "Disable".to_string(),
                    Fx::Cond(c) if c == conds::ATTRACT => "Attract".to_string(),
                    Fx::Cond(c) => cond_fullname(c),
                    Fx::Ability(a) => format!("ability: {}", ability_name(a)),
                    Fx::Move(m) if m == moves::FOCUSPUNCH => move_name(m).to_string(),
                    Fx::Move(m) => format!("move: {}", move_name(m)),
                    Fx::None => "nopp".to_string(),
                    other => fx_from(other).unwrap_or_default(),
                };
                let args = if mv.is_none() { vec![] } else { vec![move_name(mv).to_string()] };
                let mut tags = Tags::none();
                // an ability that stops a foe's move (Damp, Armor Tail) names the move's user
                if let Fx::Ability(a) = why {
                    if let Some(Row::Move { p: u, mv: m, .. }) = i.checked_sub(1).map(|j| &rows[j]) {
                        if (*u != p || a == abilities::DAMP) && *m == mv {
                            tags.push(self.of_tag(*u));
                        }
                    }
                }
                out.push(Line::Cant { who: self.ident(p), reason, args, tags });
            }
            Row::Protect { p, by } => {
                out.push(Line::Activate(EffectLine { who: self.ident(p), effect: protect_name(by), args: vec![], tags: Tags::none() }));
            }
            Row::Miss { p, by } => {
                // a Future Sight hit has no move line of its own: its miss marks the last one written
                let fs = matches!(i.checked_sub(1).map(|j| &rows[j]), Some(Row::Once { fx: Fx::Move(m), .. }) if *m == moves::FUTURESIGHT);
                if fs && is_residual(rows, i - 1) {
                    if let Some(Line::Move { tags, .. }) = out.iter_mut().rev().find(|l| matches!(l, Line::Move { .. })) {
                        tags.push(Tag::flag(TagKind::Miss));
                    }
                }
                out.push(Line::Miss { who: self.ident(by), target: Some(self.ident(p)), tags: Tags::none() })
            }
            Row::Fail { p, why } => {
                let Some(p) = p else { return };
                let mut tags = Tags::none();
                // too weak for a substitute (an existing one fails plainly)
                let sub = why == Fx::Cond(conds::SUBSTITUTE) || why == Fx::Move(moves::SHEDTAIL);
                if sub && !self.has_vol_now(rows, i, p, conds::SUBSTITUTE) {
                    tags.push(Tag::flag(TagKind::Weak));
                }
                // an uproar keeps everyone awake (its onAnySetStatus)
                if why == Fx::Cond(conds::UPROAR) {
                    tags.push(Tag::spaced(TagKind::From, "Uproar"));
                    if self.has_vol_now(rows, i, p, conds::UPROAR) {
                        tags.push(Tag::flag(TagKind::Msg));
                    }
                    out.push(Line::Fail { who: self.ident(p), args: vec!["slp".into()], tags });
                    return;
                }
                let args = match why {
                    Fx::None => vec![],
                    Fx::HpFull => vec!["heal".to_string()],
                    Fx::Status(st) => vec![st.id().to_string()],
                    other => fx_from(other).into_iter().collect(),
                };
                out.push(Line::Fail { who: self.ident(p), args, tags });
            }
            Row::Result { how, p } => {
                let Some(p) = p else {
                    out.push(Line::Ohko { tags: Tags::none() });
                    return;
                };
                let who = self.ident(p);
                let none = Tags::none();
                out.push(match how {
                    How::Super => Line::SuperEffective { who, args: vec!["1".into()], tags: none },
                    How::Extreme => Line::SuperEffective { who, args: vec!["2".into()], tags: none },
                    How::Resisted => Line::Resisted { who, args: vec!["1".into()], tags: none },
                    How::Mostly => Line::Resisted { who, args: vec!["2".into()], tags: none },
                    How::Immune => {
                        // a type-based one-hit KO move fails on that type at the accuracy step
                        let mut tags = none;
                        let mv = rows[..i].iter().rev().find_map(|r| if let Row::Move { mv, .. } = r { Some(*mv) } else { None });
                        if mv.map_or(false, |m| matches!(m.data().ohko, Ohko::Type(_))) {
                            tags.push(Tag::flag(TagKind::Ohko));
                        }
                        Line::Immune { who, args: vec![], tags }
                    }
                    How::Ohko => Line::Ohko { tags: none },
                });
            }
            Row::Hits { n, p } => out.push(Line::HitCount { who: self.ident(p), n, tags: Tags::none() }),
            Row::Crit { p } => out.push(Line::Crit(WhoLine { who: self.ident(p), tags: Tags::none() })),
            Row::Hp { p, before, after: a, cause, of } => {
                let (side, slot) = (p.0 as usize, p.1 as usize);
                // Healing Wish clears the status silently before its line, which it writes at full HP too
                let wish = cause == Fx::Cond(conds::HEALINGWISH);
                if wish {
                    self.tr.status[side][slot] = Status::None;
                }
                if a == before && !matches!(cause, Fx::Move(_)) && !wish {
                    self.counts.hp_no_line += 1;
                    return;
                }
                self.tr.hp[side][slot] = a;
                if cause == Fx::Move(moves::PAINSPLIT) {
                    let mut tags = Tags::none();
                    tags.push(Tag::spaced(TagKind::From, "move: Pain Split"));
                    let user = rows[..i].iter().rev().find_map(|r| match r {
                        Row::Move { p: u, mv, .. } if *mv == moves::PAINSPLIT => Some(*u),
                        _ => None,
                    });
                    if user != Some(p) {
                        tags.push(Tag::flag(TagKind::Silent));
                    }
                    out.push(Line::SetHp(HpLine { who: self.ident(p), hp: self.hp_of(p), tags }));
                    return;
                }
                let tags = self.hp_tags(rows, i, p, a > before, cause, of);
                let line = HpLine { who: self.ident(p), hp: self.hp_of(p), tags };
                out.push(if a > before || wish { Line::Heal(line) } else { Line::Damage(line) });
                // Throat Chop's volatile starts silently on a target still standing
                // (a second chop in the step finds it already there)
                let chopped = rows[..i].iter().rposition(|r| matches!(*r, Row::Hp { p: q, after: x, cause: c, .. } if q == p && x > 0 && c == cause));
                let chopped = chopped.map_or(false, |j| {
                    !rows[j + 1..i].iter().any(|r| match *r {
                        Row::Withdraw { p: q, .. } => q == p,
                        Row::VolatileEnd { p: q, c, .. } => q == p && c == conds::THROATCHOP,
                        _ => false,
                    })
                });
                if cause == Fx::Move(moves::THROATCHOP) && a > 0 && !chopped && !self.has_vol_now(rows, i, p, conds::THROATCHOP) {
                    let pos = after.sides[side].pos_of_slot(slot);
                    let now = pos.map_or(false, |x| after.sides[side].pos[x].has_vol(conds::THROATCHOP));
                    // or lost again later in the step
                    let lost = rows[i + 1..].iter().any(|r| match *r {
                        Row::Faint { p: q } | Row::Withdraw { p: q, .. } => q == p,
                        Row::VolatileEnd { p: q, c, .. } => q == p && c == conds::THROATCHOP,
                        _ => false,
                    });
                    if now || lost {
                        let mut t = Tags::none();
                        t.push(Tag::flag(TagKind::Silent));
                        let line = Line::EffectStart(EffectLine { who: self.ident(p), effect: "Throat Chop".into(), args: vec![], tags: t });
                        self.infer(INF_THROAT_CHOP, line, out);
                    }
                }
            }
            Row::Faint { p } => {
                // a self-KO (Misty Explosion and the like) has no HP row
                self.tr.hp[p.0 as usize][p.1 as usize] = 0;
                out.push(Line::Faint(WhoLine { who: self.ident(p), tags: Tags::none() }));
                self.fallen_end(p, out);
                // a Slow Start still counting ends silently with its holder
                if std::mem::take(&mut self.slow[p.0 as usize][p.1 as usize]) {
                    let mut t = Tags::none();
                    t.push(Tag::flag(TagKind::Silent));
                    let line = Line::EffectEnd(EffectLine { who: self.ident(p), effect: "Slow Start".into(), args: vec![], tags: t });
                    self.infer(INF_SLOW_START, line, out);
                }
                self.disguise[p.0 as usize][p.1 as usize] = None;
                self.fainting = Some(p);
            }
            Row::Status { p, st, by, of, rest } => {
                self.tr.status[p.0 as usize][p.1 as usize] = st;
                let mut tags = Tags::none();
                if rest {
                    tags.push(Tag::spaced(TagKind::From, "move: Rest"));
                } else {
                    match by {
                        Fx::Ability(_) | Fx::Item(_) => {
                            tags.push(Tag::spaced(TagKind::From, &fx_from(by).unwrap()));
                            if let Some(o) = of {
                                tags.push(self.of_tag(o));
                            }
                        }
                        // Dire Claw's secondary sets it from its own onHit, with no move named
                        Fx::Move(m) if st == Status::Slp && m.id() != "direclaw" => tags.push(Tag::spaced(TagKind::From, &format!("move: {}", move_name(m)))),
                        Fx::Cond(c) if c == conds::YAWN => {
                            let mut t = Tags::none();
                            t.push(Tag::flag(TagKind::Silent));
                            out.push(Line::EffectEnd(EffectLine { who: self.ident(p), effect: "move: Yawn".into(), args: vec![], tags: t }));
                        }
                        _ => {}
                    }
                }
                out.push(Line::Status { who: self.ident(p), status: st, tags });
            }
            Row::Cure { p, st, by } => {
                self.tr.status[p.0 as usize][p.1 as usize] = Status::None;
                let mut tags = Tags::none();
                match by {
                    Fx::None | Fx::Item(_) => tags.push(Tag::flag(TagKind::Msg)),
                    other => {
                        if let Some(f) = fx_from(other) {
                            tags.push(Tag::spaced(TagKind::From, &f));
                        }
                    }
                }
                out.push(Line::CureStatus { who: self.ident(p), status: st, tags });
            }
            Row::Volatile { p, c, detail, by, of } => {
                if c == conds::MUSTRECHARGE {
                    out.push(Line::MustRecharge(WhoLine { who: self.ident(p), tags: Tags::none() }));
                    return;
                }
                if c == conds::TRAPPED {
                    out.push(Line::Activate(EffectLine { who: self.ident(p), effect: "trapped".into(), args: vec![], tags: Tags::none() }));
                    return;
                }
                if c == conds::PARTIALLYTRAPPED {
                    let mut tags = Tags::none();
                    if let Some(o) = of {
                        tags.push(self.of_tag(o));
                    }
                    let m = match detail {
                        Detail::Move(m) => move_name(m),
                        _ => "",
                    };
                    out.push(Line::Activate(EffectLine { who: self.ident(p), effect: format!("move: {}", m), args: vec![], tags }));
                    return;
                }
                let (effect, args) = vol_start_text(c, detail);
                let mut tags = Tags::none();
                match by {
                    Fx::Ability(_) | Fx::Item(_) => {
                        tags.push(Tag::spaced(TagKind::From, &fx_from(by).unwrap()));
                        if let Some(o) = of {
                            tags.push(self.of_tag(o));
                        }
                    }
                    Fx::Cond(x) if x == conds::LOCKEDMOVE => tags.push(Tag::flag(TagKind::Fatigue)),
                    Fx::Move(m) if m == moves::SHEDTAIL && c == conds::SUBSTITUTE => tags.push(Tag::spaced(TagKind::From, "move: Shed Tail")),
                    _ => {
                        if let (Some(o), true) = (of, c == conds::YAWN || c == conds::CURSE) {
                            tags.push(self.of_tag(o));
                        }
                    }
                }
                let mut args = args;
                if c == conds::CHARGE {
                    if let Fx::Ability(_) = by {
                        args = Self::last_move_before(rows, i).map(|m| vec![move_name(m).to_string()]).unwrap_or_default();
                    }
                }
                out.push(Line::EffectStart(EffectLine { who: self.ident(p), effect, args, tags }));
            }
            Row::VolatileEnd { p, c, by } => {
                if by == Fx::Ability(abilities::ILLUSION) {
                    let (side, slot) = (p.0 as usize, p.1 as usize);
                    self.disguise[side][slot] = None;
                    let details = self.details(p, self.tr.species[side][slot]);
                    out.push(Line::Switch { kind: SwitchKind::Replace, who: self.ident(p), details, hp: None, tags: Tags::none() });
                    out.push(Line::EffectEnd(EffectLine { who: self.ident(p), effect: "Illusion".into(), args: vec![], tags: Tags::none() }));
                    return;
                }
                let mut tags = Tags::none();
                let mut effect = vol_end_text(c);
                if c == conds::PARTIALLYTRAPPED {
                    if let Some(m) = self.trap_move(rows, i, p) {
                        effect = move_name(m).to_string();
                    }
                    tags.push(Tag::flag(TagKind::PartiallyTrapped));
                }
                if let Some(f) = fx_from(by) {
                    tags.push(Tag::spaced(TagKind::From, &f));
                }
                out.push(Line::EffectEnd(EffectLine { who: self.ident(p), effect, args: vec![], tags }));
            }
            Row::VolatileActed { p, c, detail, of } => {
                let effect = if c == conds::CONFUSION { "confusion".to_string() } else { cond_fullname(c) };
                let mut args = vec![];
                if let Detail::Move(m) = detail {
                    args.push(move_name(m).to_string());
                }
                let mut tags = Tags::none();
                if c == conds::SUBSTITUTE && args.is_empty() {
                    tags.push(Tag::flag(TagKind::Damage));
                }
                if let (Some(o), false) = (of, c == conds::DESTINYBOND) {
                    tags.push(self.of_tag(o));
                }
                out.push(Line::Activate(EffectLine { who: self.ident(p), effect, args, tags }));
            }
            Row::Boost { p, by_stat, by } if by == Fx::Move(moves::BELLYDRUM) || by == Fx::Ability(abilities::ANGERPOINT) => {
                // the stage is set, not raised: the line names the stage reached
                let stage = self.boosts_at(rows, i + 1, p);
                for (st, &d) in by_stat.iter().enumerate() {
                    if d != 0 {
                        let mut tags = Tags::none();
                        tags.push(Tag::spaced(TagKind::From, &fx_from(by).unwrap()));
                        out.push(Line::SetBoost(BoostLine { who: self.ident(p), stat: BOOST_IDS[st].to_string(), n: stage[st] as i32, tags }));
                    }
                }
            }
            Row::Boost { p, by_stat, by } => {
                let order = boost_order_of(rows, i, by);
                for st in order {
                    let d = by_stat[st];
                    if d == 0 {
                        continue;
                    }
                    let mut tags = Tags::none();
                    if let Fx::Item(_) = by {
                        tags.push(Tag::spaced(TagKind::From, &fx_from(by).unwrap()));
                    }
                    let b = BoostLine { who: self.ident(p), stat: BOOST_IDS[st].to_string(), n: (d as i32).abs(), tags };
                    out.push(if d > 0 { Line::Boost(b) } else { Line::Unboost(b) });
                }
            }
            // stats at their limit, then the raise of the rest by the same effect: one table, in its order
            Row::BoostLimit { p, stats, up: true, by } if matches!(rows.get(i + 1), Some(Row::Boost { p: q, by: b, .. }) if *q == p && *b == by) => {
                let Some(Row::Boost { by_stat, .. }) = rows.get(i + 1) else { return };
                // the drops of a move that lists them first (Shell Smash, Curse) come before the table
                let drops_first = matches!(by, Fx::Move(m) if m == moves::SHELLSMASH || m == moves::CURSE);
                let order = boost_order_of(rows, i, by);
                let passes: &[bool] = if drops_first { &[true, false] } else { &[false] };
                for &drops in passes {
                    for &st in &order {
                        let n = if stats[st] { 0 } else { by_stat[st] as i32 };
                        if (!stats[st] && n == 0) || (drops_first && drops != (n < 0)) {
                            continue;
                        }
                        let b = BoostLine { who: self.ident(p), stat: BOOST_IDS[st].to_string(), n: n.abs(), tags: Tags::none() };
                        out.push(if n < 0 { Line::Unboost(b) } else { Line::Boost(b) });
                    }
                }
                self.skip.push(i + 1);
            }
            Row::BoostLimit { p, stats, up, .. } => {
                for (st, &on) in stats.iter().enumerate() {
                    if !on {
                        continue;
                    }
                    let b = BoostLine { who: self.ident(p), stat: BOOST_IDS[st].to_string(), n: 0, tags: Tags::none() };
                    out.push(if up { Line::Boost(b) } else { Line::Unboost(b) });
                }
            }
            Row::BoostReset { p, what, of, by } => {
                let mut tags = Tags::none();
                if let Some(f) = fx_from(by) {
                    tags.push(Tag::spaced(TagKind::From, &f));
                }
                match (what, p) {
                    (Reset::Field, _) => out.push(Line::ClearAllBoost { tags: Tags::none() }),
                    (Reset::All, Some(p)) => {
                        // Clear Smog's line names no source
                        if by == Fx::Move(moves::CLEARSMOG) {
                            tags = Tags::none();
                        }
                        if let Some(o) = of {
                            tags.push(Tag::spaced(TagKind::Of, &self.ident(o).to_string()));
                        }
                        out.push(Line::ClearBoost(WhoLine { who: self.ident(p), tags }))
                    }
                    (Reset::Negative, Some(p)) => out.push(Line::ClearNegativeBoost(WhoLine { who: self.ident(p), tags })),
                    (Reset::Invert, Some(p)) => out.push(Line::InvertBoost(WhoLine { who: self.ident(p), tags })),
                    (Reset::Copy, Some(p)) => {
                        let other = of.map(|o| self.ident(o)).unwrap_or_else(|| self.ident(p));
                        out.push(Line::CopyBoost { who: self.ident(p), other, tags })
                    }
                    (Reset::Swap, Some(p)) => {
                        let other = of.map(|o| self.ident(o)).unwrap_or_else(|| self.ident(p));
                        let args = match by {
                            Fx::Move(m) if m == moves::GUARDSWAP => vec!["def, spd".to_string()],
                            Fx::Move(m) if m == moves::POWERSWAP => vec!["atk, spa".to_string()],
                            _ => vec![],
                        };
                        out.push(Line::SwapBoost { who: self.ident(p), other, args, tags })
                    }
                    _ => {}
                }
            }
            Row::Blocked { p, by, what } => {
                let Some(p) = p else { return };
                let mut tags = Tags::none();
                match by {
                    Fx::Ability(a) if what == Fx::None && a.id() != "flowerveil" => {
                        // a stat drop prevented: "-fail ... unboost", naming the stat for the abilities that guard one
                        let mut args = vec!["unboost".to_string()];
                        if let Some(st) = unboost_stat(a) {
                            args.push(st.to_string());
                        }
                        tags.push(Tag::spaced(TagKind::From, &format!("ability: {}", ability_name(a))));
                        tags.push(self.of_tag(p));
                        out.push(Line::Fail { who: self.ident(p), args, tags });
                    }
                    Fx::Ability(a) => {
                        // an ally's ability names its holder (the Ability row before); Flower Veil blocks stat drops this way too
                        let holder = match i.checked_sub(1).map(|j| &rows[j]) {
                            Some(Row::Ability { p: h, ab, of: Some(t) }) if *ab == a && *t == p => *h,
                            _ => p,
                        };
                        tags.push(self.of_tag(holder));
                        out.push(Line::Block(EffectLine { who: self.ident(p), effect: format!("ability: {}", ability_name(a)), args: vec![], tags }));
                    }
                    other => {
                        let eff = fx_from(other).unwrap_or_default();
                        out.push(Line::Activate(EffectLine { who: self.ident(p), effect: eff, args: vec![], tags }));
                    }
                }
            }
            Row::Ability { p, ab, of } => self.ability_row(rows, i, p, ab, of, after, out),
            Row::AbilityChange { p, from, to, by } => {
                // losing Slow Start ends its count silently
                if from == abilities::SLOWSTART && std::mem::take(&mut self.slow[p.0 as usize][p.1 as usize]) {
                    let mut t = Tags::none();
                    t.push(Tag::flag(TagKind::Silent));
                    let line = Line::EffectEnd(EffectLine { who: self.ident(p), effect: "Slow Start".into(), args: vec![], tags: t });
                    self.infer(INF_SLOW_START, line, out);
                }
                let mut tags = Tags::none();
                if let Some(f) = fx_from(by) {
                    tags.push(Tag::spaced(TagKind::From, &f));
                }
                match by {
                    Fx::Ability(a) if a == abilities::RECEIVER || a == abilities::POWEROFALCHEMY => {
                        // the ally that just fainted, named at its position
                        let ally = rows[..i].iter().rev().find_map(|r| match *r {
                            Row::Faint { p: q } if q.0 == p.0 && q != p => Some(q),
                            _ => None,
                        });
                        if let Some(o) = ally {
                            let pos = self.tr.pos_of(o);
                            tags.push(Tag::spaced(TagKind::Of, &Ident::new(o.0, pos, self.name(o)).to_string()));
                        }
                    }
                    Fx::Ability(_) => {
                        // the active foes that have the ability now (Trace picks one at random), else any holder
                        let foes: Vec<Who> = (0..MAX_ACTIVE)
                            .filter_map(|x| self.tr.at[1 - p.0 as usize][x].map(|k| (1 - p.0, k)))
                            .filter(|&w| self.tr.active[w.0 as usize][w.1 as usize] && self.tr.hp[w.0 as usize][w.1 as usize] > 0 && self.ability_now(rows, i, w) == to)
                            .collect();
                        if let Some(o) = foes.first().copied().or_else(|| self.holder_of(after, p, to)) {
                            let mut alt = vec![];
                            for &f in foes.iter().skip(1) {
                                let mut t = tags.clone();
                                t.push(self.of_tag(f));
                                alt.push(t);
                            }
                            tags.push(self.of_tag(o));
                            if !alt.is_empty() {
                                let who = self.ident(p);
                                let line = |t: Tags| Line::Ability(EffectLine { who: who.clone(), effect: ability_name(to).to_string(), args: vec![ability_name(from).to_string()], tags: t });
                                let others = alt.into_iter().map(line).collect();
                                let chosen = line(tags.clone());
                                self.alts.push(Alt { line: chosen, others, why: ALT_TRACE });
                            }
                        }
                    }
                    Fx::Move(m) if m == moves::ENTRAINMENT => {
                        if let Some(u) = rows[..i].iter().rev().find_map(|r| match *r {
                            Row::Move { p: u, mv, .. } if mv == m => Some(u),
                            _ => None,
                        }) {
                            if u != p {
                                tags.push(self.of_tag(u));
                            }
                        }
                    }
                    _ => {}
                }
                out.push(Line::Ability(EffectLine { who: self.ident(p), effect: ability_name(to).to_string(), args: vec![ability_name(from).to_string()], tags }));
            }
            Row::Item { p, item, what, of, by } => {
                let mut tags = Tags::none();
                let who = self.ident(p);
                let name = item_name(item).to_string();
                match what {
                    ItemWhat::Used => {
                        if item.data().is_berry {
                            tags.push(Tag::flag(TagKind::Eat));
                        } else if item.id().ends_with("gem") {
                            tags.push(Tag::spaced(TagKind::From, "gem"));
                            if let Some(m) = Self::last_move_of(rows, i, p) {
                                tags.push(Tag::spaced(TagKind::Move, move_name(m)));
                            }
                        }
                        if let Some(o) = of {
                            tags.push(self.of_tag(o));
                        }
                        out.push(Line::EndItem(EffectLine { who: who.clone(), effect: name, args: vec![], tags }));
                        if item.id() == "whiteherb" {
                            let mut t = Tags::none();
                            t.push(Tag::flag(TagKind::Silent));
                            out.push(Line::ClearNegativeBoost(WhoLine { who, tags: t }));
                        }
                    }
                    ItemWhat::Removed => {
                        if let Fx::Move(m) = by {
                            if m == moves::BUGBITE || m == moves::PLUCK {
                                tags.push(Tag::spaced(TagKind::From, "stealeat"));
                                tags.push(Tag::spaced(TagKind::Move, move_name(m)));
                            } else {
                                tags.push(Tag::spaced(TagKind::From, &fx_from(by).unwrap()));
                            }
                        } else if let Some(f) = fx_from(by) {
                            tags.push(Tag::spaced(TagKind::From, &f));
                        }
                        if let Some(o) = of {
                            tags.push(Tag::spaced(TagKind::Of, &self.ident(o).to_string()));
                        }
                        out.push(Line::EndItem(EffectLine { who, effect: name, args: vec![], tags }));
                    }
                    ItemWhat::Found if by == Fx::Move(moves::POLTERGEIST) => {
                        out.push(Line::Activate(EffectLine { who, effect: "move: Poltergeist".into(), args: vec![name], tags }));
                    }
                    ItemWhat::Received | ItemWhat::Found => {
                        if let Some(f) = fx_from(by) {
                            tags.push(Tag::spaced(TagKind::From, &f));
                        }
                        let swapped = matches!(by, Fx::Move(m) if m == moves::TRICK || m == moves::SWITCHEROO);
                        // a stolen item leaves its holder silently first
                        if let (Fx::Move(m), Some(o)) = (by, of) {
                            if m == moves::THIEF || m == moves::COVET {
                                let mut t = Tags::none();
                                t.push(Tag::flag(TagKind::Silent));
                                t.push(Tag::spaced(TagKind::From, &format!("move: {}", move_name(m))));
                                t.push(self.of_tag(p));
                                out.push(Line::EndItem(EffectLine { who: self.ident(o), effect: name.clone(), args: vec![], tags: t }));
                            }
                        }
                        if let (Some(o), false) = (of, swapped) {
                            tags.push(Tag::spaced(TagKind::Of, &self.ident(o).to_string()));
                        }
                        out.push(Line::Item(EffectLine { who, effect: name, args: vec![], tags }));
                    }
                    ItemWhat::Activated if item == items::LEPPABERRY => {
                        tags.push(Tag::flag(TagKind::Consumed));
                        let mv = self.leppa_move(rows, i, p);
                        let line = Line::Activate(EffectLine { who, effect: format!("item: {}", name), args: vec![move_name(mv).to_string()], tags });
                        self.infer(INF_LEPPA, line, out);
                    }
                    ItemWhat::Activated => {
                        if RESIST_BERRIES.contains(&item.id()) {
                            tags.push(Tag::flag(TagKind::Weaken));
                            out.push(Line::EndItem(EffectLine { who, effect: name, args: vec![], tags }));
                        } else {
                            out.push(Line::Activate(EffectLine { who, effect: format!("item: {}", name), args: vec![], tags }));
                        }
                    }
                }
            }
            Row::MegaStone { .. } => {}
            Row::Mega { p, form } => {
                let (side, slot) = (p.0 as usize, p.1 as usize);
                self.tr.species[side][slot] = form;
                self.apparent[side][slot] = form.data().types;
                let stone = match rows[..i].iter().rev().find(|x| matches!(x, Row::MegaStone { p: q, .. } if *q == p)) {
                    Some(Row::MegaStone { stone, .. }) => item_name(*stone).to_string(),
                    _ => String::new(),
                };
                out.push(Line::DetailsChange { who: self.ident(p), details: self.details(p, form), tags: Tags::none() });
                out.push(Line::Mega { who: self.ident(p), species: self.name(p).to_string(), stone, tags: Tags::none() });
                // the new ability ends the old one's count
                self.fallen_end(p, out);
            }
            Row::Form { p, form, by } => {
                self.tr.species[p.0 as usize][p.1 as usize] = form;
                self.apparent[p.0 as usize][p.1 as usize] = form.data().types;
                if PERMANENT_FORMS.contains(&form.id()) {
                    // Zero to Hero changes on the way out, still at its position
                    let leaving = matches!(i.checked_sub(1).map(|j| &rows[j]), Some(Row::Withdraw { p: q, .. }) if *q == p);
                    let who = if leaving { Ident::new(p.0, self.tr.pos_of(p), self.name(p)) } else { self.ident(p) };
                    out.push(Line::DetailsChange { who, details: self.details(p, form), tags: Tags::none() });
                    return;
                }
                let mut tags = Tags::none();
                if let Some(f) = fx_from(by) {
                    tags.push(Tag::spaced(TagKind::From, &f));
                }
                out.push(Line::FormeChange { who: self.ident(p), species: species_name(form).to_string(), args: vec![String::new()], tags });
            }
            Row::Transform { p, into } => {
                self.apparent[p.0 as usize][p.1 as usize] = self.apparent[into.0 as usize][into.1 as usize];
                let mut tags = Tags::none();
                // Imposter's transformation (not the move Transform used by an Imposter holder)
                let ab = after.sides[p.0 as usize].mons[p.1 as usize].base_ability;
                let by_move = matches!(i.checked_sub(1).map(|j| &rows[j]), Some(Row::Move { p: q, mv, .. }) if *q == p && *mv == moves::TRANSFORM);
                if ab == abilities::IMPOSTER && !by_move {
                    tags.push(Tag::spaced(TagKind::From, "ability: Imposter"));
                }
                out.push(Line::Transform { who: self.ident(p), into: self.ident(into), tags });
            }
            Row::Types { p, types, added, by, .. } => {
                let mut tags = Tags::none();
                if by == Fx::Move(moves::REFLECTTYPE) {
                    // names the move and its target, not the types
                    tags.push(Tag::spaced(TagKind::From, "move: Reflect Type"));
                    let t = rows[..i].iter().rev().find_map(|r| match *r {
                        Row::Move { p: u, mv, target, .. } if u == p && mv == moves::REFLECTTYPE => target,
                        _ => None,
                    });
                    if let Some(t) = t {
                        tags.push(self.of_tag(t));
                    }
                    // copied from a foe, the new types stay unseen until the turn ends
                    if !t.map_or(false, |t| t.0 != p.0) {
                        self.apparent[p.0 as usize][p.1 as usize] = types;
                    }
                    out.push(Line::EffectStart(EffectLine { who: self.ident(p), effect: "typechange".into(), args: vec![], tags }));
                    return;
                }
                if added == Type::Typeless {
                    self.apparent[p.0 as usize][p.1 as usize] = types;
                }
                let shown = match by {
                    Fx::Move(m) => TYPE_MOVES_NAMED.contains(&m.id()),
                    _ => true,
                };
                if let (true, Some(f)) = (shown, fx_from(by)) {
                    tags.push(Tag::spaced(TagKind::From, &f));
                }
                let (effect, arg) = if added != Type::Typeless {
                    ("typeadd".to_string(), type_name(added))
                } else {
                    let mut names = vec![type_name(types[0])];
                    if types[1] != Type::Typeless {
                        names.push(type_name(types[1]));
                    }
                    ("typechange".to_string(), names.join("/"))
                };
                out.push(Line::EffectStart(EffectLine { who: self.ident(p), effect, args: vec![arg], tags }));
            }
            Row::Weather { w, by, of } => {
                let mut tags = Tags::none();
                if let Some(f) = fx_from(by) {
                    tags.push(Tag::spaced(TagKind::From, &f));
                    if let Some(o) = of {
                        tags.push(Tag::spaced(TagKind::Of, &self.ident(o).to_string()));
                    }
                }
                out.push(Line::Weather(FieldLine { effect: weather_name(w).to_string(), tags }));
            }
            Row::Field { c, start, by, of } => {
                let mut tags = Tags::none();
                if let Some(f) = fx_from(by) {
                    tags.push(Tag::spaced(TagKind::From, &f));
                }
                if let Some(o) = of {
                    tags.push(Tag::spaced(TagKind::Of, &self.ident(o).to_string()));
                }
                let effect = if start { cond_fullname(c) } else { field_text(c) };
                if c == conds::MAGICROOM {
                    if start {
                        self.room_setter = of;
                    } else if let Some(o) = self.room_setter {
                        tags.push(self.of_tag(o));
                    }
                }
                out.push(if start { Line::FieldStart(FieldLine { effect, tags }) } else { Line::FieldEnd(FieldLine { effect, tags }) });
            }
            Row::Side { side, c, what, p, by } => {
                let mut tags = Tags::none();
                if let Some(f) = fx_from(by) {
                    tags.push(Tag::spaced(TagKind::From, &f));
                }
                let mut effect = side_text(c);
                match what {
                    SideWhat::Start => out.push(Line::SideStart(SideLine { side: SideRef(side), effect, tags })),
                    SideWhat::End => {
                        if let Some(p) = p {
                            tags.push(Tag::spaced(TagKind::Of, &self.ident(p).to_string()));
                        }
                        // a hazard cleared by a move: its plain name and the move's user
                        let clear = matches!(by, Fx::Move(m) if m == moves::DEFOG || m == moves::RAPIDSPIN || m == moves::MORTALSPIN);
                        let hazard = [conds::SPIKES, conds::TOXICSPIKES, conds::STEALTHROCK, conds::STICKYWEB].contains(&c);
                        let tidy = by == Fx::None && matches!(rows[..i].iter().rev().find(|r| matches!(r, Row::Move { .. })), Some(Row::Move { mv, .. }) if *mv == moves::TIDYUP);
                        if tidy && hazard {
                            effect = cond_plain(c);
                        } else if clear && hazard && p.is_none() {
                            effect = cond_plain(c);
                            if let Some(u) = rows[..i].iter().rev().find_map(|r| if let Row::Move { p, .. } = r { Some(*p) } else { None }) {
                                tags.push(self.of_tag(u));
                            }
                        }
                        out.push(Line::SideEnd(SideLine { side: SideRef(side), effect, tags }))
                    }
                    SideWhat::Acted => {
                        if let Some(p) = p {
                            out.push(Line::Activate(EffectLine { who: self.ident(p), effect: cond_fullname(c), args: vec![], tags }));
                        }
                    }
                }
            }
            Row::Once { p, fx, of } => match p {
                Some(p) => self.once_row(rows, i, p, fx, of, out),
                None => {
                    out.push(Line::FieldActivate(FieldLine { effect: fx_from(fx).unwrap_or_default(), tags: Tags::none() }));
                }
            },
            Row::Pp { p, mv, lost, by } => {
                let eff = fx_from(by).unwrap_or_default();
                out.push(Line::Activate(EffectLine { who: self.ident(p), effect: eff, args: vec![move_name(mv).to_string(), lost.to_string()], tags: Tags::none() }));
            }
            Row::Revive { p } => {
                let (side, slot) = (p.0 as usize, p.1 as usize);
                self.tr.hp[side][slot] = self.tr.maxhp[side][slot] / 2;
                // the revival clears the status before its line
                self.tr.status[side][slot] = Status::None;
                let mut tags = Tags::none();
                tags.push(Tag::spaced(TagKind::From, "move: Revival Blessing"));
                out.push(Line::Heal(HpLine { who: Ident::new(p.0, None, self.name(p)), hp: self.hp_of(p), tags }));
            }
            Row::Swap { p, pos, by } => {
                let side = p.0 as usize;
                let who = self.ident(p);
                self.tr.at[side].swap(0, 1);
                let mut tags = Tags::none();
                if let Some(f) = fx_from(by) {
                    tags.push(Tag::spaced(TagKind::From, &f));
                }
                out.push(Line::Swap { who, pos, tags });
            }
            Row::End { winner } => {
                out.push(Line::Blank);
                out.push(match winner {
                    Winner::Side(s) => Line::Win(format!("p{}", s + 1)),
                    _ => Line::Tie,
                });
            }
        }
    }

    /// A one-off row of a Pokémon: the line kind and text are the effect's own.
    fn once_row(&mut self, rows: &[Row], i: usize, p: Who, fx: Fx, of: Option<Who>, out: &mut Vec<Line>) {
        let who = self.ident(p);
        let line = |effect: &str, tags: Tags| EffectLine { who: who.clone(), effect: effect.to_string(), args: vec![], tags };
        let of_tags = |w: &Writer| {
            let mut t = Tags::none();
            if let Some(o) = of {
                t.push(w.of_tag(o));
            }
            t
        };
        let flag = |k: TagKind| {
            let mut t = Tags::none();
            t.push(Tag::flag(k));
            t
        };
        let l = match fx {
            Fx::Cond(c) if c == conds::DESTINYBOND => Line::SingleMove(line("Destiny Bond", Tags::none())),
            Fx::Cond(c) if c == conds::GLAIVERUSH => Line::SingleMove(line("Glaive Rush", flag(TagKind::Silent))),
            Fx::Cond(c) if c == conds::UPROAR => Line::EffectStart(line("Uproar", flag(TagKind::Upkeep))),
            Fx::Cond(c) if c == conds::FUTUREMOVE || c.id() == "futuresight" => {
                let m = self.slot_move(p, conds::FUTUREMOVE).unwrap_or(moves::FUTURESIGHT);
                Line::EffectEnd(line(&format!("move: {}", move_name(m)), Tags::none()))
            }
            Fx::Cond(c) if c == conds::HELPINGHAND => Line::SingleTurn(line(&singleturn_text(c), of_tags(self))),
            Fx::Cond(c) => Line::SingleTurn(line(&singleturn_text(c), Tags::none())),
            Fx::Move(m) if m == moves::INSTRUCT => Line::SingleTurn(line("move: Instruct", of_tags(self))),
            Fx::Move(m) if m == moves::FUTURESIGHT && !matches!(i.checked_sub(1).map(|j| &rows[j]), Some(Row::Move { mv, .. }) if *mv == m) => {
                Line::EffectEnd(line("move: Future Sight", Tags::none()))
            }
            Fx::Move(m) if m == moves::FUTURESIGHT => Line::EffectStart(line("move: Future Sight", Tags::none())),
            Fx::Move(m) if m == moves::CHILLYRECEPTION => Line::Prepare(line("Chilly Reception", flag(TagKind::Premajor))),
            Fx::Move(m) if m == moves::SKILLSWAP => {
                // the abilities are named only between foes: the target's, then the user's
                let mut args = vec![String::new(), String::new()];
                if let Some(o) = of {
                    if o.0 != p.0 {
                        args = vec![ability_name(self.ability_now(rows, i, o)).to_string(), ability_name(self.ability_now(rows, i, p)).to_string()];
                    }
                }
                Line::Activate(EffectLine { who: who.clone(), effect: "Skill Swap".into(), args, tags: of_tags(self) })
            }
            Fx::Move(m) if (m == moves::TRICK || m == moves::SWITCHEROO) && of.is_some() => {
                self.trick_ends(rows, i, p, of.unwrap(), m);
                Line::Activate(line(&format!("move: {}", move_name(m)), of_tags(self)))
            }
            // a move that breaks protection
            Fx::Move(m) if m.data().breaks_protect && m != moves::FEINT => Line::Activate(line(&format!("move: {}", move_name(m)), flag(TagKind::Broken))),
            Fx::Move(m) => Line::Activate(line(&format!("move: {}", move_name(m)), of_tags(self))),
            Fx::Ability(a) if a == abilities::SLOWSTART => {
                self.slow[p.0 as usize][p.1 as usize] = false;
                Line::EffectEnd(line("Slow Start", Tags::none()))
            }
            // a contact move let through a protection by its user's ability: Showdown's "-zbroken" on the target
            Fx::Ability(a) if (a == abilities::PIERCINGDRILL || a == abilities::UNSEENFIST) && of.is_some() => {
                Line::ZBroken(WhoLine { who: who.clone(), tags: Tags::none() })
            }
            Fx::Ability(a) => Line::Activate(line(&format!("ability: {}", ability_name(a)), of_tags(self))),
            other => Line::SingleTurn(line(&fx_from(other).unwrap_or_default(), Tags::none())),
        };
        out.push(l);
    }

    /// Trick with one side holding nothing: the empty side's loss is a silent "-enditem" of the item it
    /// gave, the target's line first. Queued after the Trick's own item rows.
    fn trick_ends(&mut self, rows: &[Row], i: usize, user: Who, target: Who, m: MoveId) {
        let mut got = [None, None];
        let mut last = i;
        // the activation row names Trick for Switcheroo too; the item rows name the move used
        let mut m = m;
        for (j, r) in rows.iter().enumerate().skip(i + 1).take(2) {
            match *r {
                Row::Item { p, item, what: ItemWhat::Received, by: Fx::Move(x), .. } if x == moves::TRICK || x == moves::SWITCHEROO => {
                    m = x;
                    if p == target {
                        got[0] = Some(item);
                    } else if p == user {
                        got[1] = Some(item);
                    }
                    last = j;
                }
                _ => break,
            }
        }
        let end = |w: &Writer, p: Who, item: ItemId| {
            let mut tags = Tags::none();
            tags.push(Tag::flag(TagKind::Silent));
            tags.push(Tag::spaced(TagKind::From, &format!("move: {}", move_name(m))));
            Line::EndItem(EffectLine { who: w.ident(p), effect: item_name(item).to_string(), args: vec![], tags })
        };
        if let (None, Some(theirs)) = (got[0], got[1]) {
            // the target's line comes before the user's "-item"
            let l = end(self, target, theirs);
            self.pending.push((i, l, None));
        }
        if let (Some(mine), None) = (got[0], got[1]) {
            let l = end(self, user, mine);
            self.pending.push((last, l, None));
        }
    }

    /// The ability of `w` before row `i`: the State before the step and the changes since.
    fn ability_now(&self, rows: &[Row], i: usize, w: Who) -> AbilityId {
        if self.starting {
            // the State held is the one after the rows: undo the later changes
            let later = rows[i..].iter().find_map(|r| match *r {
                Row::AbilityChange { p, from, .. } if p == w => Some(from),
                _ => None,
            });
            if let Some(a) = later {
                return a;
            }
        }
        let mut a = self.prev.as_ref().map_or(AbilityId(0), |b| b.sides[w.0 as usize].mons[w.1 as usize].ability);
        for (j, r) in rows[..i].iter().enumerate() {
            match *r {
                Row::AbilityChange { p, to, .. } if p == w => a = to,
                // an earlier swap in the step (Skill Swap, Wandering Spirit) gave it the other one's ability
                Row::Once { p: Some(p), fx: Fx::Move(m), of: Some(o) } if m == moves::SKILLSWAP && (p == w || o == w) && p != o => {
                    a = self.ability_now(rows, j, if p == w { o } else { p });
                }
                // a Mega Evolution takes the new form's ability
                Row::Mega { p, form } if p == w => a = form.data().abilities[0],
                _ => {}
            }
        }
        a
    }

    /// The turn's end shows the real types of a Pokémon whose shown types differ (Showdown's apparentType).
    fn show_types(&mut self, after: &State, out: &mut Vec<Line>) {
        for side in 0..SIDES {
            for pos in 0..MAX_ACTIVE {
                let Some(k) = self.tr.at[side][pos] else { continue };
                if !self.tr.active[side][k as usize] {
                    continue;
                }
                let real = after.sides[side].mons[k as usize].types;
                if real == self.apparent[side][k as usize] {
                    continue;
                }
                self.apparent[side][k as usize] = real;
                let mut names = vec![type_name(real[0])];
                if real[1] != Type::Typeless {
                    names.push(type_name(real[1]));
                }
                let mut t = Tags::none();
                t.push(Tag::flag(TagKind::Silent));
                let who = self.ident((side as u8, k));
                let line = Line::EffectStart(EffectLine { who: who.clone(), effect: "typechange".into(), args: vec![names.join("/")], tags: t.clone() });
                self.infer(INF_TYPES, line, out);
                // the typechange line drops an added type: it is put back
                let added = after.sides[side].mons[k as usize].added_type;
                if added != Type::Typeless {
                    let line = Line::EffectStart(EffectLine { who, effect: "typeadd".into(), args: vec![type_name(added)], tags: t });
                    self.infer(INF_TYPES, line, out);
                }
            }
        }
    }

    /// Supreme Overlord's count ends silently when its holder faints or loses the ability.
    fn fallen_end(&mut self, p: Who, out: &mut Vec<Line>) {
        let n = std::mem::take(&mut self.fallen[p.0 as usize][p.1 as usize]);
        if n > 0 {
            let mut t = Tags::none();
            t.push(Tag::flag(TagKind::Silent));
            let line = Line::EffectEnd(EffectLine { who: self.ident(p), effect: format!("fallen{}", n), args: vec![], tags: t });
            self.infer(INF_FALLEN, line, out);
        }
    }

    /// Perish Song's silent starts, for each Pokémon whose count starts (getAllActive order); an immunity's
    /// line (Soundproof) comes in that order too.
    fn perish_starts(&mut self, rows: &[Row], i: usize, end: usize, after: &State) {
        let Some(k) = (i + 1..end).find(|&j| matches!(rows[j], Row::Once { p: None, fx: Fx::Move(m), .. } if m == moves::PERISHSONG)) else { return };
        let mut anchor = i;
        for side in 0..SIDES {
            for pos in 0..MAX_ACTIVE {
                let Some(slot) = self.tr.at[side][pos] else { continue };
                if !self.tr.active[side][slot as usize] {
                    continue;
                }
                let w = (side as u8, slot);
                // a miss or an ability that takes the move (Soundproof, an absorbing ability) comes in order
                let blocked = |r: &Row| match *r {
                    Row::Ability { p, .. } | Row::Miss { p, .. } => p == w,
                    Row::Hp { p, cause: Fx::Ability(_), .. } | Row::Boost { p, by: Fx::Ability(_), .. } => p == w,
                    Row::Result { how: How::Immune, p: Some(p) } => p == w,
                    _ => false,
                };
                if let Some(j) = (i + 1..k).find(|&j| blocked(&rows[j])) {
                    anchor = j;
                    continue;
                }
                let later = rows[k..].iter().any(|r| matches!(r, Row::Volatile { p, c, detail: Detail::Num(3), .. } if *p == w && *c == conds::PERISHSONG));
                let had = self.has_vol_now(rows, i, w, conds::PERISHSONG);
                let now = after.sides[side].pos_of_slot(slot as usize).map_or(false, |x| after.sides[side].pos[x].has_vol(conds::PERISHSONG));
                // every Pokémon standing gets it, those that faint later in the step too
                let alive = self.tr.hp[side][slot as usize] > 0;
                if !had && (later || now || alive) {
                    let mut t = Tags::none();
                    t.push(Tag::flag(TagKind::Silent));
                    let line = Line::EffectStart(EffectLine { who: self.ident(w), effect: "perish3".into(), args: vec![], tags: t });
                    self.pending.push((anchor, line, None));
                }
            }
        }
    }

    /// The move of a slot condition (Future Sight's) at the position `p` stands at.
    fn slot_move(&self, p: Who, c: Cond) -> Option<MoveId> {
        let b = self.prev.as_ref()?;
        let side = p.0 as usize;
        let pos = self.tr.pos_of(p)? as usize;
        let sc = b.sides[side].pos[pos].slot_conds.iter().take(b.sides[side].pos[pos].nslot_conds as usize).find(|x| x.id == c)?;
        Some(MoveId(sc.data as u16)).filter(|m| m.0 != 0)
    }

    /// Writes the residual lines with no row whose order passes `before`.
    /// A holder that fainted first runs no handler.
    fn flush_residual(&mut self, before: impl Fn((f64, i32)) -> bool, out: &mut Vec<Line>) {
        let mut k = 0;
        while k < self.res_lines.len() {
            if before(self.res_lines[k].0) {
                let (_, w, src, l, rule) = self.res_lines.remove(k);
                let gone = |s: Who| !self.tr.active[s.0 as usize][s.1 as usize] || self.tr.hp[s.0 as usize][s.1 as usize] == 0;
                if self.tr.hp[w.0 as usize][w.1 as usize] > 0 && src.map_or(true, gone) {
                    self.infer(rule, l, out);
                }
            } else {
                k += 1;
            }
        }
    }

    /// The residual's silent ends that have no row: Throat Chop, Syrup Bomb and Yawn running out (Yawn when
    /// its sleep fails), a partial trap whose source has left or fainted by the time its handler runs (the
    /// source to check goes with the line). `i` is the residual's first row.
    fn silent_residual_ends(&self, rows: &[Row], i: usize, before: &State, after: &State) -> Vec<ResLine> {
        let mut out = self.silent_residual_ends_unsorted(rows, i, before, after);
        // by order, then the faster holder first
        out.sort_by(|a, b| a.0 .0.partial_cmp(&b.0 .0).unwrap_or(std::cmp::Ordering::Equal).then(b.0 .1.cmp(&a.0 .1)));
        out
    }

    fn silent_residual_ends_unsorted(&self, rows: &[Row], i: usize, before: &State, after: &State) -> Vec<ResLine> {
        let mut out = vec![];
        let speed = |w: Who| after.sides[w.0 as usize].mons[w.1 as usize].speed;
        let silent = || {
            let mut t = Tags::none();
            t.push(Tag::flag(TagKind::Silent));
            t
        };
        for side in 0..SIDES {
            for pos in 0..MAX_ACTIVE {
                let Some(k) = self.tr.at[side][pos] else { continue };
                if !self.tr.active[side][k as usize] {
                    continue;
                }
                let w = (side as u8, k);
                let who = self.ident(w);
                // its volatiles from before the step, unless it left or came in since (an Ally Switch keeps them)
                let moved = rows[..i].iter().any(|r| matches!(r, Row::Enter { p, .. } | Row::Withdraw { p, .. } if *p == w));
                let at = before.sides[side].pos_of_slot(k as usize).filter(|_| !moved);
                let vol = |c: Cond| at.and_then(|x| before.sides[side].pos[x].vol(c).copied());
                // running out this residual
                for (c, name) in [(conds::THROATCHOP, "Throat Chop"), (conds::SYRUPBOMB, "Syrup Bomb")] {
                    if vol(c).map_or(false, |v| v.duration == 1) && self.has_vol_now(rows, i, w, c) && !self.syrup_gone.contains(&(w, c)) {
                        let line = Line::EffectEnd(EffectLine { who: who.clone(), effect: name.into(), args: vec![], tags: silent() });
                        out.push(((cond_order(c), speed(w)), w, None, line, INF_RESIDUAL_END));
                    }
                }
                if let Some(v) = vol(conds::YAWN) {
                    let slept = rows[i..].iter().any(|r| matches!(r, Row::Status { p, by: Fx::Cond(c), .. } if *p == w && *c == conds::YAWN));
                    if v.duration == 1 && !slept {
                        let line = Line::EffectEnd(EffectLine { who: who.clone(), effect: "move: Yawn".into(), args: vec![], tags: silent() });
                        out.push(((cond_order(conds::YAWN), speed(w)), w, None, line, INF_RESIDUAL_END));
                    }
                }
                // a source that has left: the volatile goes without a row
                for c in [conds::PARTIALLYTRAPPED] {
                    let ended = rows[..].iter().any(|r| matches!(r, Row::VolatileEnd { p, c: x, .. } if *p == w && *x == c))
                        || rows[i..].iter().any(|r| matches!(r, Row::Hp { p, cause: Fx::Cond(x), .. } if *p == w && *x == c));
                    if ended || !self.has_vol_now(rows, i, w, c) {
                        continue;
                    }
                    let started = rows[..i].iter().rev().find_map(|r| match *r {
                        Row::Volatile { p, c: x, detail, of, .. } if p == w && x == c => Some((detail, of)),
                        _ => None,
                    });
                    let (mv, src) = match started {
                        Some((d, of)) => (if let Detail::Move(m) = d { m } else { MoveId(0) }, of),
                        None => match vol(c) {
                            Some(v) if (v.source as usize) < SIDES * TEAM => (v.mv, Some(((v.source as usize / TEAM) as u8, (v.source as usize % TEAM) as u8))),
                            Some(v) => (v.mv, None),
                            None => continue,
                        },
                    };
                    let Some(src) = src else { continue };
                    // a source that came in this turn has no active turns: the trap ends whatever it does next
                    let fresh = rows.iter().any(|r| matches!(r, Row::Enter { p, .. } if *p == src));
                    let src = if fresh { None } else { Some(src) };
                    let mut t = Tags::none();
                    t.push(Tag::flag(TagKind::PartiallyTrapped));
                    let effect = move_name(mv).to_string();
                    t.push(Tag::flag(TagKind::Silent));
                    let line = Line::EffectEnd(EffectLine { who: who.clone(), effect, args: vec![], tags: t });
                    out.push(((cond_order(c), speed(w)), w, src, line, INF_TRAP_SOURCE));
                }
            }
        }
        out
    }

    /// The last Pokémon the move of `user` before row `i` aimed at (Showdown's move target after
    /// getMoveTargets): for a spread move the last foe standing by position when it started, else the last
    /// one a row of the move names.
    fn last_target(&self, rows: &[Row], i: usize, user: Who) -> Option<Who> {
        let start = (0..i).rev().find(|&j| matches!(rows[j], Row::Move { p, .. } if p == user))?;
        let Row::Move { mv, .. } = rows[start] else { return None };
        let named = |w: Who| rows[start + 1..i].iter().any(|r| match *r {
            Row::Hp { p, cause: Fx::Move(m), .. } => m == mv && p == w,
            Row::Result { p: Some(p), .. } | Row::Miss { p, .. } => p == w,
            _ => false,
        });
        if matches!(mv.data().target, Target::AllAdjacent | Target::AllAdjacentFoes) {
            let foe = 1 - user.0 as usize;
            let last = (0..MAX_ACTIVE).rev().find_map(|x| {
                let k = self.tr.at[foe][x]?;
                let w = (foe as u8, k);
                let standing = self.tr.active[foe][k as usize] && self.tr.hp[foe][k as usize] > 0;
                (standing || named(w)).then_some(w)
            });
            if last.is_some() {
                return last;
            }
        }
        rows[start + 1..i].iter().rev().find_map(|r| match *r {
            Row::Hp { p, cause: Fx::Move(m), .. } if m == mv && p != user => Some(p),
            Row::Result { p: Some(p), .. } | Row::Miss { p, .. } if p != user => Some(p),
            _ => None,
        })
    }

    /// The move Leppa Berry restores: the first with no PP left, else the first with PP used, at row `i`
    /// (the PP of the State before the step less the moves used since).
    fn leppa_move(&self, rows: &[Row], i: usize, p: Who) -> MoveId {
        let Some(b) = self.prev.as_ref() else { return MoveId(0) };
        let slots = b.sides[p.0 as usize].mons[p.1 as usize].moves();
        let pp = |id: MoveId, pp: u8| {
            let used = rows[..i].iter().filter(|r| matches!(r, Row::Move { p: q, mv, called_by: Fx::None, .. } if *q == p && *mv == id)).count();
            pp as i32 - used as i32
        };
        slots
            .iter()
            .find(|ms| pp(ms.id, ms.pp) <= 0)
            .or_else(|| slots.iter().find(|ms| pp(ms.id, ms.pp) < ms.max_pp as i32))
            .map_or(MoveId(0), |ms| ms.id)
    }

    /// The abilities that act on the way out with no row: Natural Cure, and Regenerator (the State after shows
    /// the HP).
    fn regenerate(&mut self, rows: &[Row], i: usize, p: Who, after: &State, out: &mut Vec<Line>) {
        let (side, slot) = (p.0 as usize, p.1 as usize);
        // Natural Cure cures on the way out, with no row
        let st = self.tr.status[side][slot];
        if self.ability_now(rows, i, p) == abilities::NATURALCURE && self.tr.hp[side][slot] > 0 && st != Status::None {
            self.tr.status[side][slot] = Status::None;
            let mut tags = Tags::none();
            tags.push(Tag::spaced(TagKind::From, "ability: Natural Cure"));
            tags.push(Tag::flag(TagKind::Silent));
            let line = Line::CureStatus { who: self.ident(p), status: st, tags };
            self.infer(INF_NATURAL_CURE, line, out);
        }
        let healed = after.sides[side].mons[slot].hp;
        let back = rows[i + 1..].iter().any(|r| matches!(r, Row::Enter { p: q, .. } if *q == p));
        if self.ability_now(rows, i, p) == abilities::REGENERATOR && self.tr.hp[side][slot] > 0 && healed > self.tr.hp[side][slot] && !back {
            self.tr.hp[side][slot] = healed;
            let mut tags = Tags::none();
            tags.push(Tag::spaced(TagKind::From, "ability: Regenerator"));
            tags.push(Tag::flag(TagKind::Silent));
            let line = Line::Heal(HpLine { who: self.ident(p), hp: self.hp_of(p), tags });
            self.infer(INF_REGENERATOR, line, out);
        }
    }

    /// Writes the derived lines due after row `i`.
    fn flush(&mut self, i: usize, out: &mut Vec<Line>) {
        let mut k = 0;
        while k < self.pending.len() {
            if self.pending[k].0 == i {
                let (_, line, rule) = self.pending.remove(k);
                match rule {
                    Some(rule) => self.infer(rule, line, out),
                    None => out.push(line),
                }
            } else {
                k += 1;
            }
        }
    }

    /// The move hits more than one Pokémon (Showdown's spreadHit): a spread move with two or more targets
    /// standing.
    fn spread_hit(&self, p: Who, mv: MoveId) -> bool {
        let side = p.0 as usize;
        let n = |s: usize| (0..MAX_ACTIVE).filter(|&x| self.tr.at[s][x].map_or(false, |k| self.tr.active[s][k as usize])).count();
        match mv.data().target {
            Target::AllAdjacentFoes => n(1 - side) > 1,
            Target::AllAdjacent => n(1 - side) + n(side) - 1 > 1,
            Target::Allies => n(side) > 1,
            _ => false,
        }
    }

    /// The boosts of `w` before row `i`: the State before the step and the boost rows since.
    fn boosts_at(&self, rows: &[Row], i: usize, w: Who) -> [i8; 7] {
        let before = self.prev.as_ref().expect("start first");
        let mut b = before.sides[w.0 as usize].mons[w.1 as usize].boosts;
        for r in &rows[..i] {
            match *r {
                Row::Enter { p, .. } if p == w => b = [0; 7],
                Row::Boost { p, by_stat, .. } if p == w => {
                    for k in 0..7 {
                        b[k] = (b[k] + by_stat[k]).clamp(-6, 6);
                    }
                }
                Row::BoostReset { what: Reset::Field, .. } => b = [0; 7],
                Row::BoostReset { p: Some(p), what: Reset::All, .. } if p == w => b = [0; 7],
                Row::BoostReset { p: Some(p), what: Reset::Negative, .. } if p == w => {
                    for x in b.iter_mut() {
                        *x = (*x).max(0);
                    }
                }
                _ => {}
            }
        }
        b
    }

    /// Shell Side Arm is physical against `t` (its onModifyMove: the boosted stats, no modifiers); `None` for a
    /// tie, which Showdown breaks at random.
    fn ssa_physical(&self, rows: &[Row], i: usize, p: Who, t: Who, after: &State) -> Option<bool> {
        let (bu, bt) = (self.boosts_at(rows, i, p), self.boosts_at(rows, i, t));
        // stats of the form each stands in now (a stance or Mega changes them)
        let st = |w: Who, b: &[i8; 7], k: usize| -> u64 {
            let m = &after.sides[w.0 as usize].mons[w.1 as usize];
            let raw = if m.transformed {
                m.stats[k]
            } else {
                let d = self.tr.species[w.0 as usize][w.1 as usize].data();
                let stat = [Stat::Atk, Stat::Def, Stat::Spa, Stat::Spd, Stat::Spe][k];
                cg_engine::sim::calc::stat_from_points(d.base_stats[k + 1], m.evs[k + 1], stat, m.nature)
            };
            cg_engine::sim::calc::apply_stage(raw as u32, b[k]) as u64
        };
        let lvl = 2 * after.sides[p.0 as usize].mons[p.1 as usize].level as u64 / 5 + 2;
        let physical = lvl * 90 * st(p, &bu, 0) / st(t, &bt, 1).max(1) / 50;
        let special = lvl * 90 * st(p, &bu, 2) / st(t, &bt, 3).max(1) / 50;
        if physical == special {
            None
        } else {
            Some(physical > special)
        }
    }

    /// Charge ends silently after the holder's Electric move (its onAfterMove): the line goes after the move's
    /// own lines.
    fn charge_end(&mut self, rows: &[Row], i: usize, p: Who, mv: MoveId, end: usize) {
        if mv == moves::CHARGE || self.charge_type(rows, i, p, mv) != Type::Electric || !self.has_vol_now(rows, i, p, conds::CHARGE) {
            return;
        }
        // a move bounced back by Magic Bounce runs inside this one
        let mut end = end;
        while matches!(rows.get(end), Some(Row::Move { called_by: Fx::Ability(a), .. }) if *a == abilities::MAGICBOUNCE) {
            end = move_end(rows, end, self.res_at);
        }
        // a holder that fainted in its move runs no onAfterMove
        if rows[i + 1..end].iter().any(|r| matches!(r, Row::Faint { p: q } if *q == p)) {
            return;
        }
        let mut t = Tags::none();
        t.push(Tag::flag(TagKind::Silent));
        let who = self.ident(p);
        let line = Line::EffectEnd(EffectLine { who, effect: "Charge".into(), args: vec![], tags: t });
        self.pending.push((end - 1, line, Some(INF_CHARGE)));
    }

    /// Syrup Bomb and Attract end silently at an update once their source is no longer active.
    fn syrup_ends(&mut self, rows: &[Row], i: usize, out: &mut Vec<Line>) {
        let Some(before) = self.prev else { return };
        // the update runs over the active Pokémon fastest first
        let mut order: Vec<(usize, usize)> = (0..SIDES).flat_map(|s| (0..MAX_ACTIVE).map(move |x| (s, x))).collect();
        order.sort_by_key(|&(s, x)| std::cmp::Reverse(self.tr.at[s][x].map_or(0, |k| before.sides[s].mons[k as usize].speed)));
        for (side, pos) in order {
            let Some(k) = self.tr.at[side][pos] else { continue };
            let w = (side as u8, k);
            if !self.tr.active[side][k as usize] || self.tr.hp[side][k as usize] == 0 {
                continue;
            }
            for (c, name) in [(conds::ATTRACT, "Attract"), (conds::SYRUPBOMB, "Syrup Bomb")] {
                if self.syrup_gone.contains(&(w, c)) || !self.has_vol_now(rows, i + 1, w, c) {
                    continue;
                }
                let from_rows = rows[..=i].iter().rev().find_map(|r| match *r {
                    Row::Volatile { p, c: x, of, .. } if p == w && x == c => Some(of),
                    _ => None,
                });
                let src = match from_rows {
                    Some(of) => of,
                    None => before.sides[side]
                        .pos_of_slot(k as usize)
                        .and_then(|x| before.sides[side].pos[x].vol(c))
                        .filter(|v| (v.source as usize) < SIDES * TEAM)
                        .map(|v| ((v.source as usize / TEAM) as u8, (v.source as usize % TEAM) as u8)),
                };
                let Some(src) = src else { continue };
                let (ss, sk) = (src.0 as usize, src.1 as usize);
                if self.tr.active[ss][sk] && self.tr.hp[ss][sk] > 0 {
                    continue;
                }
                self.syrup_gone.push((w, c));
                let mut t = Tags::none();
                t.push(Tag::flag(TagKind::Silent));
                let line = Line::EffectEnd(EffectLine { who: self.ident(w), effect: name.into(), args: vec![], tags: t });
                self.infer(INF_SOURCE_GONE, line, out);
            }
        }
    }

    /// A move that does not happen (a confusion hit, a `cant`) ends a Charge when it was Electric: seen as a
    /// Charge gone at the step's end with no other way out.
    fn charge_abort(&mut self, rows: &[Row], i: usize, p: Who, after: &State, out: &mut Vec<Line>) {
        if !self.has_vol_now(rows, i + 1, p, conds::CHARGE) {
            return;
        }
        let later = rows[i + 1..].iter().any(|r| match *r {
            Row::Move { p: q, .. } | Row::Withdraw { p: q, .. } | Row::Faint { p: q } => q == p,
            Row::VolatileEnd { p: q, c, .. } | Row::Volatile { p: q, c, .. } => q == p && c == conds::CHARGE,
            _ => false,
        });
        let side = &after.sides[p.0 as usize];
        let kept = side.pos_of_slot(p.1 as usize).map_or(true, |x| side.pos[x].has_vol(conds::CHARGE));
        if later || kept {
            return;
        }
        let mut t = Tags::none();
        t.push(Tag::flag(TagKind::Silent));
        let line = Line::EffectEnd(EffectLine { who: self.ident(p), effect: "Charge".into(), args: vec![], tags: t });
        self.infer(INF_CHARGE, line, out);
    }

    /// `p` has volatile `c` before row `i`: from the State before the step and the rows since.
    fn has_vol_now(&self, rows: &[Row], i: usize, p: Who, c: Cond) -> bool {
        let before = self.prev.as_ref().expect("start first");
        let side = p.0 as usize;
        let mut on = before.sides[side].pos_of_slot(p.1 as usize).map_or(false, |x| before.sides[side].pos[x].has_vol(c));
        for (j, r) in rows[..i].iter().enumerate() {
            match *r {
                Row::Enter { p: q, .. } | Row::Withdraw { p: q, .. } if q == p => on = false,
                Row::Volatile { p: q, c: x, .. } if q == p && x == c => on = true,
                Row::VolatileEnd { p: q, c: x, .. } if q == p && x == c => on = false,
                Row::Move { p: q, mv, .. } if q == p && c == conds::CHARGE && mv != moves::CHARGE && self.charge_type(rows, j, p, mv) == Type::Electric => on = false,
                _ => {}
            }
        }
        on
    }

    /// The type of `p`'s move `mv` at row `i` as Charge's end reads it: Electrify on the user, then the user's
    /// Normalize or Galvanize.
    fn charge_type(&self, rows: &[Row], i: usize, p: Who, mv: MoveId) -> Type {
        // Electrify's row is a one-turn row of the Pokémon (its volatile shows no start)
        let electrified = rows[..i].iter().any(|r| matches!(*r, Row::Once { p: Some(q), fx: Fx::Cond(c), .. } if q == p && c == conds::ELECTRIFY));
        if electrified || self.has_vol_now(rows, i, p, conds::ELECTRIFY) {
            return Type::Electric;
        }
        const NO_NORMALIZE: [&str; 9] = ["hiddenpower", "judgment", "multiattack", "naturalgift", "revelationdance", "struggle", "technoblast", "terrainpulse", "weatherball"];
        const NO_ATE: [&str; 7] = ["judgment", "multiattack", "naturalgift", "revelationdance", "technoblast", "terrainpulse", "weatherball"];
        let ty = mv.data().ty;
        let ab = self.ability_now(rows, i, p);
        if ab == abilities::NORMALIZE && !NO_NORMALIZE.contains(&mv.id()) {
            return Type::Normal;
        }
        if ab == abilities::GALVANIZE && ty == Type::Normal && !NO_ATE.contains(&mv.id()) {
            return Type::Electric;
        }
        ty
    }

    /// The move of row `i` is a locked move's (Outrage, a charging move's second turn, Uproar): the lock was
    /// on at the start of the step and this is the user's first move row of the step.
    fn locked(&self, p: Who, mv: MoveId, rows: &[Row], i: usize) -> bool {
        let Some(before) = &self.prev else { return false };
        let pk = (p.0 as usize, p.1 as usize);
        if before.sides[pk.0].pos_of_slot(pk.1).is_none() {
            return false;
        }
        let first = !rows[..i].iter().any(|r| matches!(r, Row::Move { p: q, .. } if *q == p));
        first && before.locked_move(pk) == Some(mv)
    }

    /// `p` chose a move aimed at a position of its own side where nothing stands now, or where it stands
    /// itself (Showdown's getTarget gives no target).
    fn aimed_at_nobody(&self, p: Who, mv: MoveId) -> bool {
        let Some(before) = &self.prev else { return false };
        let side = p.0 as usize;
        let Some(pos) = before.sides[side].pos_of_slot(p.1 as usize) else { return false };
        let Some(cs) = self.choices[side] else { return false };
        // only the chosen move goes at the chosen location (not one Encore, Magic Bounce or the like put in)
        let chosen = |index: u8| before.sides[side].mons[p.1 as usize].moves().get(index as usize).map_or(false, |m| m.id == mv);
        match cs[pos] {
            PosChoice::Move { target, index, .. } if target < 0 && chosen(index) => {
                let tpos = (-target - 1) as usize;
                let at_self = matches!(mv.data().target, Target::AdjacentAlly | Target::Any | Target::Normal);
                if at_self && self.tr.pos_of(p) == Some(tpos as u8) {
                    return true;
                }
                match self.tr.at[side].get(tpos).copied().flatten() {
                    Some(k) => !self.tr.active[side][k as usize],
                    None => true,
                }
            }
            _ => false,
        }
    }

    /// The tags of an HP line.
    fn hp_tags(&self, rows: &[Row], i: usize, p: Who, heal: bool, cause: Fx, of: Option<Who>) -> Tags {
        let mut tags = Tags::none();
        match cause {
            Fx::Move(m) if m == moves::REST && heal => tags.push(Tag::flag(TagKind::Silent)),
            Fx::Move(_) | Fx::HpFull => {}
            Fx::None => {
                // the damage of a permanent form change (Disguise): [from] the new form
                if let Some(Row::Form { p: q, form, .. }) = i.checked_sub(1).map(|j| &rows[j]) {
                    if *q == p {
                        tags.push(Tag::spaced(TagKind::From, &format!("pokemon: {}", species_name(*form))));
                    }
                }
            }
            Fx::Cond(c) if c == conds::PARTIALLYTRAPPED => {
                if let Some(m) = self.trap_move(rows, i, p) {
                    tags.push(Tag::spaced(TagKind::From, &format!("move: {}", move_name(m))));
                }
                tags.push(Tag::flag(TagKind::PartiallyTrapped));
            }
            Fx::Cond(c) if c == conds::LEECHSEED && heal => tags.push(Tag::flag(TagKind::Silent)),
            Fx::Cond(c) if c == conds::WISH => {
                tags.push(Tag::spaced(TagKind::From, "move: Wish"));
                if let Some(w) = self.slot_source(p, conds::WISH) {
                    tags.push(Tag::spaced(TagKind::Wisher, self.real_name(w)));
                }
            }
            Fx::Cond(c) if c == conds::HEALINGWISH => tags.push(Tag::spaced(TagKind::From, "move: Healing Wish")),
            Fx::Ability(_) | Fx::Item(_) | Fx::Drain(_) => {
                tags.push(Tag::spaced(TagKind::From, &fx_from(cause).unwrap()));
                // Shell Bell names the last of the move's targets
                let of = if cause == Fx::Item(items::SHELLBELL) { self.last_target(rows, i, p).or(of) } else { of };
                // an ability's damage to its own holder (Solar Power, Dry Skin) names the holder
                let of = if matches!(cause, Fx::Ability(_)) && !heal && of.is_none() { Some(p) } else { of };
                if let Some(o) = of {
                    tags.push(self.of_tag(o));
                }
                if cause == Fx::Ability(abilities::REGENERATOR) {
                    tags.push(Tag::flag(TagKind::Silent));
                }
            }
            Fx::Cond(c) => {
                let name = if is_weather(c) { weather_name(c).to_string() } else { cond_plain(c) };
                tags.push(Tag::spaced(TagKind::From, &name));
                if let Some(o) = of {
                    tags.push(self.of_tag(o));
                }
            }
            Fx::Cost(m) => {
                if COST_NAMED.contains(&m.id()) {
                    tags.push(Tag::spaced(TagKind::From, m.id()));
                }
            }
            other => {
                if let Some(f) = fx_from(other) {
                    tags.push(Tag::spaced(TagKind::From, &f));
                }
            }
        }
        tags
    }

    /// The move that trapped `p`: its start row in this step, or its volatile in the State before.
    fn trap_move(&self, rows: &[Row], i: usize, p: Who) -> Option<MoveId> {
        let from_rows = rows[..i].iter().rev().find_map(|r| match *r {
            Row::Volatile { p: q, c, detail: Detail::Move(m), .. } if q == p && c == conds::PARTIALLYTRAPPED => Some(m),
            _ => None,
        });
        from_rows.or_else(|| {
            let b = self.prev.as_ref()?;
            let pos = b.sides[p.0 as usize].pos_of_slot(p.1 as usize)?;
            b.sides[p.0 as usize].pos[pos].vol(conds::PARTIALLYTRAPPED).map(|v| v.mv)
        })
    }

    /// Who set slot condition `c` (Wish) at the position `p` stands at.
    fn slot_source(&self, p: Who, c: Cond) -> Option<Who> {
        let b = self.prev.as_ref()?;
        let side = p.0 as usize;
        let pos = self.tr.pos_of(p)? as usize;
        let sc = b.sides[side].pos[pos].slot_conds.iter().take(b.sides[side].pos[pos].nslot_conds as usize).find(|x| x.id == c)?;
        let src = sc.source as usize;
        if src >= SIDES * TEAM {
            return None;
        }
        Some(((src / TEAM) as u8, (src % TEAM) as u8))
    }

    /// An ability row: a boost's announcement, an immunity's cause, `-activate` or `-ability`, or nothing
    /// when the next row's line names the ability itself.
    fn ability_row(&mut self, rows: &[Row], i: usize, p: Who, ab: AbilityId, of: Option<Who>, after: &State, out: &mut Vec<Line>) {
        let who = self.ident(p);
        if ab == abilities::SLOWSTART {
            self.slow[p.0 as usize][p.1 as usize] = true;
            out.push(Line::EffectStart(EffectLine { who, effect: "ability: Slow Start".into(), args: vec![], tags: Tags::none() }));
            return;
        }
        let next = rows.get(i + 1);
        match next {
            // boost() announces an ability that boosts its own holder
            Some(Row::Boost { by: Fx::Ability(a), .. }) if *a == ab && ab == abilities::ANGERPOINT => return,
            Some(Row::Boost { p: q, by: Fx::Ability(a), .. }) | Some(Row::BoostLimit { p: q, by: Fx::Ability(a), .. }) if *a == ab && *q == p => {
                out.push(Line::Ability(EffectLine { who, effect: ability_name(ab).to_string(), args: vec!["boost".into()], tags: Tags::none() }));
                return;
            }
            Some(Row::Result { how: How::Immune, p: Some(q) }) if *q == p => {
                let mut tags = Tags::none();
                tags.push(Tag::spaced(TagKind::From, &format!("ability: {}", ability_name(ab))));
                // Own Tempo names confusion against a confusing move
                let mv = rows[..i].iter().rev().find_map(|r| if let Row::Move { mv, .. } = r { Some(*mv) } else { None });
                let confusing = mv.map_or(false, |m| m.data().volatile_status == conds::CONFUSION);
                let args = if ab == abilities::OWNTEMPO && confusing { vec!["confusion".to_string()] } else { vec![] };
                out.push(Line::Immune { who, args, tags });
                self.skip.push(i + 1);
                return;
            }
            Some(Row::Transform { p: q, .. }) if *q == p && ab == abilities::IMPOSTER => return,
            Some(Row::BoostReset { by: Fx::Ability(a), .. }) if *a == ab => return,
            Some(Row::Blocked { p: Some(t), by: Fx::Ability(a), .. }) if *a == ab && Some(*t) == of => return,
            Some(Row::AbilityChange { p: t, from, to, .. }) if ab == abilities::MUMMY && *to == ab => {
                let mut tags = Tags::none();
                tags.push(Tag::spaced(TagKind::Ability, ability_name(*from)));
                let src = self.ident(*t).to_string();
                out.push(Line::Activate(EffectLine { who, effect: "ability: Mummy".into(), args: vec![src], tags }));
                self.skip.push(i + 1);
                return;
            }
            _ => {}
        }
        let mut args = vec![];
        if ab == abilities::INTIMIDATE {
            args.push("boost".to_string());
        }
        let mut ties = vec![];
        if let (true, Some(o)) = (ab == abilities::FOREWARN, of) {
            let mon = &after.sides[o.0 as usize].mons[o.1 as usize];
            if let Some(m) = forewarn_move(mon) {
                args.push(move_name(m).to_string());
                ties = mon.moves().iter().map(|ms| ms.id).filter(|&x| x != m && forewarn_power(x) == forewarn_power(m)).collect();
            }
        }
        // Symbiosis names the item it passes
        if let (true, Some(o)) = (ab == abilities::SYMBIOSIS, of) {
            args.push(item_name(passed_item(rows, i, o, after)).to_string());
        }
        let mut tags = Tags::none();
        if let Some(o) = of {
            tags.push(self.of_tag(o));
        }
        if !ties.is_empty() {
            let line = |a: Vec<String>| Line::Activate(EffectLine { who: who.clone(), effect: format!("ability: {}", ability_name(ab)), args: a, tags: tags.clone() });
            let others = ties.iter().map(|&x| line(vec![move_name(x).to_string()])).collect();
            let chosen = line(args.clone());
            self.alts.push(Alt { line: chosen, others, why: ALT_FOREWARN });
        }
        if ACTIVATE_ABILITIES.contains(&ab.id()) {
            out.push(Line::Activate(EffectLine { who: who.clone(), effect: format!("ability: {}", ability_name(ab)), args, tags }));
            if ab == abilities::SUPREMEOVERLORD {
                // its count of fallen allies starts silently
                let n = (0..TEAM).filter(|&k| self.tr.hp[p.0 as usize][k] == 0).count().min(5) as u8;
                self.fallen[p.0 as usize][p.1 as usize] = n;
                let mut t = Tags::none();
                t.push(Tag::flag(TagKind::Silent));
                let line = Line::EffectStart(EffectLine { who, effect: format!("fallen{}", n), args: vec![], tags: t });
                self.infer(INF_FALLEN, line, out);
            } else if ab == abilities::MIMICRY {
                // back to its own types with no terrain (a terrain's type comes as a Types row)
                self.apparent[p.0 as usize][p.1 as usize] = after.sides[p.0 as usize].mons[p.1 as usize].types;
                let mut t = Tags::none();
                t.push(Tag::flag(TagKind::Silent));
                let line = Line::EffectEnd(EffectLine { who, effect: "typechange".into(), args: vec![], tags: t });
                self.infer(INF_MIMICRY, line, out);
            }
        } else {
            out.push(Line::Ability(EffectLine { who, effect: ability_name(ab).to_string(), args, tags }));
        }
    }

    /// Another Pokémon holding ability `ab` (the one Trace or Receiver copied).
    fn holder_of(&self, st: &State, p: Who, ab: AbilityId) -> Option<Who> {
        let foes: Vec<Who> = (0..SIDES)
            .flat_map(|s| (0..TEAM).map(move |k| (s as u8, k as u8)))
            .filter(|w| *w != p)
            .filter(|w| {
                let m = &st.sides[w.0 as usize].mons[w.1 as usize];
                m.ability == ab || m.base_ability == ab
            })
            .collect();
        foes.iter().find(|w| w.0 != p.0 && self.tr.active[w.0 as usize][w.1 as usize]).or(foes.first()).copied()
    }

    /// A position of `side` with nothing standing on it, or with a Pokémon that left or fainted.
    fn free_pos(&self, side: usize) -> Option<u8> {
        (0..MAX_ACTIVE).find(|&p| match self.tr.at[side][p] {
            None => true,
            Some(k) => !self.tr.active[side][k as usize],
        }).map(|p| p as u8)
    }
}

/// The item Symbiosis passed to `o` at row `i`: the item of `o`'s next item row in the step (for an item it
/// gave in a swap, the other side's row of the swap), else the item it holds after the step.
fn passed_item(rows: &[Row], i: usize, o: Who, after: &State) -> ItemId {
    // the item `o` used up, whose own later rows (a resist Berry's weakening) still name it
    let used = rows[..i].iter().rev().find_map(|r| match *r {
        Row::Item { p, item, what: ItemWhat::Used, .. } if p == o => Some(item),
        _ => None,
    });
    for j in i + 1..rows.len() {
        match rows[j] {
            Row::Item { item, .. } if Some(item) == used => {}
            Row::Item { p, item, what, .. } if p == o && what != ItemWhat::Received => return item,
            Row::Item { p, what: ItemWhat::Received, .. } if p == o => {
                let other = [j.wrapping_sub(1), j + 1].into_iter().filter_map(|k| rows.get(k)).find_map(|r| match *r {
                    Row::Item { p: q, item, what: ItemWhat::Received, .. } if q != o => Some(item),
                    _ => None,
                });
                if let Some(x) = other {
                    return x;
                }
            }
            _ => {}
        }
    }
    after.sides[o.0 as usize].mons[o.1 as usize].item
}

/// Forewarn's move of a foe: its first move of the highest warning power (Forewarn's rule).
fn forewarn_move(m: &cg_engine::sim::state::Mon) -> Option<MoveId> {
    let mut best: Option<(i32, MoveId)> = None;
    for ms in m.moves() {
        let bp = forewarn_power(ms.id);
        if best.map_or(true, |(b, _)| bp > b) {
            best = Some((bp, ms.id));
        }
    }
    best.map(|(_, id)| id)
}

/// A move's warning power for Forewarn: one-hit KO moves 150, Counter, Metal Burst and Mirror Coat 120,
/// other damaging moves with no fixed power 80.
pub fn forewarn_power(id: MoveId) -> i32 {
    let d = id.data();
    let mut bp = d.base_power as i32;
    if d.ohko != Ohko::No {
        bp = 150;
    }
    if id == moves::COUNTER || id == moves::METALBURST || id == moves::MIRRORCOAT {
        bp = 120;
    }
    if bp == 1 || (bp == 0 && d.category != Category::Status) {
        bp = 80;
    }
    bp
}

/// The stat an ability names when it stops a stat drop.
fn unboost_stat(a: AbilityId) -> Option<&'static str> {
    match a.id() {
        "bigpecks" => Some("def"),
        "hypercutter" | "innerfocus" | "oblivious" | "owntempo" | "scrappy" => Some("atk"),
        "illuminate" | "keeneye" | "mindseye" => Some("accuracy"),
        _ => None,
    }
}

/// Forms Showdown changes into for good (`detailschange`).
const PERMANENT_FORMS: [&str; 2] = ["mimikyubusted", "palafinhero"];

fn type_name(t: Type) -> String {
    let id = t.id();
    let mut c = id.chars();
    match c.next() {
        Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
        None => String::new(),
    }
}

fn is_trap_move(m: MoveId) -> bool {
    m.data().volatile_status == conds::PARTIALLYTRAPPED || m.data().secondaries.iter().any(|s| s.volatile_status == conds::PARTIALLYTRAPPED)
}

/// Moves whose type change line names the move.
const TYPE_MOVES_NAMED: [&str; 5] = ["burnup", "doubleshock", "reflecttype", "trickortreat", "forestscurse"];

/// Moves whose HP cost names the move by its id.
const COST_NAMED: [&str; 3] = ["steelbeam", "mindblown", "chloroblast"];

const PROTECTS: [&str; 7] = ["protect", "kingsshield", "spikyshield", "banefulbunker", "burningbulwark", "silktrap", "obstruct"];

const RESIST_BERRIES: [&str; 18] = [
    "occaberry", "passhoberry", "wacanberry", "rindoberry", "yacheberry", "chopleberry", "kebiaberry", "shucaberry", "cobaberry",
    "payapaberry", "tangaberry", "chartiberry", "kasibberry", "habanberry", "colburberry", "babiriberry", "chilanberry", "roseliberry",
];

/// Abilities Showdown announces with `-activate` rather than `-ability`.
const ACTIVATE_ABILITIES: [&str; 24] = [
    "disguise", "forewarn", "toxicdebris", "quickdraw", "telepathy", "emergencyexit", "mummy", "supremeoverlord", "commander",
    "megasol", "battlebond", "lightningrod", "symbiosis", "zerotohero", "stickyhold", "healer", "stormdrain", "screencleaner",
    "roughskin", "hydration", "mimicry", "synchronize", "guarddog", "shedskin",
];

fn protect_name(c: Cond) -> String {
    if PROTECTS.contains(&c.id()) {
        "move: Protect".to_string()
    } else {
        format!("move: {}", cond_plain(c))
    }
}

/// The text of a `-singleturn` line for a condition.
fn singleturn_text(c: Cond) -> String {
    match c.id() {
        "protect" | "kingsshield" | "obstruct" | "silktrap" => "Protect".to_string(),
        "banefulbunker" | "burningbulwark" | "spikyshield" => "move: Protect".to_string(),
        "helpinghand" | "wideguard" | "quickguard" | "craftyshield" | "matblock" | "snatch" | "powder" | "maxguard" => cond_plain(c),
        _ => cond_fullname(c),
    }
}

/// The text of a volatile's `-start` line: the effect and its arguments.
fn vol_start_text(c: Cond, detail: Detail) -> (String, Vec<String>) {
    let mut args = vec![];
    match detail {
        Detail::Move(m) => args.push(move_name(m).to_string()),
        Detail::Type(t) => args.push(type_name(t)),
        _ => {}
    }
    let named = [conds::TAUNT, conds::YAWN, conds::DRAGONCHEER, conds::HEALBLOCK, conds::LEECHSEED, conds::IMPRISON, conds::FOCUSENERGY];
    let effect = if c == conds::CONFUSION {
        "confusion".to_string()
    } else if c == conds::PERISHSONG {
        if let Detail::Num(n) = detail {
            format!("perish{}", n)
        } else {
            "perish3".to_string()
        }
    } else if c == conds::STOCKPILE {
        if let Detail::Num(n) = detail {
            format!("stockpile{}", n)
        } else {
            "stockpile".to_string()
        }
    } else if named.contains(&c) || AbilityId::from_id(c.id()).is_some() && MoveId::from_id(c.id()).is_none() {
        cond_fullname(c)
    } else {
        cond_plain(c)
    };
    if c != conds::DISABLE {
        args.clear();
    }
    (effect, args)
}

/// The text of a volatile's `-end` line.
fn vol_end_text(c: Cond) -> String {
    let named = [conds::TAUNT, conds::YAWN, conds::HEALBLOCK, conds::LEECHSEED, conds::IMPRISON];
    if c == conds::CONFUSION {
        "confusion".to_string()
    } else if named.contains(&c) {
        cond_fullname(c)
    } else {
        cond_plain(c)
    }
}

/// The text of a side condition's line.
/// The effect a field condition's end names: Misty Terrain plainly.
fn field_text(c: Cond) -> String {
    if c == conds::MISTYTERRAIN {
        cond_plain(c)
    } else {
        cond_fullname(c)
    }
}

fn side_text(c: Cond) -> String {
    let plain = [conds::REFLECT, conds::SAFEGUARD, conds::SPIKES];
    if plain.contains(&c) {
        cond_plain(c)
    } else {
        cond_fullname(c)
    }
}

/// For every `Enter` row, the position it fills, found backwards from the State after the step (positions
/// change in a step only by entries and swaps). `None` where that cannot tell (the Pokémon left again). The
/// second list marks the positions taken from the rule for a Pokémon dragged out later in the step.
fn enter_positions(rows: &[Row], after: &State) -> (Vec<Option<u8>>, Vec<bool>) {
    const REPLACED: u8 = NO_SLOT - 1;
    let mut out = vec![None; rows.len()];
    let mut inferred = vec![false; rows.len()];
    let mut map: [[u8; MAX_ACTIVE]; SIDES] = [after.sides[0].active, after.sides[1].active];
    for i in (0..rows.len()).rev() {
        match rows[i] {
            Row::Swap { p, .. } => map[p.0 as usize].swap(0, 1),
            Row::Enter { p, forced } => {
                // a Pokémon dragged out later in the step entered where the one dragged in did
                let side = p.0 as usize;
                let seen = (0..MAX_ACTIVE).find(|&x| map[side][x] == p.1);
                let at = seen.or_else(|| (0..MAX_ACTIVE).find(|&x| map[side][x] == REPLACED));
                if let Some(x) = at {
                    out[i] = Some(x as u8);
                    inferred[i] = seen.is_none();
                    map[side][x] = if forced { REPLACED } else { NO_SLOT };
                }
            }
            _ => {}
        }
    }
    (out, inferred)
}

/// The end (exclusive) of the action that the move row `i` starts: the next row of another action, or the
/// residual.
fn move_end(rows: &[Row], i: usize, res_at: Option<usize>) -> usize {
    let Row::Move { p, .. } = rows[i] else { return i + 1 };
    let stop = res_at.filter(|&r| r > i).unwrap_or(rows.len());
    (i + 1..stop)
        .find(|&j| match rows[j] {
            Row::Move { p: q, called_by, .. } => q != p || called_by == Fx::None,
            Row::Cant { .. } | Row::Turn(_) | Row::End { .. } | Row::Withdraw { .. } | Row::Enter { .. } => true,
            // the next mover's checks before its move (confusion, attraction) and its Stance Change
            Row::VolatileActed { p: q, c, .. } => q != p && (c == conds::CONFUSION || c == conds::ATTRACT),
            // the next mover snapping out of confusion
            Row::VolatileEnd { p: q, c, .. } if q != p && c == conds::CONFUSION => {
                matches!(rows.get(j + 1), Some(Row::Move { p: u, .. } | Row::Cant { p: u, .. }) if *u == q)
            }
            Row::Form { p: q, form, .. } => q != p && form.id().starts_with("aegislash"),
            _ => false,
        })
        .unwrap_or(stop)
}

/// A Quick Claw or Quick Draw activation.
fn is_quick(r: &Row) -> bool {
    match *r {
        Row::Item { item, what: ItemWhat::Activated, .. } => item.id() == "quickclaw",
        Row::Ability { ab, .. } => ab.id() == "quickdraw",
        _ => false,
    }
}

/// A move aimed at the field or a side rather than at Pokémon.
fn is_field_target(mv: MoveId) -> bool {
    matches!(mv.data().target, Target::All | Target::AllySide | Target::FoeSide | Target::AllyTeam)
}

/// The order a boost row's stats are written in: the effect's boost table (Commander's is atk, spa, spe, def,
/// spd; Opportunist copies the table of the raise it follows).
fn boost_order_of(rows: &[Row], i: usize, by: Fx) -> [usize; 7] {
    let mut by = by;
    if by == Fx::Ability(abilities::OPPORTUNIST) {
        if let Some(Row::Boost { by: b, .. }) = rows[..i].iter().rev().find(|r| matches!(r, Row::Boost { by: b, .. } if *b != by)) {
            by = *b;
        }
    }
    if by == Fx::Cond(conds::COMMANDED) {
        [0, 2, 4, 1, 3, 5, 6]
    } else {
        [0, 1, 2, 3, 4, 5, 6]
    }
}

/// The rows with a move's drops put before its raises where Showdown lists the drops first (Shell Smash,
/// Curse): the engine groups a move's stage changes by amount, raises first.
fn boost_order(rows: &[Row]) -> Vec<Row> {
    let mut v = rows.to_vec();
    for j in 1..v.len() {
        if let (Row::Boost { p: a, by_stat: x, by: f }, Row::Boost { p: b, by_stat: y, by: g }) = (v[j - 1], v[j]) {
            let drops_first = matches!(f, Fx::Move(m) if m == moves::SHELLSMASH || m == moves::CURSE);
            if a == b && f == g && drops_first && x.iter().all(|&d| d >= 0) && y.iter().all(|&d| d <= 0) {
                v.swap(j - 1, j);
            }
        }
    }
    v
}

/// The residual order of a condition's handler (no order sorts last).
fn cond_order(c: Cond) -> f64 {
    let n = c.data().nums;
    ["onResidualOrder", "onSideResidualOrder", "onFieldResidualOrder"]
        .iter()
        .find_map(|k| n.iter().find(|(x, _)| x == k).map(|x| x.1 as f64))
        .unwrap_or(4294967296.0)
}

/// The Pokémon a row is about, when it names one.
fn row_subject(r: &Row) -> Option<Who> {
    match *r {
        Row::Hp { p, .. } | Row::Status { p, .. } | Row::Cure { p, .. } | Row::Boost { p, .. } | Row::Volatile { p, .. } => Some(p),
        Row::VolatileEnd { p, .. } | Row::Item { p, .. } | Row::Ability { p, .. } | Row::Form { p, .. } => Some(p),
        Row::Once { p, .. } => p,
        _ => None,
    }
}

/// The residual order of the handler that wrote a residual row.
fn residual_order(r: &Row) -> f64 {
    let item = |i: ItemId| i.data().nums.iter().find(|(x, _)| *x == "onResidualOrder").map_or(4294967296.0, |x| x.1 as f64);
    let ability = |a: AbilityId| a.data().nums.iter().find(|(x, _)| *x == "onResidualOrder").map_or(4294967296.0, |x| x.1 as f64);
    let fx = |f: Fx| match f {
        Fx::Cond(c) => cond_order(c),
        Fx::Item(i) => item(i),
        Fx::Ability(a) => ability(a),
        Fx::Status(st) => cg_engine::sim::hooks::status_cond(st).map_or(0.0, cond_order),
        _ => 0.0,
    };
    match *r {
        Row::Hp { cause, .. } => fx(cause),
        Row::Form { form, .. } if form.id().starts_with("morpeko") => ability(abilities::HUNGERSWITCH),
        Row::Status { by, .. } | Row::Cure { by, .. } | Row::Boost { by, .. } | Row::Form { by, .. } | Row::Item { by, .. } => fx(by),
        Row::Volatile { c, .. } | Row::VolatileEnd { c, .. } => cond_order(c),
        Row::Side { c, .. } | Row::Field { c, .. } => cond_order(c),
        Row::Weather { .. } => 1.0,
        Row::Ability { ab, .. } => ability(ab),
        Row::Once { fx: Fx::Cond(c), .. } => cond_order(c),
        Row::Once { fx: Fx::Ability(a), .. } => ability(a),
        _ => 0.0,
    }
}

/// A row only an action (a move, a switch, a Mega Evolution) writes, never the residual.
fn is_action(r: &Row) -> bool {
    matches!(
        r,
        Row::Move { .. }
            | Row::Cant { .. }
            | Row::Prepare { .. }
            | Row::Miss { .. }
            | Row::Result { .. }
            | Row::Crit { .. }
            | Row::Hits { .. }
            | Row::Protect { .. }
            | Row::VolatileActed { .. }
            | Row::BoostReset { .. }
            | Row::Transform { .. }
            | Row::Swap { .. }
            | Row::Enter { .. }
            | Row::Withdraw { .. }
            | Row::MegaStone { .. }
            | Row::Mega { .. }
    )
}

/// A row only the end-of-turn residual writes.
fn is_residual(rows: &[Row], i: usize) -> bool {
    let r = &rows[i];
    // a room or terrain ended by its own move used again
    if let (Row::Field { c, start: false, .. }, Some(Row::Move { mv, .. })) = (r, i.checked_sub(1).map(|j| &rows[j])) {
        if mv.id() == c.id() {
            return false;
        }
    }
    use conds::*;
    const RES_ITEMS: [&str; 5] = ["leftovers", "blacksludge", "stickybarb", "toxicorb", "flameorb"];
    const RES_ABILITIES: [&str; 15] = [
        "speedboost", "moody", "baddreams", "harvest", "pickup", "cudchew", "hungerswitch", "shedskin", "hydration", "healer",
        "raindish", "dryskin", "solarpower", "icebody", "poisonheal",
    ];
    let res_conds = [LEECHSEED, PARTIALLYTRAPPED, CURSE, AQUARING, INGRAIN, SALTCURE, PERISHSONG, YAWN, SYRUPBOMB, GRASSYTERRAIN, WISH];
    let ends = [TAUNT, ENCORE, DISABLE, HEALBLOCK, MAGNETRISE, THROATCHOP, UPROAR, PARTIALLYTRAPPED, SYRUPBOMB];
    let cause_res = |fx: Fx| match fx {
        Fx::Status(_) => true,
        Fx::Cond(c) => is_weather(c) || res_conds.contains(&c),
        Fx::Item(i) => RES_ITEMS.contains(&i.id()),
        Fx::Ability(a) => RES_ABILITIES.contains(&a.id()),
        Fx::Move(m) => m == moves::WISH || m == moves::FUTURESIGHT || is_trap_move(m) && false,
        _ => false,
    };
    match *r {
        // Future Sight's hit (its start follows the move's own row)
        Row::Once { fx: Fx::Move(m), .. } if m == moves::FUTURESIGHT => !matches!(i.checked_sub(1).map(|j| &rows[j]), Some(Row::Move { mv, .. }) if *mv == m),
        Row::Ability { ab, .. } => RES_ABILITIES.contains(&ab.id()),
        Row::Hp { cause, of, .. } => cause_res(cause) && !(matches!(cause, Fx::Ability(_) | Fx::Item(_)) && of.is_some()),
        Row::Status { by, .. } => matches!(by, Fx::Item(_)) && cause_res(by) || by == Fx::Cond(YAWN),
        Row::Cure { by, .. } => cause_res(by),
        Row::Boost { by, .. } => cause_res(by),
        // a rampage that ends in the residual (the user did not move this step) confuses there
        Row::Volatile { p, c, by: Fx::Cond(x), .. } if c == CONFUSION && x == LOCKEDMOVE => !rows[..i].iter().any(|r| matches!(r, Row::Move { p: q, .. } if *q == p)),
        Row::Volatile { c, .. } => c == PERISHSONG,
        // Mental Herb ends a volatile right after it is used
        Row::VolatileEnd { p, c, by: Fx::None } => {
            ends.contains(&c) && !matches!(i.checked_sub(1).map(|j| &rows[j]), Some(Row::Item { p: q, what: ItemWhat::Used, .. }) if *q == p)
        }
        Row::Side { what: SideWhat::End, by: Fx::None, p: None, .. } => true,
        Row::Field { start: false, by: Fx::None, .. } => {
            // Ice Spinner and Steel Roller clear the terrain after their hit
            let last = rows[..i].iter().rposition(|r| matches!(r, Row::Move { .. }));
            !last.map_or(false, |j| match rows[j] {
                Row::Move { mv, .. } if mv.id() == "icespinner" || mv.id() == "steelroller" => {
                    rows[j + 1..i].iter().any(|r| matches!(r, Row::Hp { cause: Fx::Move(m), .. } if *m == mv))
                }
                _ => false,
            })
        }
        Row::Weather { w, by: Fx::None, .. } => w.is_none(),
        Row::Once { fx: Fx::Cond(c), .. } => c == UPROAR || c == FUTUREMOVE,
        Row::Once { fx: Fx::Ability(a), .. } => a == abilities::SLOWSTART,
        Row::Item { by, .. } => cause_res(by),
        // Hunger Switch turns at the end of the turn
        Row::Form { by, form, .. } => cause_res(by) || form.id().starts_with("morpeko"),
        _ => false,
    }
}

/// Some residual handler after the Perish Song end of `w` resolves faints: Showdown resolves faints after
/// every handler but one whose duration runs out or whose holder has fainted. The handlers still in play
/// after the residual are the ones that did not run out; the Pokémon in `waiting` (their perish faint not
/// yet resolved) keep theirs from the State before the step and the volatiles the step gave them.
fn faints_resolved_after(before: &State, after: &State, rows: &[Row], m: usize, w: Who, waiting: &[Who]) -> bool {
    use cg_engine::sim::residual::{collect, Handler, Holder};
    let side = w.0 as usize;
    let speed = before.sides[side].mons[w.1 as usize].speed;
    let pos = before.sides[side].pos_of_slot(w.1 as usize);
    let perish = collect(before)
        .into_iter()
        .find(|h| matches!(h.holder, Holder::Volatile(s, p, c) if s as usize == side && Some(p as usize) == pos && c == conds::PERISHSONG));
    let perish = perish.unwrap_or(Handler {
        effect: cg_engine::sim::outcome::EffectRef::Cond(conds::PERISHSONG),
        holder: Holder::Weather,
        order: Some(24.0),
        priority: 0.0,
        sub_order: 2.0,
        speed,
        callback: true,
        duration: true,
    });
    let key = |h: &Handler| h.order.map_or(4294967296.0, |o| o as f64);
    let later = |h: &Handler| {
        if key(h) != key(&perish) {
            return key(h) > key(&perish);
        }
        if h.priority != perish.priority {
            return h.priority < perish.priority;
        }
        if h.speed != perish.speed {
            return h.speed < perish.speed;
        }
        h.sub_order > perish.sub_order
    };
    let alive = |s: u8, p: u8| after.sides[s as usize].slot_at(p as usize).map_or(false, |k| after.sides[s as usize].mons[k].hp > 0);
    let survivor = collect(after).iter().any(|h| {
        let holder_ok = match h.holder {
            Holder::Status(s, p) | Holder::Volatile(s, p, _) | Holder::Ability(s, p) | Holder::Item(s, p) | Holder::FieldFor(s, p) => alive(s, p),
            _ => true,
        };
        holder_ok && (h.callback || h.duration) && later(h)
    });
    if survivor {
        return true;
    }
    // ended in the step: by its own row, or a rampage that ended in fatigue
    let ended = |q: Who, c: Cond| {
        rows[..m].iter().any(|r| match *r {
            Row::VolatileEnd { p, c: x, .. } => p == q && x == c,
            Row::Volatile { p, c: x, by: Fx::Cond(b), .. } => p == q && c == conds::LOCKEDMOVE && x == conds::CONFUSION && b == conds::LOCKEDMOVE,
            _ => false,
        })
    };
    for &q in waiting {
        let (side, slot) = (q.0 as usize, q.1 as usize);
        let Some(pos) = before.sides[side].pos_of_slot(slot) else { continue };
        let speed = before.sides[side].mons[slot].speed;
        let mine = |h: &Handler| match h.holder {
            Holder::Status(s, p) | Holder::Ability(s, p) | Holder::Item(s, p) | Holder::FieldFor(s, p) => s as usize == side && p as usize == pos,
            _ => false,
        };
        let held = collect(before).iter().any(|h| {
            let ok = match h.holder {
                Holder::Volatile(s, p, c) if s as usize == side && p as usize == pos => {
                    // a duration that runs out ends with no faint check (and no line on a Pokémon at 0 HP)
                    let d = before.sides[side].pos[pos].vol(c).map_or(0, |v| v.duration);
                    c != conds::PERISHSONG && !ended(q, c) && if d > 0 { d != 1 } else { h.callback }
                }
                _ => mine(h),
            };
            ok && (h.callback || h.duration) && later(h)
        });
        // volatiles from the step: a fresh duration does not run out in its first residual
        let fresh = |c: Cond| {
            let d = c.data();
            let num = |k: &str| d.nums.iter().find(|(x, _)| *x == k).map(|x| x.1);
            let h = Handler {
                effect: cg_engine::sim::outcome::EffectRef::Cond(c),
                holder: Holder::Weather,
                order: num("onResidualOrder"),
                priority: num("onResidualPriority").unwrap_or(0.0),
                sub_order: num("onResidualSubOrder").unwrap_or(2.0),
                speed,
                callback: d.handlers.contains(&"onResidual"),
                duration: d.duration > 1,
            };
            (h.callback || h.duration) && later(&h)
        };
        let added = rows[..m].iter().enumerate().any(|(j, r)| match *r {
            Row::Volatile { p, c, .. } => p == q && c != conds::PERISHSONG && !ended(q, c) && fresh(c),
            Row::Move { p, mv, .. } if p == q && !matches!(rows.get(j + 1), Some(Row::Fail { .. })) => {
                let own = mv.data().self_effect.as_ref().map_or(Cond::NONE, |e| e.volatile_status);
                let stalls = mv.data().stalling_move || STALL_MOVES.contains(&mv);
                // a self volatile comes only with a move that took effect (a hit, or its own start row)
                let took = rows[j + 1..m].iter().take_while(|r| !matches!(r, Row::Move { .. })).any(|r| match *r {
                    Row::Hp { cause, of, .. } => cause == Fx::Move(mv) && of == Some(q),
                    Row::Once { p, fx, .. } => p == Some(q) && fx == Fx::Cond(own),
                    _ => false,
                });
                // a volatile held before the step restarts and keeps its duration
                let had = before.sides[side].pos[pos].has_vol(own);
                let swap = mv == moves::ALLYSWITCH && fresh(mv.data().condition);
                swap || (stalls && fresh(conds::STALL)) || (own != Cond::NONE && took && !had && !ended(q, own) && fresh(own))
            }
            // a charging move's two-turn volatile
            Row::Prepare { p, .. } => p == q && fresh(conds::TWOTURNMOVE),
            _ => false,
        });
        if held || added {
            return true;
        }
    }
    false
}

/// Moves that give their user the stall volatile besides those flagged as stalling moves.
const STALL_MOVES: [MoveId; 8] = [
    moves::PROTECT, moves::DETECT, moves::KINGSSHIELD, moves::SPIKYSHIELD, moves::BANEFULBUNKER, moves::ENDURE,
    moves::QUICKGUARD, moves::WIDEGUARD,
];

/// The start of the residual's trailing rows that the update after `upkeep` writes, or `end`: an item with
/// no residual handler acting on its own (a Berry the residual's damage or a condition's end let act), then
/// Emergency Exit. A Berry eaten right after weather damage is the weather's own update and stays.
fn berry_after_residual(rows: &[Row], m: usize, end: usize) -> usize {
    let mut j = end;
    while j > m + 1 && matches!(rows[j - 1], Row::Ability { ab, .. } if ab == abilities::EMERGENCYEXIT) {
        j -= 1;
    }
    while j > m + 1 {
        let Some(k) = (m + 1..j).rev().find(|&k| matches!(rows[k], Row::Item { what: ItemWhat::Used, by: Fx::None, .. })) else { break };
        let Row::Item { p, item, .. } = rows[k] else { break };
        if item.data().handlers.contains(&"onResidual") {
            break;
        }
        let own = rows[k + 1..j].iter().all(|r| match *r {
            Row::Hp { p: q, cause: Fx::Item(x), .. } | Row::Cure { p: q, by: Fx::Item(x), .. } | Row::Boost { p: q, by: Fx::Item(x), .. } => q == p && x == item,
            _ => false,
        });
        if !own {
            break;
        }
        let weather = matches!(rows[k - 1], Row::Hp { cause: Fx::Cond(c), .. } if is_weather(c)) || matches!(rows[k - 1], Row::Weather { .. });
        if weather {
            break;
        }
        j = k;
    }
    j
}

/// Where the residual's blank marker and `upkeep` go (row indices; `rows.len()` for the end), when the
/// step reaches the end-of-turn residual, and the inference rules that placed `upkeep`.
fn residual_marks(before: &State, rows: &[Row], after: &State) -> (Option<usize>, Option<usize>, Vec<&'static str>) {
    let pending = |s: &State| s.queue.as_slice().iter().any(|a| a.kind == ActionKind::Residual);
    // the step runs the residual: a turn, or a replace in the middle of a turn
    let runs = !before.mid_turn || pending(before);
    if !runs || (after.mid_turn && pending(after)) {
        return (None, None, vec![]);
    }
    let end = rows.iter().position(|r| matches!(r, Row::Turn(_) | Row::End { .. })).unwrap_or(rows.len());
    // the residual follows the turn's last action row (Future Sight's hit, a residual, writes rows of a hit)
    let limit = (0..end).find(|&i| matches!(rows[i], Row::Once { fx: Fx::Move(m), .. } if m == moves::FUTURESIGHT) && is_residual(rows, i)).unwrap_or(end);
    let last_action = (0..limit).rev().find(|&i| is_action(&rows[i]));
    let mut from = last_action.map_or(0, |i| i + 1);
    // the screens a breaking move ends belong to the move, before its hit
    if let Some(Row::Move { mv, .. }) = last_action.map(|i| rows[i]) {
        if mv == moves::BRICKBREAK || mv == moves::PSYCHICFANGS || mv == moves::RAGINGBULL {
            while from < end && matches!(rows[from], Row::Side { what: SideWhat::End, by: Fx::None, .. }) {
                from += 1;
            }
        }
    }
    let marker = (from..end).find(|&i| is_residual(rows, i));
    match marker {
        Some(m) => {
            // Perish Song's faints wait for the next residual handler that resolves faints; with none left
            // they come after upkeep. A damage faint stays with its damage.
            let perish = |w: Who| rows[m..end].iter().any(|r| matches!(r, Row::Volatile { p, c, detail: Detail::Num(0), .. } if *p == w && *c == conds::PERISHSONG));
            let last = rows[m..end].iter().rev().find_map(|r| match *r {
                Row::Volatile { p, c, detail: Detail::Num(0), .. } if c == conds::PERISHSONG => Some(p),
                _ => None,
            });
            let mut u = end;
            // the perish Pokémon whose faint comes after the last perish end
            let last_at = (m..end).rev().find(|&j| matches!(rows[j], Row::Volatile { c, detail: Detail::Num(0), .. } if c == conds::PERISHSONG)).unwrap_or(m);
            let waiting: Vec<Who> = rows[last_at..end].iter().filter_map(|r| if let Row::Faint { p } = *r { Some(p) } else { None }).filter(|&p| perish(p)).collect();
            let mut rules = vec![];
            if let Some(w) = last {
                rules.push(INF_PERISH_FAINTS);
                if !faints_resolved_after(before, after, rows, m, w, &waiting) {
                    while u > m + 1 && matches!(rows[u - 1], Row::Faint { p } if perish(p)) {
                        u -= 1;
                    }
                }
            }
            // a Berry the residual let act is eaten in the update after upkeep
            if u == end {
                u = berry_after_residual(rows, m, end);
                if u != end {
                    rules.push(INF_BERRY);
                }
            }
            // a battle that ends in the residual writes no upkeep; one ended by the faints after it does
            if after.ended && u == end {
                return (marker, None, vec![]);
            }
            (Some(m), Some(u), rules)
        }
        None if after.ended => (marker, None, vec![]),
        None => (Some(end), Some(end), vec![]),
    }
}

#[cfg(test)]
mod tests;
