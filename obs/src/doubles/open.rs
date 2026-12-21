//! The perfect-information ("open") doubles observation of one seat (docs/doubles-interface.md section 3,
//! interface D2): both team sheets in full, the other side's choice of four only as far as it has been seen.
//! Written from the seat's open view (`DView::preview_open`) and its true options alone; the arrays of the
//! per-position contract (0.3) are written by the same code (`Ctx`), so the shared column tables keep their
//! names, offsets, widths and ranges. Rows gain `first_turn` and `protect_run`; `context` says the kind of
//! decision; `actions` are given for both own positions; `pair_mask` is the seat's legal pairs.

use super::layout as l;
use super::layout::{ArraySpec, Col};
use super::Ctx;
use crate::vocab;
use cg_engine::sim::doubles::DSideOptions;
use players::doubles::layout::{pair_mask, DKind, N_ACTIONS, N_PAIRS, N_TURN};
use players::doubles::view::{DView, ItemSeen, ROSTER};
use players::doubles::Decision;

/// The interface these tables implement.
pub const INTERFACE: &str = "D2";

/// Rows per observation: our six Pokémon, then the opponent's six.
pub const N_ROWS: usize = l::N_ROWS;
/// Field positions: our left and right, then the opponent's left and right.
pub const N_POS: usize = l::N_POS;
/// Single actions per position.
pub const N_ACT: usize = l::N_ACT;
/// Own positions that get an `actions` block.
pub const N_OWN: usize = 2;
/// Id columns per row.
pub const ROW_IDS: usize = l::ROW_IDS;
/// Id columns per row of `last_ids`.
pub const LAST_IDS: usize = l::LAST_IDS;
/// Floats in `field`.
pub const FIELD: usize = l::FIELD;
/// Floats per position in `positions`.
pub const POS: usize = l::POS;
/// Floats per row in `last`.
pub const LAST: usize = l::LAST;
/// Floats per action in `actions`.
pub const ACTION: usize = l::ACTION;
/// Row column: on the field, not fainted, and no move tried since it came in (`first_turn`).
pub const R_FIRST_TURN: usize = l::ROW;
/// Row column: protecting moves that worked in a row, as the engine counts them (`protect_run`).
pub const R_PROTECT_RUN: usize = l::ROW + 1;
/// Floats per row: the per-position contract's row plus the two open-only columns.
pub const ROW: usize = l::ROW + 2;
/// `context` column: the decision is a turn.
pub const C_TURN: usize = 0;
/// `context` column: a replace with the turn over (or before turn 1).
pub const C_REPLACE_END: usize = 1;
/// `context` column: a replace in the middle of a turn.
pub const C_REPLACE_MID: usize = 2;
/// Floats in `context`.
pub const CONTEXT: usize = 3;
/// The batch entry `kind` of a game kept after its end: every array and other entry 0.
pub const KIND_ENDED: u8 = 255;

macro_rules! table {
    ($($at:expr, $name:literal, $size:expr, $lo:expr, $hi:expr, $what:literal;)*) => {
        &[$(Col { name: $name, offset: $at, size: $size, lo: $lo, hi: $hi, what: $what }),*]
    };
}

/// Columns of `rows`.
pub static ROW_COLS: &[Col] = table! {
    l::R_OWN, "own", 1, 0.0, 1.0, "1 for our rows (0..6), 0 for theirs";
    l::R_TYPES, "types", 18, 0.0, 1.0, "types (multi-hot, engine type order); on the field the current types, else the form's";
    l::R_BASE, "base_stats", 6, 0.0, 1.0, "base stats of the current form, hp atk def spa spd spe, /255";
    l::R_BROUGHT, "brought", 3, 0.0, 1.0, "one-hot: brought, not brought, unknown. Ours: the truth. Theirs: brought once it has stood on the field; not brought once four of theirs have; unknown until then";
    l::R_SLOT, "brought_slot", 4, 0.0, 1.0, "ours: one-hot brought slot s (switch action 40 + s); theirs 0";
    l::R_FIELD, "on_field", 3, 0.0, 1.0, "on the field, at the left position, at the right position";
    l::R_FAINTED, "fainted", 1, 0.0, 1.0, "fainted";
    l::R_HP, "hp", 1, 0.0, 1.0, "HP fraction, exact";
    l::R_STATUS, "status", 6, 0.0, 1.0, "one-hot brn frz par psn slp tox";
    l::R_STATS, "stats", 6, 0.0, 2.0, "true stats hp atk def spa spd spe / 400 (clip 2)";
    l::R_BOOSTS, "boosts", 7, -1.0, 1.0, "stat stages atk def spa spd spe acc eva as log2(multiplier) / 2 (clip -1..1); 0 off the field";
    l::R_VOLS, "volatiles", 48, 0.0, 1.0, "volatiles (multi-hot, volatile order); on the field only. commanding: a Tatsugiri inside its ally Dondozo; commanded: that Dondozo";
    l::R_MEGA, "mega", 2, 0.0, 1.0, "is a Mega form now; can Mega Evolve (the game's flag, 0 once its side has Mega Evolved)";
    l::R_KNOWN, "known", 3, 0.0, 1.0, "item known (always 1), item gone or none, ability known (always 1)";
    l::R_MOVES, "moves", 4 * l::SLOT_W, -1.5, 2.0, "4 move slots x 27: known, pp fraction (PP left / the slot's maximum PP), power x hits / 150 (clip 2), accuracy (1 never misses), priority / 5, spread, category one-hot (3), type one-hot (18); the real moves in their slots";
    R_FIRST_TURN, "first_turn", 1, 0.0, 1.0, "on the field, not fainted, and no move tried since it came in (counted from its entry, whether or not it could act)";
    R_PROTECT_RUN, "protect_run", 1, 0.0, 1.0, "protecting moves that worked in a row as the engine counts them for the next one / 3 (clip 1); 0 when the next one is sure to work";
};

/// Columns of `field`.
pub static FIELD_COLS: &[Col] = table! {
    l::F_TURN, "turn", 1, 0.0, 1.0, "turn number / 30 (clip 1)";
    l::F_WEATHER, "weather", 4, 0.0, 1.0, "one-hot sun, rain, sand, snow";
    l::F_WEATHER_X, "weather_strong", 1, 0.0, 1.0, "the weather is Desolate Land, Primordial Sea or Delta Stream";
    l::F_WEATHER_T, "weather_turns", 1, 0.0, 1.0, "turns since the weather started / 8 (clip 1)";
    l::F_TERRAIN, "terrain", 4, 0.0, 1.0, "one-hot electric, grassy, misty, psychic";
    l::F_TERRAIN_T, "terrain_turns", 1, 0.0, 1.0, "turns since the terrain started / 8 (clip 1)";
    l::F_ROOMS, "rooms", 5, 0.0, 1.0, "Trick Room, Gravity, Magic Room, Wonder Room, Fairy Lock";
    l::F_ROOMS_T, "rooms_turns", 5, 0.0, 1.0, "turns since each of rooms started / 5 (clip 1)";
    l::F_SIDE_OWN, "side_own", 9, 0.0, 1.0, "our side: reflect, lightscreen, auroraveil, tailwind, safeguard, quickguard, wideguard, stealthrock, stickyweb";
    l::F_LAYERS_OWN, "layers_own", 2, 0.0, 1.0, "our side: Spikes layers / 3, Toxic Spikes layers / 2";
    l::F_TIMED_OWN, "turns_own", 5, 0.0, 1.0, "our side: turns since it started for reflect / 8, lightscreen / 8, auroraveil / 8, tailwind / 4, safeguard / 5 (clip 1)";
    l::F_SIDE_OPP, "side_opp", 9, 0.0, 1.0, "their side, as side_own";
    l::F_LAYERS_OPP, "layers_opp", 2, 0.0, 1.0, "their side, as layers_own";
    l::F_TIMED_OPP, "turns_opp", 5, 0.0, 1.0, "their side, as turns_own";
    l::F_MEGA, "mega_used", 2, 0.0, 1.0, "we have Mega Evolved; they have Mega Evolved";
    l::F_ALIVE, "alive", 2, 0.0, 1.0, "our brought not fainted / 4; theirs: 4 minus their fainted / 4";
    l::F_SEEN, "seen", 1, 0.0, 1.0, "how many of theirs have stood on the field / 4";
};

/// Columns of `positions`.
pub static POS_COLS: &[Col] = table! {
    l::P_OCC, "occupied", 1, 0.0, 1.0, "a Pokémon not fainted stands here";
    l::P_SPEED, "speed", 2, 0.0, 4.0, "effective speed / 500 (clip 4), the speed estimate over the true values: lowest equals highest";
    l::P_BEFORE, "before", 4, 0.0, 1.0, "moves before position j (positions order) at equal priority: strictly faster, Trick Room counted; a tie sets neither";
    l::P_AFTER, "after", 4, 0.0, 1.0, "moves after position j at equal priority";
    l::P_SLOT, "slot_conditions", 4, 0.0, 1.0, "at this position: Wish, Future Sight / Doom Desire, Healing Wish, Revival Blessing";
    l::P_BEST, "best_hit", 4, 0.0, 2.0, "best move on the opposing left and right positions over all its moves: expected share of the target's current HP, then the most it can deal (clip 2); no Mega Evolution of this turn counted";
};

/// Columns of `last`.
pub static LAST_COLS: &[Col] = table! {
    l::L_DID, "did", 4, 0.0, 1.0, "in the last completed turn: one-hot nothing, a move, came in by its side's choice, could not move";
    l::L_AIM, "aim", 3, 0.0, 1.0, "its move's target: itself, its ally, a foe";
    l::L_MEGA, "mega", 1, 0.0, 1.0, "it Mega Evolved in that turn";
};

/// Columns of `context`.
pub static CONTEXT_COLS: &[Col] = table! {
    C_TURN, "turn", 1, 0.0, 1.0, "the decision is a turn";
    C_REPLACE_END, "replace_end", 1, 0.0, 1.0, "a replace with the turn over (or before turn 1)";
    C_REPLACE_MID, "replace_mid", 1, 0.0, 1.0, "a replace in the middle of a turn: the rest of the turn is still to be played";
};

/// Inside one move slot of `rows` (slot s starts at `moves` + 27 s).
pub static SLOT_COLS: &[Col] = table! {
    l::S_KNOWN, "known", 1, 0.0, 1.0, "the slot holds a move";
    l::S_PP, "pp", 1, 0.0, 1.0, "PP left / the slot's maximum PP";
    l::S_POWER, "power", 1, 0.0, 2.0, "base power x hits / 150 (clip 2)";
    l::S_ACC, "accuracy", 1, 0.0, 1.0, "accuracy (1 never misses)";
    l::S_PRIO, "priority", 1, -1.5, 1.5, "priority / 5";
    l::S_SPREAD, "spread", 1, 0.0, 1.0, "hits more than one Pokémon";
    l::S_CAT, "category", 3, 0.0, 1.0, "one-hot physical, special, status";
    l::S_TYPE, "type", 18, 0.0, 1.0, "one-hot type (type order)";
};

/// Columns of `actions`.
pub static ACTION_COLS: &[Col] = table! {
    l::A_DMG, "damage", 3, 0.0, 2.0, "expected damage as a share of the target's current HP on the foe left, foe right, our ally (clip 2); 0 where the action does not hit it; a random-target move counts each foe at its chance";
    l::A_DMG_MAX, "damage_max", 3, 0.0, 2.0, "the most it can deal (highest roll, most hits, no accuracy), same layout";
    l::A_PRIO, "priority", 1, -1.5, 1.5, "the move's priority for this Pokémon (Prankster, Gale Wings, ...) / 5";
    l::A_ACC, "accuracy", 1, 0.0, 1.0, "the move's accuracy (1 never misses)";
    l::A_POWER, "power", 1, 0.0, 2.0, "base power x expected hits / 150 (clip 2)";
    l::A_CAT, "category", 3, 0.0, 1.0, "one-hot physical, special, status";
    l::A_TYPE, "type", 18, 0.0, 1.0, "one-hot type as used by this Pokémon (-ate abilities, Weather Ball, ...)";
    l::A_EFF, "effectiveness", 2, 0.0, 1.0, "type multiplier on the foe left, foe right / 4 (0 empty position or status move)";
    l::A_SPREAD, "spread", 1, 0.0, 1.0, "hits more than one Pokémon as things stand";
    l::A_AIM, "aim", 4, 0.0, 1.0, "one-hot: aimed at a foe, at its ally, at itself, no target chosen (a locked move: where the engine keeps it)";
    l::A_MEGA, "mega", 1, 0.0, 1.0, "the action Mega Evolves (and is scored as the Mega form)";
    l::A_SW_OUT, "switch_hit", 2, 0.0, 2.0, "switch: the incoming Pokémon's best expected share on the foe left, right";
    l::A_SW_IN, "switch_taken", 2, 0.0, 2.0, "switch: the foe left's, right's best expected share on the incoming Pokémon over all their moves";
    l::A_SW_FAST, "switch_faster", 2, 0.0, 1.0, "switch: the incoming Pokémon outspeeds the foe left, right";
    l::A_SW_SLOW, "switch_slower", 2, 0.0, 1.0, "switch: the incoming Pokémon is outsped by the foe left, right";
};

/// Every array of one observation, in the order of `DOpenOut`.
pub static ARRAYS: [ArraySpec; 11] = [
    ArraySpec { name: "rows", shape: &[N_ROWS, ROW], dtype: "float32", lo: -1.5, hi: 2.0, what: "one row per Pokémon: 0..6 ours, 6..12 theirs, each in roster (team preview) order" },
    ArraySpec { name: "row_ids", shape: &[N_ROWS, ROW_IDS], dtype: "int32", lo: 0.0, hi: 1e9, what: "per row: species, form, item, ability, 4 moves, the ability again, 0, 0" },
    ArraySpec { name: "field", shape: &[FIELD], dtype: "float32", lo: 0.0, hi: 1.0, what: "turn, weather, terrain, rooms, both sides' conditions" },
    ArraySpec { name: "positions", shape: &[N_POS, POS], dtype: "float32", lo: 0.0, hi: 4.0, what: "per position: ours left, ours right, theirs left, theirs right" },
    ArraySpec { name: "pos_rows", shape: &[N_POS], dtype: "int32", lo: -1.0, hi: 11.0, what: "the row standing at each position, -1 empty" },
    ArraySpec { name: "last", shape: &[N_ROWS, LAST], dtype: "float32", lo: 0.0, hi: 1.0, what: "per row: what it did in the last completed turn" },
    ArraySpec { name: "last_ids", shape: &[N_ROWS, LAST_IDS], dtype: "int32", lo: -1.0, hi: 1e9, what: "per row: the move id it used or could not use (0 none), its target's row (-1 none)" },
    ArraySpec { name: "context", shape: &[CONTEXT], dtype: "float32", lo: 0.0, hi: 1.0, what: "one-hot: a turn; a replace with the turn over; a replace in the middle of a turn" },
    ArraySpec { name: "actions", shape: &[N_OWN, N_ACT, ACTION], dtype: "float32", lo: -1.5, hi: 2.0, what: "per own position (left, right) and single action: estimates and facts; 0 where the action is in no legal pair" },
    ArraySpec { name: "action_ids", shape: &[N_OWN, N_ACT], dtype: "int32", lo: 0.0, hi: 1e9, what: "per own position and single action: the move id of its slot where its row is a move's (0 elsewhere)" },
    ArraySpec { name: "pair_mask", shape: &[N_ACT, N_ACT], dtype: "uint8", lo: 0.0, hi: 1.0, what: "this seat's legal pairs, left * 45 + right, 1 = legal" },
];

/// The per-observation entries of a batch, after the arrays.
pub static ENTRIES: [ArraySpec; 8] = [
    ArraySpec { name: "seat", shape: &[], dtype: "uint8", lo: 0.0, hi: 1.0, what: "whose observation this is" },
    ArraySpec { name: "kind", shape: &[], dtype: "uint8", lo: 1.0, hi: 255.0, what: "1 turn, 2 replace: the decision the game waits on; 255 a game kept after its end (every array and other entry 0)" },
    ArraySpec { name: "slot", shape: &[], dtype: "int32", lo: 0.0, hi: 2147483647.0, what: "the game's index in the environment it came from" },
    ArraySpec { name: "episode", shape: &[], dtype: "uint64", lo: 0.0, hi: 1.8446744073709552e19, what: "which game of that slot" },
    ArraySpec { name: "decision", shape: &[], dtype: "int64", lo: 0.0, hi: 9.223372036854776e18, what: "decisions asked in this game before this one, both seats together" },
    ArraySpec { name: "turn", shape: &[], dtype: "uint16", lo: 0.0, hi: 65535.0, what: "the game turn (field holds it scaled)" },
    ArraySpec { name: "pending", shape: &[], dtype: "uint8", lo: 0.0, hi: 1.0, what: "1 when this is the seat the game waits on" },
    ArraySpec { name: "has_decision", shape: &[], dtype: "uint8", lo: 0.0, hi: 1.0, what: "1 when pair_mask holds two or more pairs" },
];

/// Columns of `row_ids` and `last_ids` with the vocabulary each indexes ("row" for a row index, -1 none).
pub static ID_COLS: [(&str, usize, &str, &str); 13] = [
    ("row_ids", 0, "species", "species brought to team preview"),
    ("row_ids", 1, "species", "form now (Mega, other forms)"),
    ("row_ids", 2, "items", "item (1 holds nothing)"),
    ("row_ids", 3, "abilities", "ability"),
    ("row_ids", 4, "moves", "move slot 0 (0 empty)"),
    ("row_ids", 5, "moves", "move slot 1"),
    ("row_ids", 6, "moves", "move slot 2"),
    ("row_ids", 7, "moves", "move slot 3"),
    ("row_ids", 8, "abilities", "the ability"),
    ("row_ids", 9, "abilities", "0"),
    ("row_ids", 10, "abilities", "0"),
    ("last_ids", 0, "moves", "move used or not used in the last completed turn"),
    ("last_ids", 1, "row", "its target's row"),
];

/// The five float tables of the observation and `context`: rows, field, positions, last, context, actions.
pub fn all_tables() -> [(&'static str, &'static [Col]); 6] {
    [("rows", ROW_COLS), ("field", FIELD_COLS), ("positions", POS_COLS), ("last", LAST_COLS), ("context", CONTEXT_COLS), ("actions", ACTION_COLS)]
}

/// Vocabulary sizes by name ("row": the rows `last_ids` column 1 indexes).
pub fn vocab_sizes() -> [(&'static str, usize); 5] {
    [("species", vocab::SPECIES_VOCAB), ("moves", vocab::MOVE_VOCAB), ("items", vocab::ITEM_VOCAB), ("abilities", vocab::ABILITY_VOCAB), ("row", N_ROWS)]
}

/// The canonical text the spec's hash is taken over: the interface, every array and entry with shape, type
/// and range, the column tables (names, offsets, widths, ranges), the columns inside a move slot, the id
/// columns, the vocabulary sizes, the type order and the volatile order. No descriptions; numbers in one
/// fixed format.
pub fn canonical_text() -> String {
    let n = |x: f64| format!("{:.6}", x);
    let mut s = format!("interface {}\n", INTERFACE);
    for a in ARRAYS.iter().chain(ENTRIES.iter()) {
        let shape: Vec<String> = a.shape.iter().map(|x| x.to_string()).collect();
        s.push_str(&format!("array {} [{}] {} {} {}\n", a.name, shape.join(","), a.dtype, n(a.lo), n(a.hi)));
    }
    for (name, t) in all_tables() {
        for c in t {
            s.push_str(&format!("column {} {} {} {} {} {}\n", name, c.name, c.offset, c.size, n(c.lo as f64), n(c.hi as f64)));
        }
    }
    s.push_str(&format!("move_slot width {}\n", l::SLOT_W));
    for c in SLOT_COLS {
        s.push_str(&format!("move_slot {} {} {} {} {}\n", c.name, c.offset, c.size, n(c.lo as f64), n(c.hi as f64)));
    }
    for (a, i, v, _) in &ID_COLS {
        s.push_str(&format!("id {} {} {}\n", a, i, v));
    }
    for (v, size) in vocab_sizes() {
        s.push_str(&format!("vocab {} {}\n", v, size));
    }
    let types: Vec<&str> = cg_engine::sim::data::ALL_TYPES[..18].iter().map(|t| t.id()).collect();
    s.push_str(&format!("types {}\n", types.join(",")));
    s.push_str(&format!("volatiles {}\n", l::VOL_NAMES.join(",")));
    s
}

/// 64-bit FNV-1a of `canonical_text`, lower-case hex.
pub fn spec_hash() -> String {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in canonical_text().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("{:016x}", h)
}

/// The generated part of `contracts/MODEL-DOUBLES-OPEN.md`: arrays and batch entries, every column table,
/// the id columns, the move slot layout, the type and volatile orders and the spec's hash.
pub fn columns_markdown() -> String {
    let range = |lo: f64, hi: f64| format!("{} .. {}", lo, hi);
    let mut s = String::new();
    s.push_str("| Array | Shape | dtype | Range | Contents |\n|---|---|---|---|---|\n");
    for a in &ARRAYS {
        let shape: Vec<String> = a.shape.iter().map(|x| x.to_string()).collect();
        s.push_str(&format!("| `{}` | [{}] | {} | {} | {} |\n", a.name, shape.join(", "), a.dtype, range(a.lo, a.hi), a.what));
    }
    s.push_str("\nBatch entries (one per observation, after the arrays):\n\n| Entry | dtype | Range | Contents |\n|---|---|---|---|\n");
    for a in &ENTRIES {
        s.push_str(&format!("| `{}` | {} | {} | {} |\n", a.name, a.dtype, range(a.lo, a.hi), a.what));
    }
    for (name, t) in all_tables() {
        s.push_str(&format!("\n`{}` columns (last axis):\n\n| Columns | Name | Range | Meaning |\n|---|---|---|---|\n", name));
        for c in t {
            let cols = if c.size == 1 { c.offset.to_string() } else { format!("{}–{}", c.offset, c.offset + c.size - 1) };
            s.push_str(&format!("| {} | `{}` | {} | {} |\n", cols, c.name, range(c.lo as f64, c.hi as f64), c.what));
        }
    }
    s.push_str("\nId columns:\n\n| Array | Column | Vocabulary | Meaning |\n|---|---|---|---|\n");
    for (a, i, v, w) in &ID_COLS {
        s.push_str(&format!("| `{}` | {} | {} | {} |\n", a, i, v, w));
    }
    s.push_str("\nVocabulary sizes: ");
    let sizes: Vec<String> = vocab_sizes().iter().map(|(v, n)| format!("{} {}", v, n)).collect();
    s.push_str(&sizes.join(", "));
    s.push_str(".\n");
    s.push_str(&format!(
        "\nMove slot columns (move slot s of `rows` starts at column {} + {} s; offsets inside the slot):\n\n| Columns | Name | Range | Meaning |\n|---|---|---|---|\n",
        l::R_MOVES,
        l::SLOT_W
    ));
    for c in SLOT_COLS {
        let cols = if c.size == 1 { c.offset.to_string() } else { format!("{}–{}", c.offset, c.offset + c.size - 1) };
        s.push_str(&format!("| {} | `{}` | {} | {} |\n", cols, c.name, range(c.lo as f64, c.hi as f64), c.what));
    }
    let types: Vec<&str> = cg_engine::sim::data::ALL_TYPES[..18].iter().map(|t| t.id()).collect();
    s.push_str(&format!("\nType order (every type column): {}.\n", types.join(", ")));
    s.push_str(&format!("\nVolatile order (`rows` volatiles): {}.\n", l::VOL_NAMES.join(", ")));
    s.push_str(&format!("\nInterface {}, spec hash `{}`.\n", INTERFACE, spec_hash()));
    s
}

// ------------------------------------------------------------------ arrays

/// One observation's arrays (C layout, in the order of `ARRAYS`); each field is the array of the
/// same name there.
#[repr(C)]
#[derive(Clone, Debug, PartialEq)]
pub struct DOpen {
    pub rows: [[f32; ROW]; N_ROWS],
    pub row_ids: [[i32; ROW_IDS]; N_ROWS],
    pub field: [f32; FIELD],
    pub positions: [[f32; POS]; N_POS],
    pub pos_rows: [i32; N_POS],
    pub last: [[f32; LAST]; N_ROWS],
    pub last_ids: [[i32; LAST_IDS]; N_ROWS],
    pub context: [f32; CONTEXT],
    pub actions: [[[f32; ACTION]; N_ACT]; N_OWN],
    pub action_ids: [[i32; N_ACT]; N_OWN],
    pub pair_mask: [[u8; N_ACT]; N_ACT],
}

impl Default for DOpen {
    fn default() -> Self {
        DOpen {
            rows: [[0.0; ROW]; N_ROWS],
            row_ids: [[0; ROW_IDS]; N_ROWS],
            field: [0.0; FIELD],
            positions: [[0.0; POS]; N_POS],
            pos_rows: [0; N_POS],
            last: [[0.0; LAST]; N_ROWS],
            last_ids: [[0; LAST_IDS]; N_ROWS],
            context: [0.0; CONTEXT],
            actions: [[[0.0; ACTION]; N_ACT]; N_OWN],
            action_ids: [[0; N_ACT]; N_OWN],
            pair_mask: [[0; N_ACT]; N_ACT],
        }
    }
}

/// The arrays of one observation as flat slices (e.g. one entry of a batch), each field the array
/// of the same name in `ARRAYS`.
pub struct DOpenOut<'a> {
    pub rows: &'a mut [f32],
    pub row_ids: &'a mut [i32],
    pub field: &'a mut [f32],
    pub positions: &'a mut [f32],
    pub pos_rows: &'a mut [i32],
    pub last: &'a mut [f32],
    pub last_ids: &'a mut [i32],
    pub context: &'a mut [f32],
    pub actions: &'a mut [f32],
    pub action_ids: &'a mut [i32],
    pub pair_mask: &'a mut [u8],
}

/// The same, read only (`check`).
#[derive(Clone, Copy)]
pub struct DOpenRef<'a> {
    pub rows: &'a [f32],
    pub row_ids: &'a [i32],
    pub field: &'a [f32],
    pub positions: &'a [f32],
    pub pos_rows: &'a [i32],
    pub last: &'a [f32],
    pub last_ids: &'a [i32],
    pub context: &'a [f32],
    pub actions: &'a [f32],
    pub action_ids: &'a [i32],
    pub pair_mask: &'a [u8],
}

/// Elements per observation of each array, in the order of `ARRAYS`.
pub const LENS: [usize; 11] = [
    N_ROWS * ROW,
    N_ROWS * ROW_IDS,
    FIELD,
    N_POS * POS,
    N_POS,
    N_ROWS * LAST,
    N_ROWS * LAST_IDS,
    CONTEXT,
    N_OWN * N_ACT * ACTION,
    N_OWN * N_ACT,
    N_PAIRS,
];

impl DOpen {
    /// Borrows the arrays as flat mutable slices.
    pub fn out(&mut self) -> DOpenOut<'_> {
        DOpenOut {
            rows: self.rows.as_flattened_mut(),
            row_ids: self.row_ids.as_flattened_mut(),
            field: &mut self.field,
            positions: self.positions.as_flattened_mut(),
            pos_rows: &mut self.pos_rows,
            last: self.last.as_flattened_mut(),
            last_ids: self.last_ids.as_flattened_mut(),
            context: &mut self.context,
            actions: self.actions.as_flattened_mut().as_flattened_mut(),
            action_ids: self.action_ids.as_flattened_mut(),
            pair_mask: self.pair_mask.as_flattened_mut(),
        }
    }

    /// Borrows the arrays as flat read-only slices.
    pub fn view(&self) -> DOpenRef<'_> {
        DOpenRef {
            rows: self.rows.as_flattened(),
            row_ids: self.row_ids.as_flattened(),
            field: &self.field,
            positions: self.positions.as_flattened(),
            pos_rows: &self.pos_rows,
            last: self.last.as_flattened(),
            last_ids: self.last_ids.as_flattened(),
            context: &self.context,
            actions: self.actions.as_flattened().as_flattened(),
            action_ids: self.action_ids.as_flattened(),
            pair_mask: self.pair_mask.as_flattened(),
        }
    }
}

/// The per-observation entries of a batch; each field is the entry of the same name in `ENTRIES`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenEntries {
    pub seat: u8,
    pub kind: u8,
    pub slot: i32,
    pub episode: u64,
    pub decision: i64,
    pub turn: u16,
    pub pending: u8,
    pub has_decision: u8,
}

/// The kind of decision a game waits on, as `context` gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenKind {
    /// A turn.
    Turn,
    /// A replace with the turn over (or before turn 1).
    ReplaceEnd,
    /// A replace in the middle of a turn.
    ReplaceMid,
}

impl OpenKind {
    /// The batch entry `kind`: 1 turn, 2 replace.
    pub fn code(self) -> u8 {
        match self {
            OpenKind::Turn => 1,
            _ => 2,
        }
    }
    /// Its column of `context`.
    pub fn column(self) -> usize {
        match self {
            OpenKind::Turn => C_TURN,
            OpenKind::ReplaceEnd => C_REPLACE_END,
            OpenKind::ReplaceMid => C_REPLACE_MID,
        }
    }
}

// ------------------------------------------------------------------ the writer

#[inline]
fn b01(x: bool) -> f32 {
    x as u8 as f32
}

/// The single actions of own position `pos` that appear in some legal pair (the other position's
/// choice not counted).
pub fn in_some_pair(pm: &[bool; N_PAIRS], pos: usize) -> [bool; N_TURN] {
    std::array::from_fn(|a| if pos == 0 { pm[a * N_TURN..(a + 1) * N_TURN].iter().any(|x| *x) } else { (0..N_TURN).any(|x| pm[x * N_TURN + a]) })
}

/// Fills `o` for the seat whose open view is `v`, with that seat's true options `side` and the kind of the
/// decision the game waits on. Reads nothing else. Panics when `open_ready(v)` fails or a length is not
/// `LENS`'s (callers that must not panic check both first).
pub fn observe_open_into(v: &DView, side: &DSideOptions, kind: OpenKind, o: DOpenOut<'_>) {
    assert!(v.open, "the open observation needs an open view");
    let lens = [o.rows.len(), o.row_ids.len(), o.field.len(), o.positions.len(), o.pos_rows.len(), o.last.len(), o.last_ids.len(), o.context.len(), o.actions.len(), o.action_ids.len(), o.pair_mask.len()];
    assert_eq!(lens, LENS, "open observation lengths");
    o.rows.fill(0.0);
    o.row_ids.fill(0);
    o.field.fill(0.0);
    o.positions.fill(0.0);
    o.pos_rows.fill(-1);
    o.last.fill(0.0);
    o.last_ids.fill(0);
    o.context.fill(0.0);
    o.actions.fill(0.0);
    o.action_ids.fill(0);
    let c = Ctx::new(v);
    for r in 0..N_ROWS {
        let row = &mut o.rows[r * ROW..(r + 1) * ROW];
        c.row(r, &mut row[..l::ROW], &mut o.row_ids[r * ROW_IDS..(r + 1) * ROW_IDS]);
        let m = &v.sides[r / ROSTER].mons[r % ROSTER];
        row[R_FIRST_TURN] = b01(m.first_turn);
        row[R_PROTECT_RUN] = (m.protect_run as f32 / 3.0).min(1.0);
        c.last(r, &mut o.last[r * LAST..(r + 1) * LAST], &mut o.last_ids[r * LAST_IDS..(r + 1) * LAST_IDS]);
    }
    c.field(o.field);
    for p in 0..N_POS {
        o.pos_rows[p] = c.pos_row[p].map_or(-1, |r| r as i32);
    }
    c.positions(o.positions);
    o.context[kind.column()] = 1.0;
    let pm = pair_mask(side);
    for (x, &y) in o.pair_mask.iter_mut().zip(pm.iter()) {
        *x = y as u8;
    }
    let dk = if kind == OpenKind::Turn { DKind::Turn } else { DKind::Replace };
    for p in 0..N_OWN {
        let mut mask = [false; N_ACTIONS];
        mask[..N_TURN].copy_from_slice(&in_some_pair(&pm, p));
        let po = &side.pos[p];
        let d = Decision { kind: dk, pos: p as u8, mask: &mask, partner: None, forced: po.struggle || po.forced.is_some() };
        let w = N_ACT * ACTION;
        c.actions(&d, &mut o.actions[p * w..(p + 1) * w], &mut o.action_ids[p * N_ACT..(p + 1) * N_ACT]);
    }
}

/// `observe_open_into` into an owned observation.
pub fn observe_open(v: &DView, side: &DSideOptions, kind: OpenKind, out: &mut DOpen) {
    observe_open_into(v, side, kind, out.out());
}

/// What the writer asserts of a view, as an error: an open view that knows every item.
pub fn open_ready(v: &DView) -> Result<(), String> {
    if !v.open {
        return Err("not an open view".into());
    }
    match (0..N_ROWS).find(|&r| v.sides[r / ROSTER].mons[r % ROSTER].item == ItemSeen::Unknown) {
        Some(r) => Err(format!("row {} has an unknown item", r)),
        None => Ok(()),
    }
}

// ------------------------------------------------------------------ the check

fn col_of(t: &[Col], i: usize) -> &Col {
    t.iter().find(|c| (c.offset..c.offset + c.size).contains(&i)).expect("a column")
}

fn group(t: &[Col], name: &str) -> (usize, usize) {
    let c = t.iter().find(|c| c.name == name).expect("a column");
    (c.offset, c.size)
}

/// Checks one observation and its entries against this file; the first array that fails, by name.
pub fn check(o: DOpenRef<'_>, e: &OpenEntries) -> Result<(), String> {
    let lens = [o.rows.len(), o.row_ids.len(), o.field.len(), o.positions.len(), o.pos_rows.len(), o.last.len(), o.last_ids.len(), o.context.len(), o.actions.len(), o.action_ids.len(), o.pair_mask.len()];
    for (k, (&n, &want)) in lens.iter().zip(LENS.iter()).enumerate() {
        if n != want {
            return Err(format!("{}: {} elements, need {}", ARRAYS[k].name, n, want));
        }
    }
    if e.kind == KIND_ENDED {
        let floats = [("rows", o.rows), ("field", o.field), ("positions", o.positions), ("last", o.last), ("context", o.context), ("actions", o.actions)];
        for (name, a) in floats {
            if a.iter().any(|x| x.to_bits() != 0) {
                return Err(format!("{}: not zero for kind 255", name));
            }
        }
        let ints = [("row_ids", o.row_ids), ("pos_rows", o.pos_rows), ("last_ids", o.last_ids), ("action_ids", o.action_ids)];
        for (name, a) in ints {
            if a.iter().any(|x| *x != 0) {
                return Err(format!("{}: not zero for kind 255", name));
            }
        }
        if o.pair_mask.iter().any(|x| *x != 0) {
            return Err("pair_mask: not zero for kind 255".into());
        }
        let z = OpenEntries { kind: KIND_ENDED, ..OpenEntries::default() };
        if *e != z {
            return Err(format!("entries: not zero for kind 255 ({:?})", e));
        }
        return Ok(());
    }
    if e.kind != 1 && e.kind != 2 {
        return Err(format!("kind: {} (1, 2 or 255)", e.kind));
    }
    if e.seat > 1 {
        return Err(format!("seat: {}", e.seat));
    }
    if e.pending > 1 || e.has_decision > 1 {
        return Err(format!("pending / has_decision: {} / {}", e.pending, e.has_decision));
    }
    if e.slot < 0 || e.decision < 0 {
        return Err(format!("slot / decision: {} / {}", e.slot, e.decision));
    }
    // every float finite and in its column's range
    let floats: [(&str, &[f32], &[Col], usize); 6] = [
        ("rows", o.rows, ROW_COLS, ROW),
        ("field", o.field, FIELD_COLS, FIELD),
        ("positions", o.positions, POS_COLS, POS),
        ("last", o.last, LAST_COLS, LAST),
        ("context", o.context, CONTEXT_COLS, CONTEXT),
        ("actions", o.actions, ACTION_COLS, ACTION),
    ];
    for (name, a, t, w) in floats {
        for (i, &x) in a.iter().enumerate() {
            let c = col_of(t, i % w);
            if !x.is_finite() || x < c.lo || x > c.hi {
                return Err(format!("{}: [{}] {} = {}", name, i, c.name, x));
            }
        }
    }
    // context agrees with kind
    let ctx = o.context;
    if ctx.iter().sum::<f32>() != 1.0 || ctx.iter().any(|&x| x != 0.0 && x != 1.0) {
        return Err(format!("context: {:?} is not one-hot", ctx));
    }
    let ok = if e.kind == 1 { ctx[C_TURN] == 1.0 } else { ctx[C_REPLACE_END] == 1.0 || ctx[C_REPLACE_MID] == 1.0 };
    if !ok {
        return Err(format!("context: {:?} for kind {}", ctx, e.kind));
    }
    if e.turn == 0 && e.kind != 2 {
        return Err("turn: 0 outside a replace".into());
    }
    let ft = e.turn.min(30) as f32 / 30.0;
    if (o.field[l::F_TURN] - ft).abs() > 1e-6 {
        return Err(format!("field: turn {} for the entry turn {}", o.field[l::F_TURN], e.turn));
    }
    // ids inside their vocabularies
    let within = |x: i32, lo: i32, hi: usize| x >= lo && (x as i64) < hi as i64;
    for r in 0..N_ROWS {
        let ids = &o.row_ids[r * ROW_IDS..(r + 1) * ROW_IDS];
        let ok = within(ids[0], 1, vocab::SPECIES_VOCAB)
            && within(ids[1], 1, vocab::SPECIES_VOCAB)
            && within(ids[2], 1, vocab::ITEM_VOCAB)
            && within(ids[3], 0, vocab::ABILITY_VOCAB)
            && ids[4..8].iter().all(|&m| within(m, 0, vocab::MOVE_VOCAB))
            && within(ids[8], 0, vocab::ABILITY_VOCAB);
        if !ok {
            return Err(format!("row_ids: row {} {:?}", r, ids));
        }
        if ids[9] != 0 || ids[10] != 0 {
            return Err(format!("row_ids: row {} possible abilities 2 and 3 not 0", r));
        }
        let li = &o.last_ids[r * LAST_IDS..(r + 1) * LAST_IDS];
        if !within(li[0], 0, vocab::MOVE_VOCAB) || !within(li[1], -1, N_ROWS) {
            return Err(format!("last_ids: row {} {:?}", r, li));
        }
    }
    if o.action_ids.iter().any(|&m| !within(m, 0, vocab::MOVE_VOCAB)) {
        return Err("action_ids: outside the move vocabulary".into());
    }
    // rows: groups, open-only facts
    let row = |r: usize| &o.rows[r * ROW..(r + 1) * ROW];
    let (brought, _) = group(ROW_COLS, "brought");
    let (slot, _) = group(ROW_COLS, "brought_slot");
    for r in 0..N_ROWS {
        let x = row(r);
        let s: f32 = x[brought..brought + 3].iter().sum();
        if s != 1.0 {
            return Err(format!("rows: row {} brought sums to {}", r, s));
        }
        if x[l::R_OWN] != b01(r < ROSTER) {
            return Err(format!("rows: row {} own = {}", r, x[l::R_OWN]));
        }
        if x[l::R_KNOWN] != 1.0 || x[l::R_KNOWN + 2] != 1.0 {
            return Err(format!("rows: row {} item or ability not known", r));
        }
        let mega = x[l::R_MEGA + 1];
        if mega != 0.0 && mega != 1.0 {
            return Err(format!("rows: row {} mega possible = {}", r, mega));
        }
        if r >= ROSTER && x[slot..slot + 4].iter().any(|&y| y != 0.0) {
            return Err(format!("rows: row {} (theirs) has a brought slot", r));
        }
    }
    // pos_rows and on_field agree
    for p in 0..N_POS {
        let x = o.pos_rows[p];
        let side = if p < 2 { 0..6 } else { 6..12 };
        if x != -1 && !side.contains(&x) {
            return Err(format!("pos_rows: [{}] = {}", p, x));
        }
        if x >= 0 {
            let f = &row(x as usize)[l::R_FIELD..l::R_FIELD + 3];
            if f[0] != 1.0 || f[1 + p % 2] != 1.0 {
                return Err(format!("pos_rows: [{}] = {} is not on the field there", p, x));
            }
        }
    }
    for r in 0..N_ROWS {
        let f = &row(r)[l::R_FIELD..l::R_FIELD + 3];
        if f[0] == 1.0 {
            let p = (r / ROSTER) * 2 + if f[2] == 1.0 { 1 } else { 0 };
            if o.pos_rows[p] != r as i32 {
                return Err(format!("pos_rows: row {} on the field is not at position {}", r, p));
            }
        }
    }
    // last: one did each
    for r in 0..N_ROWS {
        let s: f32 = o.last[r * LAST + l::L_DID..r * LAST + l::L_DID + 4].iter().sum();
        if s != 1.0 {
            return Err(format!("last: row {} did sums to {}", r, s));
        }
    }
    // positions: exact speeds
    for p in 0..N_POS {
        let x = &o.positions[p * POS..(p + 1) * POS];
        if x[l::P_SPEED] != x[l::P_SPEED + 1] {
            return Err(format!("positions: [{}] speed lowest {} highest {}", p, x[l::P_SPEED], x[l::P_SPEED + 1]));
        }
    }
    // pair_mask
    if o.pair_mask.iter().any(|&x| x > 1) {
        return Err("pair_mask: a value other than 0 and 1".into());
    }
    let count = o.pair_mask.iter().filter(|&&x| x == 1).count();
    if count == 0 {
        return Err("pair_mask: no legal pair".into());
    }
    if (e.has_decision == 1) != (count >= 2) {
        return Err(format!("has_decision: {} with {} legal pairs", e.has_decision, count));
    }
    if e.pending == 1 && e.has_decision != 1 {
        return Err("pending: the pending seat has no decision".into());
    }
    // actions only where the single action is in a legal pair; ids exactly on filled move rows
    let pm: [bool; N_PAIRS] = std::array::from_fn(|i| o.pair_mask[i] == 1);
    let (cat, _) = group(ACTION_COLS, "category");
    for p in 0..N_OWN {
        let legal = in_some_pair(&pm, p);
        for a in 0..N_ACT {
            let x = &o.actions[(p * N_ACT + a) * ACTION..(p * N_ACT + a + 1) * ACTION];
            let id = o.action_ids[p * N_ACT + a];
            if !legal[a] && (id != 0 || x.iter().any(|&y| y != 0.0)) {
                return Err(format!("actions: position {} action {} is in no legal pair but filled", p, a));
            }
            let move_row = a < 40 && x[cat..cat + 3].iter().sum::<f32>() == 1.0;
            if (id != 0) != move_row {
                return Err(format!("action_ids: position {} action {} id {} on a {} row", p, a, id, if move_row { "move" } else { "non-move" }));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_contiguous_and_match_the_arrays() {
        for (name, t) in all_tables() {
            let mut at = 0;
            for c in t {
                assert_eq!(c.offset, at, "{} {}", name, c.name);
                assert!(c.size > 0 && c.lo < c.hi);
                at += c.size;
            }
            let a = ARRAYS.iter().find(|a| a.name == name).unwrap();
            assert_eq!(*a.shape.last().unwrap(), at, "{} width", name);
        }
        for (a, &len) in ARRAYS.iter().zip(LENS.iter()) {
            assert_eq!(a.shape.iter().product::<usize>(), len, "{}", a.name);
        }
        assert_eq!((ROW, R_FIRST_TURN, R_PROTECT_RUN, CONTEXT), (219, 217, 218, 3));
        let mut at = 0;
        for c in SLOT_COLS {
            assert_eq!(c.offset, at, "move slot {}", c.name);
            at += c.size;
        }
        assert_eq!(at, l::SLOT_W);
    }

    #[test]
    fn an_all_zero_kind_255_passes_and_one_value_fails() {
        let mut o = DOpen::default();
        let e = OpenEntries { kind: 255, ..Default::default() };
        assert_eq!(check(o.view(), &e), Ok(()));
        o.rows[3][7] = 0.5;
        assert!(check(o.view(), &e).unwrap_err().starts_with("rows"));
        let o = DOpen::default();
        let e2 = OpenEntries { kind: 255, turn: 1, ..Default::default() };
        assert!(check(o.view(), &e2).unwrap_err().starts_with("entries"));
        let mut o = DOpen::default();
        o.pair_mask[44][44] = 1;
        assert!(check(o.view(), &e).unwrap_err().starts_with("pair_mask"));
    }

    #[test]
    fn the_hash_is_pinned() {
        // changes only with the interface: a new value means a new interface version
        assert_eq!(spec_hash(), "038f226ea13a1f6a", "{}", canonical_text());
    }
}
