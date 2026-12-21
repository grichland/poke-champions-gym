//! The doubles observation's columns (contracts/MODEL-DOUBLES.md): one table per float array, each column
//! with its name, width, value range and meaning. Offsets are constants; the contract's column list is
//! generated from these tables (`columns_markdown`).

/// The version of contracts/MODEL-DOUBLES.md these tables implement.
pub const CONTRACT_VERSION: &str = "0.3";

/// One column group of a float array.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Col {
    /// Column name as the contract lists it.
    pub name: &'static str,
    /// First index of the column on the array's last axis.
    pub offset: usize,
    /// Width in elements.
    pub size: usize,
    /// Lowest value the column takes.
    pub lo: f32,
    /// Highest value the column takes.
    pub hi: f32,
    /// What the column holds, as written into the contract.
    pub what: &'static str,
}

/// Defines offset constants in order, the table and its total width.
macro_rules! cols {
    ($table:ident, $len:ident; $($c:ident = $name:literal, $size:expr, $lo:expr, $hi:expr, $what:literal;)*) => {
        cols!(@at 0usize; $($c $size;)*);
        pub const $len: usize = 0 $(+ $size)*;
        pub static $table: &[Col] = &[$(Col { name: $name, offset: $c, size: $size, lo: $lo, hi: $hi, what: $what }),*];
    };
    (@at $at:expr; $c:ident $size:expr; $($rest:tt)*) => {
        pub const $c: usize = $at;
        cols!(@at $at + $size; $($rest)*);
    };
    (@at $at:expr;) => {};
}

/// Shown volatiles (`rows` R_VOLS), in this order: every condition the doubles view keeps on a Pokémon.
/// The last two are Commander's: Tatsugiri inside Dondozo (commanding) and that Dondozo (commanded).
pub const VOL_NAMES: [&str; 48] = [
    "aquaring", "attract", "charge", "confusion", "curse", "disable", "dragoncheer", "encore", "flashfire", "focusenergy",
    "gastroacid", "healblock", "imprison", "ingrain", "leechseed", "magnetrise", "mustrecharge", "octolock", "partiallytrapped",
    "powershift", "powertrick", "saltcure", "smackdown", "stockpile", "substitute", "syrupbomb", "taunt", "torment", "uproar",
    "yawn", "trapped", "protosynthesis", "quarkdrive", "banefulbunker", "beakblast", "destinybond", "electrify", "endure",
    "focuspunch", "followme", "helpinghand", "kingsshield", "protect", "ragepowder", "roost", "spikyshield",
    "commanding", "commanded",
];

/// Side conditions with a flag (`field` F_SIDE_OWN / F_SIDE_OPP), in this order.
pub const SIDE_FLAGS: [&str; 9] = ["reflect", "lightscreen", "auroraveil", "tailwind", "safeguard", "quickguard", "wideguard", "stealthrock", "stickyweb"];
/// Side conditions whose turns since they were seen are given, with the divisor.
pub const SIDE_TIMED: [(&str, f32); 5] = [("reflect", 8.0), ("lightscreen", 8.0), ("auroraveil", 8.0), ("tailwind", 4.0), ("safeguard", 5.0)];
/// Rooms and field effects with a flag and turns since seen / 5.
pub const ROOMS: [&str; 5] = ["trickroom", "gravity", "magicroom", "wonderroom", "fairylock"];
/// Weather one-hot: sun, rain, sand, snow (the strong weathers count as their kind).
pub const WEATHERS: [&[&str]; 4] = [&["sunnyday", "desolateland"], &["raindance", "primordialsea"], &["sandstorm"], &["snowscape", "hail"]];
/// Terrain one-hot, in this order.
pub const TERRAINS: [&str; 4] = ["electricterrain", "grassyterrain", "mistyterrain", "psychicterrain"];
/// Slot conditions per position (`positions` P_SLOT).
pub const SLOT_CONDS: [&str; 4] = ["wish", "futuremove", "healingwish", "revivalblessing"];
/// Non-volatile statuses for the status one-hot, in this order (`tox` is bad poisoning).
pub const STATUSES: [&str; 6] = ["brn", "frz", "par", "psn", "slp", "tox"];

/// Rows per decision: our six Pokémon (0..6), then the opponent's six (6..12).
pub const N_ROWS: usize = 12;
/// Field positions: our left and right, then the opponent's left and right.
pub const N_POS: usize = 4;
/// Actions per position (the width of the action mask).
pub const N_ACT: usize = 45;
/// Team-preview choices: 15 ways to bring four of six, times 6 lead pairs among the four.
pub const N_PREVIEW: usize = 90;
/// Id columns per row: species, form, item, ability, 4 moves, 3 possible abilities.
pub const ROW_IDS: usize = 11;
/// Id columns of the last-action block: move id, target row.
pub const LAST_IDS: usize = 2;
/// Id columns of the context block: acting row, the first position's move id, the first
/// position's switch-in row.
pub const CONTEXT_IDS: usize = 3;
/// Floats per move slot of `R_MOVES`.
pub const SLOT_W: usize = 27;

cols! { ROW_COLS, ROW;
    R_OWN = "own", 1, 0.0, 1.0, "1 for our rows (0..6), 0 for theirs";
    R_TYPES = "types", 18, 0.0, 1.0, "types as shown (multi-hot, engine type order); on the field the current types, else the form's";
    R_BASE = "base_stats", 6, 0.0, 1.0, "base stats of the shown form, hp atk def spa spd spe, /255";
    R_BROUGHT = "brought", 3, 0.0, 1.0, "one-hot: brought, not brought, unknown. Ours: picked at preview. Theirs: seen in play; not brought once four of theirs are seen";
    R_SLOT = "brought_slot", 4, 0.0, 1.0, "ours: one-hot brought slot s (switch action 40 + s); theirs 0";
    R_FIELD = "on_field", 3, 0.0, 1.0, "on the field, at the left position, at the right position";
    R_FAINTED = "fainted", 1, 0.0, 1.0, "fainted";
    R_HP = "hp", 1, 0.0, 1.0, "HP fraction: ours exact, theirs the shown whole percent / 100";
    R_STATUS = "status", 6, 0.0, 1.0, "one-hot brn frz par psn slp tox";
    R_STATS = "stats", 6, 0.0, 2.0, "ours: stats hp atk def spa spd spe / 400 (clip 2); theirs 0 (unknown)";
    R_BOOSTS = "boosts", 7, -1.0, 1.0, "stat stages atk def spa spd spe acc eva as log2(multiplier) / 2 (clip -1..1); 0 off the field";
    R_VOLS = "volatiles", 48, 0.0, 1.0, "shown volatiles (multi-hot, order VOL_NAMES); on the field only. commanding: a Tatsugiri inside its ally Dondozo (it cannot be hit and does not act); commanded: that Dondozo (+2 to five stats once, cannot switch out)";
    R_MEGA = "mega", 2, 0.0, 1.0, "is a Mega form now; Mega Evolution possible (ours: 1 or 0; theirs: 1 stone shown, 0.5 item unknown and the species has a Mega, else 0; 0 once its side has Mega Evolved)";
    R_KNOWN = "known", 3, 0.0, 1.0, "item known, item known to be gone or none, ability known";
    R_MOVES = "moves", 4 * SLOT_W, -1.5, 2.0, "4 move slots x 27 (layout below): known, pp fraction (PP left / the slot's maximum PP; 0 for theirs), power x hits / 150 (clip 2), accuracy (1 never misses), priority / 5, spread (hits more than one), category one-hot (3), type one-hot (18). Ours: the move slots; theirs: moves shown, in the order shown";
}

/// Offsets inside one move slot of `R_MOVES`: known flag.
pub const S_KNOWN: usize = 0;
/// PP left as a fraction of the slot's maximum.
pub const S_PP: usize = 1;
/// Base power.
pub const S_POWER: usize = 2;
/// Accuracy.
pub const S_ACC: usize = 3;
/// Priority.
pub const S_PRIO: usize = 4;
/// Spread-move flag.
pub const S_SPREAD: usize = 5;
/// Damage category one-hot (3 wide).
pub const S_CAT: usize = 6;
/// Move type one-hot.
pub const S_TYPE: usize = 9;

cols! { FIELD_COLS, FIELD;
    F_TURN = "turn", 1, 0.0, 1.0, "turn number / 30 (clip 1); 0 at preview";
    F_WEATHER = "weather", 4, 0.0, 1.0, "one-hot sun, rain, sand, snow";
    F_WEATHER_X = "weather_strong", 1, 0.0, 1.0, "the weather is Desolate Land, Primordial Sea or Delta Stream";
    F_WEATHER_T = "weather_turns", 1, 0.0, 1.0, "turns since the weather was seen to start / 8 (clip 1)";
    F_TERRAIN = "terrain", 4, 0.0, 1.0, "one-hot electric, grassy, misty, psychic";
    F_TERRAIN_T = "terrain_turns", 1, 0.0, 1.0, "turns since the terrain was seen to start / 8 (clip 1)";
    F_ROOMS = "rooms", 5, 0.0, 1.0, "Trick Room, Gravity, Magic Room, Wonder Room, Fairy Lock";
    F_ROOMS_T = "rooms_turns", 5, 0.0, 1.0, "turns since each of F_ROOMS was seen to start / 5 (clip 1)";
    F_SIDE_OWN = "side_own", 9, 0.0, 1.0, "our side: reflect, lightscreen, auroraveil, tailwind, safeguard, quickguard, wideguard, stealthrock, stickyweb";
    F_LAYERS_OWN = "layers_own", 2, 0.0, 1.0, "our side: Spikes layers / 3, Toxic Spikes layers / 2";
    F_TIMED_OWN = "turns_own", 5, 0.0, 1.0, "our side: turns since seen for reflect / 8, lightscreen / 8, auroraveil / 8, tailwind / 4, safeguard / 5 (clip 1)";
    F_SIDE_OPP = "side_opp", 9, 0.0, 1.0, "their side, as side_own";
    F_LAYERS_OPP = "layers_opp", 2, 0.0, 1.0, "their side, as layers_own";
    F_TIMED_OPP = "turns_opp", 5, 0.0, 1.0, "their side, as turns_own";
    F_MEGA = "mega_used", 2, 0.0, 1.0, "we have Mega Evolved; they have Mega Evolved";
    F_ALIVE = "alive", 2, 0.0, 1.0, "our brought not fainted / 4; theirs: 4 minus their fainted / 4";
    F_SEEN = "seen", 1, 0.0, 1.0, "how many of theirs have been seen / 4";
}

cols! { POS_COLS, POS;
    P_OCC = "occupied", 1, 0.0, 1.0, "a Pokémon not fainted stands here";
    P_SPEED = "speed", 2, 0.0, 4.0, "effective speed lowest, highest / 500 (clip 4): ours exact; theirs from no stat points and a lowering nature to all points and a raising nature, the highest x1.5 while no item is known";
    P_BEFORE = "before", 4, 0.0, 1.0, "surely moves before position j (j in positions order) at equal priority: speed ranges do not overlap, Trick Room counted";
    P_AFTER = "after", 4, 0.0, 1.0, "surely moves after position j at equal priority";
    P_SLOT = "slot_conditions", 4, 0.0, 1.0, "at this position: Wish, Future Sight / Doom Desire, Healing Wish, Revival Blessing";
    P_BEST = "best_hit", 4, 0.0, 2.0, "best known move on the opposing left and right positions: expected share of the target's current HP, then the most it can deal (clip 2)";
}

cols! { LAST_COLS, LAST;
    L_DID = "did", 4, 0.0, 1.0, "in the last completed turn: one-hot nothing shown, a move, came in by its side's choice, could not move";
    L_AIM = "aim", 3, 0.0, 1.0, "its move's target: itself, its ally, a foe";
    L_MEGA = "mega", 1, 0.0, 1.0, "it Mega Evolved in that turn";
}

cols! { CONTEXT_COLS, CONTEXT;
    C_KIND = "kind", 3, 0.0, 1.0, "one-hot preview, turn, replace";
    C_POS = "position", 2, 0.0, 1.0, "one-hot left, right: the position asked (0 0 at preview)";
    C_FIRST = "first_made", 1, 0.0, 1.0, "the right position is asked and the left one's choice of this turn is made";
    C_FIRST_KIND = "first_kind", 3, 0.0, 1.0, "the left choice as the engine plays it: one-hot move (a locked move at its real slot), switch, pass (no Pokémon, recharging, Struggle, a forced move outside its slots)";
    C_FIRST_SLOT = "first_slot", 4, 0.0, 1.0, "the left choice's move slot (one-hot)";
    C_FIRST_LOC = "first_target", 5, 0.0, 1.0, "the left choice's target location one-hot -2, -1, 0, +1, +2 (a locked move: the location it keeps)";
    C_FIRST_MEGA = "first_mega", 1, 0.0, 1.0, "the left choice Mega Evolves";
    C_FIRST_FILLED = "first_filled", 1, 0.0, 1.0, "the environment filled the left choice (a locked move, recharging, no Pokémon to command, the one replace choice left)";
    C_FIRST_SWITCH = "first_switch", 4, 0.0, 1.0, "the left choice's switch target, brought slot one-hot";
}

cols! { ACTION_COLS, ACTION;
    A_DMG = "damage", 3, 0.0, 2.0, "expected damage as a share of the target's current HP on the foe left, foe right, our ally (clip 2); 0 where the action does not hit it; a random-target move counts each foe at its chance";
    A_DMG_MAX = "damage_max", 3, 0.0, 2.0, "the most it can deal (highest roll, most hits, no accuracy), same layout";
    A_PRIO = "priority", 1, -1.5, 1.5, "the move's priority for this Pokémon (Prankster, Gale Wings, ...) / 5";
    A_ACC = "accuracy", 1, 0.0, 1.0, "the move's accuracy (1 never misses)";
    A_POWER = "power", 1, 0.0, 2.0, "base power x expected hits / 150 (clip 2)";
    A_CAT = "category", 3, 0.0, 1.0, "one-hot physical, special, status";
    A_TYPE = "type", 18, 0.0, 1.0, "one-hot type as used by this Pokémon (-ate abilities, Weather Ball, ...)";
    A_EFF = "effectiveness", 2, 0.0, 1.0, "type multiplier on the foe left, foe right / 4 (0 empty position or status move)";
    A_SPREAD = "spread", 1, 0.0, 1.0, "hits more than one Pokémon as things stand";
    A_AIM = "aim", 4, 0.0, 1.0, "one-hot: aimed at a foe, at its ally, at itself, no target chosen";
    A_MEGA = "mega", 1, 0.0, 1.0, "the action Mega Evolves (and is scored as the Mega form)";
    A_SW_OUT = "switch_hit", 2, 0.0, 2.0, "switch: the incoming Pokémon's best expected share on the foe left, right";
    A_SW_IN = "switch_taken", 2, 0.0, 2.0, "switch: the foe left's, right's best expected share on the incoming Pokémon (moves shown only)";
    A_SW_FAST = "switch_faster", 2, 0.0, 1.0, "switch: the incoming Pokémon surely outspeeds the foe left, right";
    A_SW_SLOW = "switch_slower", 2, 0.0, 1.0, "switch: the incoming Pokémon is surely outsped by the foe left, right";
}

/// One array of the observation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArraySpec {
    /// Array name, as the Python side keys it.
    pub name: &'static str,
    /// Shape of one decision.
    pub shape: &'static [usize],
    /// NumPy dtype name.
    pub dtype: &'static str,
    /// Lowest value.
    pub lo: f64,
    /// Highest value.
    pub hi: f64,
    /// What the array holds, as written into the contract.
    pub what: &'static str,
}

/// Every array of one decision, in the order of `DObsOut`. Id arrays give -1 for "none" where the column
/// is a row index; vocabulary ids reserve 0 as in the singles contract.
pub static ARRAYS: [ArraySpec; 12] = [
    ArraySpec { name: "rows", shape: &[N_ROWS, ROW], dtype: "float32", lo: -1.5, hi: 2.0, what: "one row per Pokémon: 0..6 ours, 6..12 theirs, each in roster (team preview) order" },
    ArraySpec { name: "row_ids", shape: &[N_ROWS, ROW_IDS], dtype: "int32", lo: 0.0, hi: 1e9, what: "per row: species, form, item, ability, 4 moves, 3 possible abilities" },
    ArraySpec { name: "field", shape: &[FIELD], dtype: "float32", lo: 0.0, hi: 1.0, what: "weather, terrain, rooms, both sides' conditions, turn" },
    ArraySpec { name: "positions", shape: &[N_POS, POS], dtype: "float32", lo: 0.0, hi: 4.0, what: "per position: ours left, ours right, theirs left, theirs right" },
    ArraySpec { name: "pos_rows", shape: &[N_POS], dtype: "int32", lo: -1.0, hi: 11.0, what: "the row standing at each position, -1 empty" },
    ArraySpec { name: "last", shape: &[N_ROWS, LAST], dtype: "float32", lo: 0.0, hi: 1.0, what: "per row: what it did in the last completed turn" },
    ArraySpec { name: "last_ids", shape: &[N_ROWS, LAST_IDS], dtype: "int32", lo: -1.0, hi: 1e9, what: "per row: the move id it used or could not use (0 none), its target's row (-1 none)" },
    ArraySpec { name: "context", shape: &[CONTEXT], dtype: "float32", lo: 0.0, hi: 1.0, what: "the decision: kind, position asked, the left position's choice already made" },
    ArraySpec { name: "context_ids", shape: &[CONTEXT_IDS], dtype: "int32", lo: -1.0, hi: 1e9, what: "acting row (-1 at preview), the left choice's move id (0 none), the left choice's switch-in row (-1 none)" },
    ArraySpec { name: "actions", shape: &[N_ACT, ACTION], dtype: "float32", lo: -1.5, hi: 2.0, what: "per turn action 0..45: estimates and facts for the asked position's Pokémon; 0 where the action is not legal" },
    ArraySpec { name: "action_ids", shape: &[N_ACT], dtype: "int32", lo: 0.0, hi: 1e9, what: "per turn action: the move id of its slot (0 for switch, pass and illegal actions)" },
    ArraySpec { name: "mask", shape: &[N_PREVIEW], dtype: "uint8", lo: 0.0, hi: 1.0, what: "legal actions, 1 = legal: turn and replace use 0..45, preview all 90" },
];

/// Columns of `row_ids`, `last_ids` and `context_ids` with the vocabulary each indexes ("row" for a row
/// index, -1 none).
pub static ID_COLS: [(&str, usize, &str, &str); 16] = [
    ("row_ids", 0, "species", "species brought to team preview"),
    ("row_ids", 1, "species", "form as shown now (Mega, other forms); the preview species until seen"),
    ("row_ids", 2, "items", "item: 0 unknown, 1 known to hold nothing"),
    ("row_ids", 3, "abilities", "ability: 0 unknown"),
    ("row_ids", 4, "moves", "move slot 0 (0 empty or unknown)"),
    ("row_ids", 5, "moves", "move slot 1"),
    ("row_ids", 6, "moves", "move slot 2"),
    ("row_ids", 7, "moves", "move slot 3"),
    ("row_ids", 8, "abilities", "possible ability 1 of the shown form (ours: the known one)"),
    ("row_ids", 9, "abilities", "possible ability 2 (0 none)"),
    ("row_ids", 10, "abilities", "possible ability 3 (0 none)"),
    ("last_ids", 0, "moves", "move used or not used in the last completed turn"),
    ("last_ids", 1, "row", "its target's row"),
    ("context_ids", 0, "row", "the acting Pokémon's row (the Pokémon at the asked position; -1 at preview or an empty position)"),
    ("context_ids", 1, "moves", "the left position's chosen move (0 none)"),
    ("context_ids", 2, "row", "the left position's switch-in (-1 none)"),
];

fn range(lo: f32, hi: f32) -> String {
    format!("{} .. {}", lo, hi)
}

/// The contract's generated column list (the text between its `columns:begin` and `columns:end` marks).
pub fn columns_markdown() -> String {
    let mut s = String::new();
    s.push_str("| Array | Shape | dtype | Range | Contents |\n|---|---|---|---|---|\n");
    for a in &ARRAYS {
        let shape: Vec<String> = a.shape.iter().map(|x| x.to_string()).collect();
        s.push_str(&format!("| `{}` | [{}] | {} | {} .. {} | {} |\n", a.name, shape.join(", "), a.dtype, a.lo, a.hi, a.what));
    }
    for (name, t) in all_tables() {
        s.push_str(&format!("\n`{}` columns (last axis):\n\n| Columns | Name | Range | Meaning |\n|---|---|---|---|\n", name));
        for c in t {
            let cols = if c.size == 1 { c.offset.to_string() } else { format!("{}–{}", c.offset, c.offset + c.size - 1) };
            s.push_str(&format!("| {} | `{}` | {} | {} |\n", cols, c.name, range(c.lo, c.hi), c.what));
        }
    }
    s.push_str("\nId columns:\n\n| Array | Column | Vocabulary | Meaning |\n|---|---|---|---|\n");
    for (a, i, v, w) in &ID_COLS {
        s.push_str(&format!("| `{}` | {} | {} | {} |\n", a, i, v, w));
    }
    s.push_str(&format!(
        "\nMove slot s of `rows` starts at column {} + {} s; inside a slot: known {}, pp {}, power {}, accuracy {}, priority {}, spread {}, category {}–{}, type {}–{}.\n",
        R_MOVES,
        SLOT_W,
        S_KNOWN,
        S_PP,
        S_POWER,
        S_ACC,
        S_PRIO,
        S_SPREAD,
        S_CAT,
        S_CAT + 2,
        S_TYPE,
        S_TYPE + 17
    ));
    let types: Vec<&str> = cg_engine::sim::data::ALL_TYPES[..18].iter().map(|t| t.id()).collect();
    s.push_str(&format!("\nType order (every type column): {}.\n", types.join(", ")));
    s.push_str(&format!("\nVolatile order (`rows` volatiles): {}.\n", VOL_NAMES.join(", ")));
    s
}

/// The six float tables: rows, field, positions, last, context, actions.
pub fn all_tables() -> [(&'static str, &'static [Col]); 6] {
    [("rows", ROW_COLS), ("field", FIELD_COLS), ("positions", POS_COLS), ("last", LAST_COLS), ("context", CONTEXT_COLS), ("actions", ACTION_COLS)]
}
