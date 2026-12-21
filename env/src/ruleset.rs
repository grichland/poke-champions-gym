//! A ruleset (data/rulesets/*.json, made by tools/data/gen_ruleset.js): game type, team and bring
//! sizes, what is legal as bitsets over table ids, clauses, stat point limits, learnsets and the
//! table fields the regulation changes. Read once when a team pool loads; battles only see the
//! overrides it hands to the engine's start. The Reg M-D files are built in; any other ruleset is
//! read from a JSON path.

use crate::teams::Json;
use cg_engine::sim::data::generated::{FORMAT as TABLES_FORMAT, TABLES_HASH};
use cg_engine::sim::data::{self as d, to_id, AbilityId, ItemId, MoveId, Overrides, SpeciesId, ABILITIES, ITEMS, MOVES, SPECIES};
use cg_engine::sim::doubles::DOUBLES_TEAM;
use cg_engine::sim::state::{LEVEL, SINGLES_TEAM};

/// The rulesets built into CG: (name, JSON).
pub const EMBEDDED: [(&str, &str); 2] = [
    ("regmd-singles", include_str!("../../data/rulesets/regmd-singles.json")),
    ("regmd-doubles", include_str!("../../data/rulesets/regmd-doubles.json")),
];
/// The ruleset singles play under when none is named.
pub const DEFAULT_SINGLES: &str = "regmd-singles";
/// The ruleset doubles play under when none is named.
pub const DEFAULT_DOUBLES: &str = "regmd-doubles";

/// Showdown handlers whose source changed against data/handlers.json and whose change the engine's
/// code was reviewed against ("moves/<id> onBasePower", as a ruleset file's `changed_handlers`
/// names them). A ruleset listing any other changed handler is refused.
pub const REVIEWED_HANDLERS: &[&str] = &[];

/// Roster size the engine plays (`teams::Team`).
const ROSTER: usize = 6;
/// Stat keys of a set's `evs` and `ivs`.
const STATS: [&str; 6] = ["hp", "atk", "def", "spa", "spd", "spe"];

/// A set of table ids.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bits {
    w: Vec<u64>,
}

impl Bits {
    /// An empty set with room for ids 0..n.
    pub fn new(n: usize) -> Bits {
        Bits { w: vec![0; n.div_ceil(64)] }
    }
    /// Adds id `i` (it must be below the size given to `new`).
    pub fn set(&mut self, i: usize) {
        self.w[i / 64] |= 1 << (i % 64);
    }
    /// Whether id `i` is in the set (false past its size).
    #[inline]
    pub fn has(&self, i: usize) -> bool {
        self.w.get(i / 64).is_some_and(|x| x >> (i % 64) & 1 == 1)
    }
    /// The number of ids in the set.
    pub fn count(&self) -> usize {
        self.w.iter().map(|x| x.count_ones() as usize).sum()
    }
}

/// Singles or doubles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameType {
    /// one active Pokemon per side
    Singles,
    /// two active Pokemon per side
    Doubles,
}

impl GameType {
    /// The game type's name as ruleset files write it.
    pub fn name(self) -> &'static str {
        match self {
            GameType::Singles => "singles",
            GameType::Doubles => "doubles",
        }
    }
}

/// One finding of the team check: a kind (the same words as tools/data/check_team.py) and what it
/// is about. Kinds starting with "warning" do not reject the team.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// the kind
    pub kind: &'static str,
    /// what the problem is about
    pub msg: String,
}

impl Problem {
    /// Whether the problem is a warning (the team is still accepted).
    pub fn is_warning(&self) -> bool {
        self.kind.starts_with("warning")
    }
}

/// A ruleset as read from its file (see the module documentation).
#[derive(Clone, Debug)]
pub struct Ruleset {
    /// the ruleset's name
    pub name: String,
    /// the Showdown format it corresponds to
    pub format: String,
    /// singles or doubles
    pub game_type: GameType,
    /// active Pokemon per side
    pub active_per_side: usize,
    /// the fewest and most Pokemon on a team
    pub team_min: usize,
    pub team_max: usize,
    /// Pokemon brought to a battle
    pub bring: usize,
    /// the most moves a set holds
    pub max_moves: usize,
    /// the lowest and highest level a set may state
    pub level_min: f64,
    pub level_max: f64,
    /// stat points: total and per stat (None: no limit); the IVs a set may state (None: any)
    pub stat_total: Option<f64>,
    pub stat_per_stat: Option<f64>,
    pub ivs: Option<f64>,
    /// no two Pokemon of one species on a team
    pub species_clause: bool,
    /// copies of one item a team may hold (0: no Item Clause)
    pub item_clause: usize,
    /// no two Pokemon of one team with the same nickname
    pub nickname_clause: bool,
    /// a set may hold the same move twice
    pub duplicate_moves: bool,
    /// species legal anywhere (battle-only forms too) and on a team
    pub species: Bits,
    pub team_species: Bits,
    /// legal moves
    pub moves: Bits,
    /// legal items
    pub items: Bits,
    /// legal abilities
    pub abilities: Bits,
    /// learnable moves per species id (None: not checked)
    pub learnsets: Vec<Option<Bits>>,
    /// species that must hold one of these items
    pub required_item: Vec<(SpeciesId, Bits)>,
    /// what the engine takes from the overrides at a battle's start
    pub overrides: Overrides,
    /// the overrides as read: (table, key, field, base, value)
    pub override_rows: Vec<(String, String, String, f64, f64)>,
}

fn field<'a>(j: &'a Json, path: &str) -> Result<&'a Json, String> {
    let mut cur = j;
    for k in path.split('.') {
        cur = cur.get(k).ok_or_else(|| format!("{} missing", path))?;
    }
    Ok(cur)
}

fn num(j: &Json, path: &str) -> Result<f64, String> {
    field(j, path)?.as_f64().ok_or_else(|| format!("{} is not a number", path))
}

fn opt_num(j: &Json, path: &str) -> Result<Option<f64>, String> {
    match field(j, path)? {
        Json::Null => Ok(None),
        Json::Num(x) => Ok(Some(*x)),
        _ => Err(format!("{} is not a number or null", path)),
    }
}

fn flag(j: &Json, path: &str) -> Result<bool, String> {
    match field(j, path)? {
        Json::Bool(b) => Ok(*b),
        _ => Err(format!("{} is not true or false", path)),
    }
}

fn string(j: &Json, path: &str) -> Result<String, String> {
    field(j, path)?.as_str().map(String::from).ok_or_else(|| format!("{} is not a string", path))
}

fn id_of(x: &Json, what: &str, n: usize) -> Result<usize, String> {
    match x {
        Json::Num(v) if *v >= 0.0 && v.fract() == 0.0 && (*v as usize) < n => Ok(*v as usize),
        Json::Num(v) => Err(format!("{} id {} is not in the engine's tables ({} rows): regenerate generated.rs", what, v, n)),
        _ => Err(format!("{}: an id is not a number", what)),
    }
}

fn bits(j: &Json, path: &str, n: usize) -> Result<Bits, String> {
    let list = field(j, path)?.as_arr().ok_or_else(|| format!("{} is not a list", path))?;
    let mut b = Bits::new(n);
    for x in list {
        b.set(id_of(x, path, n)?);
    }
    Ok(b)
}

/// A whole number as a JSON value (Python's `isinstance(x, int)` on parsed JSON).
fn whole(x: &Json) -> Option<f64> {
    match x {
        Json::Num(v) if v.fract() == 0.0 => Some(*v),
        _ => None,
    }
}

/// Python's str() of a JSON value, for messages.
fn show(x: &Json) -> String {
    match x {
        Json::Null => "None".into(),
        Json::Bool(b) => if *b { "True" } else { "False" }.into(),
        Json::Num(v) if v.fract() == 0.0 => format!("{}", *v as i64),
        Json::Num(v) => format!("{}", v),
        Json::Str(s) => s.clone(),
        _ => "...".into(),
    }
}

/// `to_id` of an optional field (an absent or null field is empty).
fn id_at(set: &Json, key: &str) -> String {
    match set.get(key) {
        None | Some(Json::Null) => String::new(),
        Some(x) => to_id(&show(x)),
    }
}

impl Ruleset {
    /// A built-in ruleset by name, or a ruleset file by path.
    pub fn load(name_or_path: &str) -> Result<Ruleset, String> {
        if let Some((_, text)) = EMBEDDED.iter().find(|(n, _)| *n == name_or_path) {
            return Ruleset::from_json(text);
        }
        if std::path::Path::new(name_or_path).is_file() {
            let text = std::fs::read_to_string(name_or_path).map_err(|e| format!("cannot read {}: {}", name_or_path, e))?;
            return Ruleset::from_json(&text).map_err(|e| format!("{}: {}", name_or_path, e));
        }
        let names: Vec<&str> = EMBEDDED.iter().map(|x| x.0).collect();
        Err(format!("ruleset {:?}: not a built-in ruleset ({}) nor a file", name_or_path, names.join(", ")))
    }

    /// Reads a ruleset file's JSON. Anything the engine or the team check cannot apply is an error
    /// naming it.
    pub fn from_json(text: &str) -> Result<Ruleset, String> {
        let j = Json::parse(text)?;
        let name = string(&j, "name")?;
        Ruleset::read(&j).map_err(|e| format!("ruleset {}: {}", name, e))
    }

    fn read(j: &Json) -> Result<Ruleset, String> {
        // made against the tables compiled here (tools/data/common.js tablesHash)
        let hash = string(j, "tables_hash")?;
        if hash != TABLES_HASH {
            return Err(format!("tables_hash {}, the engine's tables are {} (made against other tables: regenerate it with tools/data/gen_ruleset.js)", hash, TABLES_HASH));
        }
        let changed = field(j, "changed_handlers")?.as_arr().ok_or("changed_handlers is not a list")?;
        let unreviewed: Vec<String> = changed.iter().map(|x| x.as_str().unwrap_or("?").to_string()).filter(|x| !REVIEWED_HANDLERS.contains(&x.as_str())).collect();
        if !unreviewed.is_empty() {
            return Err(format!("{} Showdown handlers changed and not reviewed against the engine (REVIEWED_HANDLERS): {}", unreviewed.len(), unreviewed.join(", ")));
        }
        let game_type = match string(j, "game_type")?.as_str() {
            "singles" => GameType::Singles,
            "doubles" => GameType::Doubles,
            g => return Err(format!("game_type {:?} (singles or doubles)", g)),
        };
        let active_per_side = num(j, "active_per_side")? as usize;
        if active_per_side != if game_type == GameType::Singles { 1 } else { 2 } {
            return Err(format!("active_per_side {} for {}", active_per_side, game_type.name()));
        }
        let (team_min, team_max) = (num(j, "team.min")? as usize, num(j, "team.max")? as usize);
        if team_min != ROSTER || team_max != ROSTER {
            return Err(format!("team size {}..{}: the engine plays rosters of {}", team_min, team_max, ROSTER));
        }
        let bring = num(j, "team.bring")? as usize;
        let max_moves = num(j, "team.max_moves")? as usize;
        if max_moves != 4 {
            return Err(format!("team.max_moves {}: the engine has four move slots", max_moves));
        }
        if opt_num(j, "level.adjust_level")? != Some(LEVEL as f64) {
            return Err(format!("level.adjust_level {:?}: the engine plays level {}", opt_num(j, "level.adjust_level")?, LEVEL));
        }
        if flag(j, "terastal")? {
            return Err("terastal: the engine has no Terastallization".into());
        }
        if !flag(j, "mega.allowed")? || num(j, "mega.per_side")? != 1.0 {
            return Err("mega: the engine plays one Mega Evolution per side".into());
        }
        let ivs = opt_num(j, "stat_points.ivs")?;
        if ivs.is_some_and(|x| x != 31.0) {
            return Err(format!("stat_points.ivs {:?}: the engine's stats use 31", ivs));
        }
        // clauses the battle or the team check would have to play and does not
        for c in ["sleep_clause_mod", "freeze_clause_mod", "endless_battle_clause", "ohko_clause", "evasion_clause", "evasion_moves_clause", "sleep_moves_clause", "gravity_sleep_clause"] {
            if flag(j, &format!("clauses.{}", c))? {
                return Err(format!("clauses.{}: not applied by CG", c));
            }
        }
        let item_clause = match field(j, "clauses.item_clause")? {
            Json::Bool(false) | Json::Null => 0,
            Json::Bool(true) => 1,
            Json::Num(x) => *x as usize,
            _ => return Err("clauses.item_clause is not a number".into()),
        };
        let ns = SPECIES.len();
        let mut learnsets = vec![None; ns];
        let by = field(j, "learnsets.by_species")?;
        let Json::Obj(rows) = by else { return Err("learnsets.by_species is not an object".into()) };
        for (k, v) in rows {
            let sid = k.parse::<usize>().ok().filter(|&x| x < ns).ok_or_else(|| format!("learnsets: species id {} is not in the engine's tables ({} rows)", k, ns))?;
            let list = v.as_arr().ok_or("learnsets: not a list")?;
            let mut b = Bits::new(MOVES.len());
            for x in list {
                b.set(id_of(x, "learnsets", MOVES.len())?);
            }
            learnsets[sid] = Some(b);
        }
        let mut required_item = Vec::new();
        if let Some(Json::Obj(rows)) = j.get("required_item") {
            for (k, v) in rows {
                let sid = k.parse::<usize>().ok().filter(|&x| x < ns).ok_or_else(|| format!("required_item: species id {}", k))?;
                let mut b = Bits::new(ITEMS.len());
                for x in v.as_arr().ok_or("required_item: not a list")? {
                    b.set(id_of(x, "required_item", ITEMS.len())?);
                }
                required_item.push((SpeciesId(sid as u16), b));
            }
        }
        let mut r = Ruleset {
            name: string(j, "name")?,
            format: string(j, "format")?,
            game_type,
            active_per_side,
            team_min,
            team_max,
            bring,
            max_moves,
            level_min: num(j, "level.min")?,
            level_max: num(j, "level.max")?,
            stat_total: opt_num(j, "stat_points.total")?,
            stat_per_stat: opt_num(j, "stat_points.per_stat")?,
            ivs,
            species_clause: flag(j, "clauses.species_clause")?,
            item_clause,
            nickname_clause: flag(j, "clauses.nickname_clause")?,
            duplicate_moves: flag(j, "clauses.duplicate_moves")?,
            species: bits(j, "legal.species", ns)?,
            team_species: bits(j, "legal.team_species", ns)?,
            moves: bits(j, "legal.moves", MOVES.len())?,
            items: bits(j, "legal.items", ITEMS.len())?,
            abilities: bits(j, "legal.abilities", ABILITIES.len())?,
            learnsets,
            required_item,
            overrides: Overrides::default(),
            override_rows: Vec::new(),
        };
        r.read_overrides(j)?;
        Ok(r)
    }

    /// The table fields this regulation changes. Supported: move `max_pp` (taken at a battle's
    /// start) and move `pp` where the only reader, Transform's min(pp, 5), does not change.
    /// Anything else is refused.
    fn read_overrides(&mut self, j: &Json) -> Result<(), String> {
        if let Some(s) = j.get("structure_differences").and_then(Json::as_arr) {
            if let Some(x) = s.first() {
                return Err(format!("structure_differences: {} (the engine has one table set)", show(x)));
            }
        }
        let list = field(j, "overrides")?.as_arr().ok_or("overrides is not a list")?;
        let base = string(j, "overrides_base.format")?;
        if base != TABLES_FORMAT {
            return Err(format!("overrides are against {}, the engine's tables are {}", base, TABLES_FORMAT));
        }
        for o in list {
            let table = string(o, "table")?;
            let key = string(o, "key")?;
            let fld = string(o, "field")?;
            let what = format!("override {}.{} of {}", table, fld, key);
            if table != "moves" || (fld != "pp" && fld != "max_pp") {
                return Err(format!("{}: the engine cannot apply this field (only moves.pp and moves.max_pp)", what));
            }
            let id = id_of(field(o, "id")?, "overrides", MOVES.len())?;
            if MOVES[id].id != key {
                return Err(format!("{}: id {} is {} in the engine's tables", what, id, MOVES[id].id));
            }
            let (b, v) = (num(o, "base")?, num(o, "value")?);
            if !(0.0..=255.0).contains(&v) || v.fract() != 0.0 {
                return Err(format!("{}: value {}", what, v));
            }
            let m = MoveId(id as u16);
            let table_value = if fld == "pp" { m.data().pp } else { m.data().max_pp } as f64;
            if b != table_value {
                return Err(format!("{}: base {} but the engine's table has {}", what, b, table_value));
            }
            if fld == "max_pp" {
                self.overrides.max_pp.push((m, v as u8));
            } else if b.min(5.0) != v.min(5.0) {
                return Err(format!("{}: {} -> {} changes Transform's PP, which reads the table", what, b, v));
            }
            self.override_rows.push((table, key, fld, b, v));
        }
        Ok(())
    }

    /// Picked team size and active Pokémon per side, checked against what the engine plays for this
    /// game type.
    pub fn require(&self, game_type: GameType) -> Result<(), String> {
        if self.game_type != game_type {
            return Err(format!("ruleset {} is {}, this environment plays {}", self.name, self.game_type.name(), game_type.name()));
        }
        let bring = if game_type == GameType::Singles { SINGLES_TEAM } else { DOUBLES_TEAM };
        if self.bring != bring {
            return Err(format!("ruleset {}: bring {}, the engine brings {} in {}", self.name, self.bring, bring, game_type.name()));
        }
        // the singles Battle (each seat's view) and the observation read PP from the tables
        if game_type == GameType::Singles {
            if let Some((t, k, f, _, _)) = self.override_rows.first() {
                return Err(format!("ruleset {}: override {}.{} of {}: the singles Battle and observation read it from the tables", self.name, t, f, k));
            }
        }
        Ok(())
    }

    /// Whether the team check lets `sp` hold `it`: an item of the ruleset's list. No rule reads the
    /// holder, so a Mega Stone of another species may be held (it only does not evolve its holder).
    pub fn item_allowed(&self, sp: SpeciesId, it: ItemId) -> bool {
        let _ = sp;
        self.items.has(it.0 as usize)
    }

    /// The legal sets as the team generators take them (team species, moves, items, abilities).
    pub fn allowed(&self) -> players::gen::Allowed {
        let flags = |b: &Bits, n: usize| Some((0..n).map(|i| b.has(i)).collect());
        players::gen::Allowed {
            species: flags(&self.team_species, SPECIES.len()),
            moves: flags(&self.moves, MOVES.len()),
            items: flags(&self.items, ITEMS.len()),
            abilities: flags(&self.abilities, ABILITIES.len()),
        }
    }

    /// Every problem of one team (a list of Showdown sets, or a dated team object holding one), as
    /// tools/data/check_team.py finds them. A member with build alternatives (`{"species",
    /// "builds", "confirmed"}`) has each build checked as a set (its problems prefixed "build k:
    /// "), each build's species against the member's (`build species`), its `confirmed` parts
    /// against every build (`confirmed`, an error), and Item Clause over the combinations: one
    /// combination of builds within the clause is enough (each game draws such a one), none is an
    /// `item clause` problem.
    pub fn check_team(&self, team: &Json) -> Vec<Problem> {
        let mut out = Vec::new();
        // a dated team object: its sets
        let team = crate::teams::team_sets(team).unwrap_or(team);
        let Some(sets) = team.as_arr() else {
            out.push(Problem { kind: "team", msg: "not a list".into() });
            return out;
        };
        if !(self.team_min..=self.team_max).contains(&sets.len()) {
            out.push(Problem { kind: "team size", msg: sets.len().to_string() });
        }
        let species: Vec<Option<SpeciesId>> = sets.iter().map(|s| if crate::teams::is_alternatives(s) { self.check_member(s, &mut out) } else { self.check_set(s, &mut out) }).collect();
        if self.species_clause {
            let mut bases: Vec<(SpeciesId, usize)> = Vec::new();
            for sp in species.iter().flatten() {
                let b = sp.data().base_species;
                match bases.iter_mut().find(|x| x.0 == b) {
                    Some(x) => x.1 += 1,
                    None => bases.push((b, 1)),
                }
            }
            for (b, n) in bases {
                if n > 1 {
                    out.push(Problem { kind: "species clause", msg: b.id().to_string() });
                }
            }
        }
        let objs = || sets.iter().filter(|s| matches!(s, Json::Obj(_)));
        if self.item_clause > 0 && sets.iter().any(crate::teams::is_alternatives) {
            // per member the items of its builds that can be drawn (a share above 0)
            let held: Vec<Vec<String>> = sets
                .iter()
                .map(|s| match s.get("builds").and_then(Json::as_arr) {
                    Some(b) => b.iter().filter(|x| !matches!(x.get("share"), Some(Json::Num(v)) if *v <= 0.0)).map(|x| id_at(x, "item")).collect(),
                    None => vec![id_at(s, "item")],
                })
                .collect();
            if !within_clause(&held, 0, &mut Vec::new(), self.item_clause) {
                out.push(Problem { kind: "item clause", msg: "no combination of the builds keeps Item Clause".into() });
            }
        } else if self.item_clause > 0 {
            for (x, n) in counts(objs().map(|s| id_at(s, "item")).filter(|x| !x.is_empty())) {
                if n > self.item_clause {
                    out.push(Problem { kind: "item clause", msg: x });
                }
            }
        }
        if self.nickname_clause {
            let names = objs().filter_map(|s| match s.get("name") {
                Some(Json::Str(x)) if !x.is_empty() => Some(x.clone()),
                _ => None,
            });
            for (x, n) in counts(names) {
                if n > 1 {
                    out.push(Problem { kind: "nickname clause", msg: x });
                }
            }
        }
        out
    }

    /// A member with build alternatives: its species, then each build as a set (the member's
    /// species when the build names none), its species and the member's `confirmed` parts.
    fn check_member(&self, m: &Json, out: &mut Vec<Problem>) -> Option<SpeciesId> {
        let sp = id_at(m, "species");
        let Some(sid) = SpeciesId::from_id(&sp) else {
            out.push(Problem { kind: "species unknown", msg: sp });
            return None;
        };
        let Some(builds) = m.get("builds").and_then(Json::as_arr).filter(|b| !b.is_empty()) else {
            out.push(Problem { kind: "builds", msg: format!("{} builds is not a non-empty list of sets", sp) });
            return Some(sid);
        };
        if builds.len() > crate::teams::MAX_BUILDS {
            out.push(Problem { kind: "builds", msg: format!("{} {} builds (at most {})", sp, builds.len(), crate::teams::MAX_BUILDS) });
        }
        let confirmed = m.get("confirmed").unwrap_or(&Json::Null);
        for (k, b) in builds.iter().enumerate() {
            let set = match b {
                Json::Obj(f) if b.get("species").is_none() => {
                    let mut f = f.clone();
                    f.push(("species".into(), Json::Str(sp.clone())));
                    Json::Obj(f)
                }
                _ => b.clone(),
            };
            let mut mine = Vec::new();
            let bs = self.check_set(&set, &mut mine);
            out.extend(mine.into_iter().map(|p| Problem { kind: p.kind, msg: format!("{} build {}: {}", sp, k, p.msg) }));
            if bs.is_some_and(|x| x != sid) {
                out.push(Problem { kind: "build species", msg: format!("{} build {}: {}", sp, k, id_at(&set, "species")) });
            }
            match crate::teams::confirmed_missing(confirmed, &set) {
                Ok(None) => {}
                Ok(Some(miss)) => out.push(Problem { kind: "confirmed", msg: format!("{} build {} lacks the confirmed {}", sp, k, miss) }),
                Err(e) => out.push(Problem { kind: "confirmed", msg: format!("{}: {}", sp, e) }),
            }
        }
        Some(sid)
    }

    fn check_set(&self, s: &Json, out: &mut Vec<Problem>) -> Option<SpeciesId> {
        let mut p = |kind: &'static str, msg: String| out.push(Problem { kind, msg });
        if !matches!(s, Json::Obj(_)) {
            p("set", "not an object".into());
            return None;
        }
        let sp = id_at(s, "species");
        let Some(sid) = SpeciesId::from_id(&sp) else {
            p("species unknown", sp);
            return None;
        };
        let si = sid.0 as usize;
        if !self.team_species.has(si) {
            p(if self.species.has(si) { "species battle-only" } else { "species not legal" }, sp.clone());
        }
        let item = id_at(s, "item");
        let iid = if item.is_empty() { None } else { ItemId::from_id(&item) };
        if !item.is_empty() {
            match iid {
                None => p("item unknown", item.clone()),
                Some(i) if !self.item_allowed(sid, i) => p("item not legal", item.clone()),
                _ => {}
            }
        }
        if let Some((_, req)) = self.required_item.iter().find(|x| x.0 == sid) {
            if !iid.is_some_and(|i| req.has(i.0 as usize)) {
                p("required item", format!("{} holds {}", sp, if item.is_empty() { "nothing" } else { &item }));
            }
        }
        let ab = id_at(s, "ability");
        let aid = if ab.is_empty() { None } else { AbilityId::from_id(&ab) };
        match aid {
            None => p("ability unknown", ab.clone()),
            Some(a) if !self.abilities.has(a.0 as usize) => p("ability not legal", ab.clone()),
            Some(a) if !sid.data().abilities.iter().any(|&x| x == a && x != AbilityId::NONE) => {
                // Showdown's validator accepts the first ability of the Mega the held stone gives,
                // and rewrites the set to the species' first ability
                let mega = iid.and_then(|i| i.data().mega_stone.iter().find(|x| x.0 == sid).map(|x| x.1));
                if mega.is_some_and(|m| m.data().abilities[0] == a) {
                    p("warning: Mega's ability, Showdown rewrites it", format!("{} {} -> {}", sp, ab, sid.data().abilities[0].id()));
                } else {
                    p("ability not of species", format!("{} {}", sp, ab));
                }
            }
            _ => {}
        }
        let moves: Vec<String> = match s.get("moves") {
            Some(Json::Arr(v)) => v.iter().map(|m| if matches!(m, Json::Null) { String::new() } else { to_id(&show(m)) }).filter(|m| !m.is_empty()).collect(),
            _ => Vec::new(),
        };
        if moves.is_empty() || moves.len() > self.max_moves {
            p("move count", format!("{} {}", sp, moves.len()));
        }
        if !self.duplicate_moves && moves.iter().enumerate().any(|(i, m)| moves[..i].contains(m)) {
            p("duplicate move", format!("{} {:?}", sp, moves));
        }
        for m in &moves {
            match MoveId::from_id(m).filter(|x| !x.is_none()) {
                None => p("move unknown", m.clone()),
                Some(x) if !self.moves.has(x.0 as usize) => p("move not legal", m.clone()),
                Some(x) => {
                    if let Some(l) = &self.learnsets[si] {
                        if !l.has(x.0 as usize) {
                            p("move not learnable", format!("{} {}", sp, m));
                        }
                    }
                }
            }
        }
        let nature = id_at(s, "nature");
        if !nature.is_empty() && d::nature_from_id(&nature).is_none() {
            p("nature unknown", nature.clone());
        }
        if let Some(Json::Obj(evs)) = s.get("evs") {
            let mut total = 0.0;
            for (k, x) in evs {
                let v = whole(x).filter(|v| *v >= 0.0);
                let Some(v) = v.filter(|_| STATS.contains(&k.as_str())) else {
                    p("stat points", format!("{} {}={}", sp, k, show(x)));
                    continue;
                };
                total += v;
                if self.stat_per_stat.is_some_and(|m| v > m) {
                    p("stat points per stat", format!("{} {}={}", sp, k, show(x)));
                }
            }
            if self.stat_total.is_some_and(|m| total > m) {
                p("stat points total", format!("{} {}", sp, total));
            }
        }
        if let (Some(Json::Obj(ivs)), Some(want)) = (s.get("ivs"), self.ivs) {
            let off = STATS.iter().any(|k| match ivs.iter().find(|x| x.0 == *k) {
                None => false,
                Some((_, Json::Num(v))) => *v != want,
                Some(_) => true,
            });
            if !ivs.is_empty() && off {
                p("ivs", sp.clone());
            }
        }
        match s.get("level") {
            None | Some(Json::Null) => {}
            Some(x) => {
                if !whole(x).is_some_and(|v| self.level_min <= v && v <= self.level_max) {
                    p("level", format!("{} {}", sp, show(x)));
                }
            }
        }
        // set coherence (warnings): nature, stat points and item against the moves
        let evs = match s.get("evs") {
            Some(Json::Obj(evs)) => Some(STATS.map(|k| evs.iter().find(|x| x.0 == k).and_then(|x| whole(&x.1)).filter(|v| *v >= 0.0).unwrap_or(0.0))),
            _ => None,
        };
        for (kind, msg) in crate::coherence::set_warnings(&sp, &item, &ab, &moves, d::nature_from_id(&nature), evs, self.max_moves) {
            p(kind, msg);
        }
        Some(sid)
    }

    /// Problems that reject the team, as one line ("kind: what; ..."); None when it passes.
    pub fn team_error(&self, team: &Json) -> Option<String> {
        let v: Vec<String> = self.check_team(team).iter().filter(|p| !p.is_warning()).map(|p| format!("{}: {}", p.kind, p.msg)).collect();
        if v.is_empty() {
            None
        } else {
            Some(v.join("; "))
        }
    }
}

/// Whether one item per member (from each member's list) can be picked with no item more than `n`
/// times (no item never counts).
fn within_clause(held: &[Vec<String>], m: usize, picked: &mut Vec<String>, n: usize) -> bool {
    if m == held.len() {
        return true;
    }
    let mut tried: Vec<&String> = Vec::new();
    for it in &held[m] {
        if tried.contains(&it) {
            continue;
        }
        tried.push(it);
        if !it.is_empty() && picked.iter().filter(|x| *x == it).count() >= n {
            continue;
        }
        picked.push(it.clone());
        let ok = within_clause(held, m + 1, picked, n);
        picked.pop();
        if ok {
            return true;
        }
    }
    false
}

/// Counts in first-seen order.
fn counts(it: impl Iterator<Item = String>) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for x in it {
        match out.iter_mut().find(|y| y.0 == x) {
            Some(y) => y.1 += 1,
            None => out.push((x, 1)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_rulesets_read() {
        for (name, _) in EMBEDDED {
            let r = Ruleset::load(name).unwrap();
            assert_eq!(r.name, name);
            assert_eq!(r.species.count(), 414);
            assert_eq!(r.team_species.count(), 319);
            assert_eq!(r.moves.count(), 525);
            assert_eq!(r.items.count(), 178);
            assert_eq!(r.abilities.count(), 317);
            assert_eq!(r.learnsets.iter().flatten().map(Bits::count).sum::<usize>(), 18865);
            assert!(r.overrides.is_empty());
            assert_eq!((r.stat_total, r.stat_per_stat, r.item_clause), (Some(66.0), Some(32.0), 1));
        }
        let s = Ruleset::load(DEFAULT_SINGLES).unwrap();
        let d = Ruleset::load(DEFAULT_DOUBLES).unwrap();
        assert_eq!((s.game_type, s.active_per_side, s.bring), (GameType::Singles, 1, 3));
        assert_eq!((d.game_type, d.active_per_side, d.bring), (GameType::Doubles, 2, 4));
        assert!(s.require(GameType::Singles).is_ok() && d.require(GameType::Doubles).is_ok());
        assert!(s.require(GameType::Doubles).unwrap_err().contains("singles"));
        assert!(d.require(GameType::Singles).unwrap_err().contains("doubles"));
        assert!(Ruleset::load("regzz-singles").unwrap_err().contains("regmd-singles"));
    }

    #[test]
    fn generated_teams_from_the_legal_sets() {
        let r = Ruleset::load(DEFAULT_SINGLES).unwrap();
        let ok = r.allowed();
        let mut rng = players::Rng::new(5);
        for _ in 0..300 {
            let (b, _) = players::gen::random_battle_in(&mut rng, true, &ok);
            for s in &b.sets[..6] {
                assert!(r.team_species.has(s.species.0 as usize), "{}", s.species.id());
                assert!(s.item.map_or(true, |i| r.items.has(i.0 as usize)));
                assert!(s.ability.0 == 0 || r.abilities.has(s.ability.0 as usize));
                assert!(s.moves.iter().flatten().all(|m| r.moves.has(m.0 as usize)));
            }
        }
    }

    /// The doubles ruleset with its `overrides` (and `structure_differences`) replaced.
    fn with_overrides(rows: &str, structure: &str) -> String {
        let t = EMBEDDED[1].1;
        let a = t.find("\"overrides\": []").expect("overrides");
        let b = t.find("\"structure_differences\": []").expect("structure");
        format!("{}\"overrides\": {},\n  \"structure_differences\": {}{}", &t[..a], rows, structure, &t[b + "\"structure_differences\": []".len()..])
    }

    #[test]
    fn overrides_applied_or_refused() {
        // Reg M-B against the M-C tables: Wish and Strength Sap get more PP
        let mb = r#"[{"table":"moves","id":433,"key":"strengthsap","field":"pp","base":5,"value":10},
            {"table":"moves","id":433,"key":"strengthsap","field":"max_pp","base":8,"value":12},
            {"table":"moves","id":506,"key":"wish","field":"pp","base":5,"value":10},
            {"table":"moves","id":506,"key":"wish","field":"max_pp","base":8,"value":12}]"#;
        let r = Ruleset::from_json(&with_overrides(mb, "[]")).unwrap();
        let wish = MoveId::from_id("wish").unwrap();
        assert_eq!(r.overrides.max_pp(wish), 12);
        assert_eq!(r.overrides.max_pp(MoveId::from_id("strengthsap").unwrap()), 12);
        assert_eq!(r.overrides.max_pp(MoveId::from_id("protect").unwrap()), MoveId::from_id("protect").unwrap().data().max_pp);
        let bp = r#"[{"table":"moves","id":506,"key":"wish","field":"base_power","base":0,"value":40}]"#;
        let e = Ruleset::from_json(&with_overrides(bp, "[]")).unwrap_err();
        assert!(e.contains("moves.base_power of wish") && e.contains("cannot apply"), "{}", e);
        let sp = r#"[{"table":"species","id":0,"key":"abomasnow","field":"base_stats","base":"x","value":"y"}]"#;
        assert!(Ruleset::from_json(&with_overrides(sp, "[]")).unwrap_err().contains("species.base_stats"));
        let stale = r#"[{"table":"moves","id":506,"key":"wish","field":"max_pp","base":16,"value":12}]"#;
        assert!(Ruleset::from_json(&with_overrides(stale, "[]")).unwrap_err().contains("base 16"));
        let pp = r#"[{"table":"moves","id":506,"key":"wish","field":"pp","base":5,"value":3}]"#;
        assert!(Ruleset::from_json(&with_overrides(pp, "[]")).unwrap_err().contains("Transform"));
        let e = Ruleset::from_json(&with_overrides("[]", r#"["TYPE_CHART differs"]"#)).unwrap_err();
        assert!(e.contains("TYPE_CHART"), "{}", e);
        // doubles plays it; the singles environment refuses it
        assert!(r.require(GameType::Doubles).is_ok());
        assert!(r.require(GameType::Singles).is_err());
    }

    #[test]
    fn files_made_against_other_tables_or_changed_handlers_are_refused() {
        let t = EMBEDDED[1].1.replace("\r\n", "\n");
        let ok = format!("\"tables_hash\": \"{}\"", TABLES_HASH);
        assert_eq!(t.matches(&ok).count(), 1, "the built-in file carries the compiled hash");
        let e = Ruleset::from_json(&t.replace(&ok, "\"tables_hash\": \"0123456789abcdef\"")).unwrap_err();
        assert!(e.contains("tables_hash 0123456789abcdef") && e.contains(TABLES_HASH), "{}", e);
        let e = Ruleset::from_json(&t.replace(&ok, "\"tables_x\": 0")).unwrap_err();
        assert!(e.contains("tables_hash"), "{}", e);
        let changed = t.replace("\"changed_handlers\": []", r#""changed_handlers": ["moves/wish condition.onResidual"]"#);
        let e = Ruleset::from_json(&changed).unwrap_err();
        assert!(e.contains("moves/wish condition.onResidual") && e.contains("REVIEWED_HANDLERS"), "{}", e);
        // the base format is checked with or without overrides
        let base = format!("\"format\": \"{}\",\n    \"mod\"", TABLES_FORMAT);
        assert_eq!(t.matches(&base).count(), 1);
        let e = Ruleset::from_json(&t.replace(&base, "\"format\": \"gen9championsbssregmb\",\n    \"mod\"")).unwrap_err();
        assert!(e.contains("overrides are against gen9championsbssregmb"), "{}", e);
    }

    #[test]
    fn overrides_reach_the_state() {
        use cg_engine::sim::outcome::Seeded;
        use cg_engine::sim::state::State;
        use cg_engine::sim::MonSpec;
        let mb = r#"[{"table":"moves","id":506,"key":"wish","field":"max_pp","base":8,"value":12}]"#;
        let r = Ruleset::from_json(&with_overrides(mb, "[]")).unwrap();
        let wish = MoveId::from_id("wish").unwrap();
        let spec = MonSpec {
            species: SpeciesId::from_id("primarina").unwrap(),
            ability: AbilityId::from_id("torrent").unwrap(),
            item: ItemId::NONE,
            moves: [wish, MoveId::from_id("moonblast").unwrap(), MoveId::NONE, MoveId::NONE],
            nmoves: 2,
            nature: 0,
            evs: [0; 6],
            gender: 2,
        };
        let team = [spec; 6];
        let pp = |s: &State| (s.sides[1].mons[2].base_moves[0].max_pp, s.sides[1].mons[2].moves[0].pp, s.sides[1].mons[2].moves[1].max_pp);
        let moon = MoveId::from_id("moonblast").unwrap().data().max_pp;
        let d = State::start_doubles_under([&team, &team], [[0, 1, 2, 3]; 2], &mut Seeded::new(1), None, &r.overrides).unwrap();
        assert_eq!(pp(&d), (12, 12, moon));
        let d = State::start_doubles([&team, &team], [[0, 1, 2, 3]; 2], &mut Seeded::new(1), None).unwrap();
        assert_eq!(pp(&d), (8, 8, moon));
        let s = State::start_under([&team, &team], [[0, 1, 2]; 2], &mut Seeded::new(1), None, &r.overrides).unwrap();
        assert_eq!(pp(&s), (12, 12, moon));
    }

    #[test]
    fn team_problems() {
        let r = Ruleset::load(DEFAULT_SINGLES).unwrap();
        let set = |sp: &str, item: &str, ab: &str, moves: &str, evs: &str| {
            format!(r#"{{"species":"{}","item":"{}","ability":"{}","moves":[{}],"nature":"Adamant","evs":{{{}}},"gender":"M"}}"#, sp, item, ab, moves, evs)
        };
        let ok = [
            set("Garchomp", "Choice Scarf", "Rough Skin", r#""Earthquake","Dragon Claw""#, r#""atk":32,"spe":32,"hp":2"#),
            set("Gholdengo", "Leftovers", "Good as Gold", r#""Make It Rain","Shadow Ball""#, ""),
            set("Primarina", "Sitrus Berry", "Torrent", r#""Moonblast""#, ""),
            set("Cinderace", "Life Orb", "Blaze", r#""Pyro Ball""#, ""),
            set("Mamoswine", "Focus Sash", "Oblivious", r#""Icicle Crash""#, ""),
            set("Golisopod", "Golisopite", "Emergency Exit", r#""First Impression""#, ""),
        ];
        let team = |v: &[String]| Json::parse(&format!("[{}]", v.join(","))).unwrap();
        assert_eq!(r.check_team(&team(&ok)), vec![]);
        let kinds = |v: &[String]| r.check_team(&team(v)).into_iter().map(|p| p.kind).collect::<Vec<_>>();
        let mut t = ok.to_vec();
        t[1] = set("Garchomp", "Leftovers", "Rough Skin", r#""Earthquake","Earthquake""#, r#""atk":33,"def":34"#);
        assert_eq!(kinds(&t), ["duplicate move", "stat points per stat", "stat points per stat", "stat points total", "species clause"]);
        t = ok.to_vec();
        t[2] = set("Primarina", "Choice Scarf", "Levitate", r#""Spore""#, "");
        // Spore is a status move under a Choice Scarf: a coherence warning besides the errors
        assert_eq!(kinds(&t), ["ability not of species", "move not learnable", crate::coherence::K_CHOICE_STATUS, "item clause"]);
        t = ok.to_vec();
        t[3] = set("Meloetta-Pirouette", "Leftovers", "Serene Grace", r#""Notamove""#, "");
        assert_eq!(kinds(&t), ["species not legal", "move unknown", "item clause"]);
        assert_eq!(kinds(&ok[..5]), ["team size"]);
        // coherence warnings (crate::coherence) come with the set's problems and do not reject the
        // team
        t = ok.to_vec();
        t[0] = set("Garchomp", "Choice Scarf", "Rough Skin", r#""Earthquake","Dragon Claw","Stealth Rock","Stone Edge""#, r#""atk":32,"spe":32,"hp":2"#);
        t[1] = set("Gholdengo", "Leftovers", "Good as Gold", r#""Make It Rain","Shadow Ball","Nasty Plot","Recover""#, r#""spa":32,"spe":32,"hp":2"#);
        // an Adamant Gholdengo with special moves only: Attack raised for nothing, Sp. Atk lowered
        assert_eq!(kinds(&t), [crate::coherence::K_CHOICE_STATUS, crate::coherence::K_RAISES_UNUSED, crate::coherence::K_LOWERS_ONLY]);
        assert!(r.check_team(&team(&t)).iter().all(Problem::is_warning));
        assert_eq!(r.team_error(&team(&t)), None);
        assert!(r.check_team(&team(&t))[0].msg.starts_with("garchomp "));
    }
}
