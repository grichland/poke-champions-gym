//! The generated layout: totals, no overlap, every element owned by exactly one feature, constants
//! agree with the CSV.

use obs::layout::*;
use obs::Block;

fn len(b: Block) -> usize {
    match b {
        Block::Row => ROW_LEN,
        Block::RowIds => ROWIDS_LEN,
        Block::Field => FIELD_LEN,
        Block::Last => LAST_LEN,
        Block::LastIds => LASTIDS_LEN,
        Block::Mask => MASK_LEN,
        Block::Table => TABLE_LEN,
    }
}

#[test]
fn totals_match_the_csv() {
    // Reg M-D revived three volatile bits (60 -> 63): every row column after F3-5 moved by 3
    assert_eq!((ROW_LEN, ROWIDS_LEN, FIELD_LEN, LAST_LEN, LASTIDS_LEN, MASK_LEN), (312, 8, 86, 45, 4, 14));
    assert_eq!(FEATURES.len(), 211);
    assert_eq!((F3_5, F3_5_LEN, F3_6_1), (47, 63, 110));
    assert_eq!((MOVE_BASE, MOVE_STRIDE), (128, 42));
    assert_eq!(MOVE_BASE + 4 * MOVE_STRIDE, F9_1_1);
    assert_eq!(F3_5_LEN, obs::vols::N_VOLS);
    assert_eq!(FEATURES.iter().filter(|f| f.missing).count(), 38);
    // the addendum appended to each block: what was there keeps its offset
    assert_eq!((F9_1_2, F6_3, F9_1_11, F3_14), (297, 298, 311, 7));
    assert_eq!((G9_3_2, G1_2_3, G3_6_5), (67, 68, 85));
    assert_eq!((L3_2, L4_1_1, L4_1_14, L4_2_1, L4_2_14), (16, 17, 30, 31, 44));
}

#[test]
fn every_element_has_exactly_one_feature() {
    for b in [Block::Row, Block::RowIds, Block::Field, Block::Last, Block::LastIds, Block::Mask] {
        let mut owner: Vec<Option<&str>> = vec![None; len(b)];
        for f in FEATURES.iter().filter(|f| f.block == b) {
            let starts: Vec<usize> = if f.slot { (0..4).map(|s| MOVE_BASE + MOVE_STRIDE * s + f.offset).collect() } else { vec![f.offset] };
            // a move-slot float block repeats by stride; an id list of 4 is contiguous
            let span = if f.slot { f.size } else { f.size * f.repeats };
            for s in starts {
                for i in s..s + span {
                    assert!(i < owner.len(), "{} past the end of {:?}", f.id, b);
                    assert!(owner[i].is_none(), "{} overlaps {:?} at {:?}[{}]", f.id, owner[i], b, i);
                    owner[i] = Some(f.id);
                }
            }
        }
        let free: Vec<usize> = owner.iter().enumerate().filter(|(_, o)| o.is_none()).map(|(i, _)| i).collect();
        assert!(free.is_empty(), "{:?}: unassigned {:?}", b, free);
    }
}

#[test]
fn ids_are_unique_and_csv_rows_parse() {
    let mut ids: Vec<&str> = FEATURES.iter().map(|f| f.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), FEATURES.len());
    let csv = include_str!("../features_proposed.csv");
    let lines: Vec<&str> = csv.lines().skip(1).filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), FEATURES.len());
    for (l, f) in lines.iter().zip(FEATURES.iter()) {
        assert!(l.starts_with(&format!("{},{},", f.id, f.name)), "{} vs {}", l, f.id);
    }
}

#[test]
fn ranges_are_ordered() {
    for f in FEATURES.iter() {
        assert!(f.lo < f.hi, "{}", f.id);
        // a feature that can be unknown is -1 then
        assert_eq!(f.missing, f.lo == -1.0 && !f.scale.contains("-1..1"), "{}", f.id);
    }
}
