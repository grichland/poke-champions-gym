//! Two open observations compared by column: the name of each differing column (`array.column`), and
//! whether a difference is one the builder's table says a value set by a rule reaches
//! (`ingest::build::EXEMPT_TABLE`).

use ingest::build::{Fill, EXEMPT_TABLE};
use obs::doubles::layout::Col;
use obs::doubles::open::{DOpen, ACTION, ACTION_COLS, ARRAYS, CONTEXT_COLS, FIELD_COLS, LAST, LAST_COLS, POS, POS_COLS, ROW, ROW_COLS};

/// The column table and row width of an array (by its index in `ARRAYS`), when it has one.
fn table(k: usize) -> Option<(&'static [Col], usize)> {
    match k {
        0 => Some((ROW_COLS, ROW)),
        2 => Some((FIELD_COLS, usize::MAX)),
        3 => Some((POS_COLS, POS)),
        5 => Some((LAST_COLS, LAST)),
        7 => Some((CONTEXT_COLS, usize::MAX)),
        8 => Some((ACTION_COLS, ACTION)),
        _ => None,
    }
}

/// `array.column` of flat index `i` of array `k` (the array's name alone for one without columns).
pub fn column_name(k: usize, i: usize) -> String {
    let name = ARRAYS[k].name;
    match table(k) {
        Some((cols, w)) => {
            let at = if w == usize::MAX { i } else { i % w };
            match cols.iter().find(|c| (c.offset..c.offset + c.size).contains(&at)) {
                Some(c) => format!("{}.{}", name, c.name),
                None => name.to_string(),
            }
        }
        None => name.to_string(),
    }
}

/// Every differing (array index, flat index) of two observations, f32 compared by bits.
pub fn differing(a: &DOpen, b: &DOpen) -> Vec<(usize, usize)> {
    let (x, y) = (a.view(), b.view());
    let mut out = Vec::new();
    let f = |k: usize, p: &[f32], q: &[f32], out: &mut Vec<(usize, usize)>| out.extend(p.iter().zip(q).enumerate().filter(|(_, (u, v))| u.to_bits() != v.to_bits()).map(|(i, _)| (k, i)));
    let n = |k: usize, p: &[i32], q: &[i32], out: &mut Vec<(usize, usize)>| out.extend(p.iter().zip(q).enumerate().filter(|(_, (u, v))| u != v).map(|(i, _)| (k, i)));
    f(0, x.rows, y.rows, &mut out);
    n(1, x.row_ids, y.row_ids, &mut out);
    f(2, x.field, y.field, &mut out);
    f(3, x.positions, y.positions, &mut out);
    n(4, x.pos_rows, y.pos_rows, &mut out);
    f(5, x.last, y.last, &mut out);
    n(6, x.last_ids, y.last_ids, &mut out);
    f(7, x.context, y.context, &mut out);
    f(8, x.actions, y.actions, &mut out);
    n(9, x.action_ids, y.action_ids, &mut out);
    out.extend(x.pair_mask.iter().zip(y.pair_mask).enumerate().filter(|(_, (u, v))| u != v).map(|(i, _)| (10, i)));
    out
}

/// The distinct names of the differing columns, in array order.
pub fn differing_columns(a: &DOpen, b: &DOpen) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for (k, i) in differing(a, b) {
        let c = column_name(k, i);
        if !v.contains(&c) {
            v.push(c);
        }
    }
    v
}

/// The rule of `fills` whose row of the builder's exempt table reaches column `col`, if any.
pub fn exempt_rule(fills: &[Fill], col: &str) -> Option<&'static str> {
    fills.iter().find_map(|f| EXEMPT_TABLE.iter().find(|e| e.rule == f.rule && e.columns.contains(&col)).map(|e| e.rule))
}
