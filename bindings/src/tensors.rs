//! The observation for Python: writes into caller-provided writable buffers (numpy arrays, or
//! `memoryview`s over `bytearray`s), so nothing is copied per element. The Python layer
//! (`champions_gym.obs`) allocates them and names the result.

use env::observe::{ObsBatch, ObsOptions, ROWS_LEN, ROW_IDS_LEN};
use env::OppSet;
use obs::layout::{Feature, FEATURES, MOVE_BASE, MOVE_STRIDE};
use obs::{vocab, Block, FIELD, LAST, LAST_IDS, MASK, N_ROWS, OPP_ACTIONS, PREVIEW, ROW, ROW_IDS};
use pyo3::buffer::{Element, PyBuffer};
use pyo3::prelude::*;

use super::err;

/// A writable C-contiguous buffer of `T` with `len` elements.
pub fn writable<T: Element>(obj: &Bound<'_, PyAny>, name: &str, len: usize) -> PyResult<PyBuffer<T>> {
    let b = PyBuffer::<T>::get(obj).map_err(|e| err(format!("{}: {}", name, e)))?;
    if b.readonly() {
        return Err(err(format!("{}: buffer is read-only", name)));
    }
    if !b.is_c_contiguous() {
        return Err(err(format!("{}: buffer is not C-contiguous", name)));
    }
    if b.item_count() != len {
        return Err(err(format!("{}: {} elements, need {}", name, b.item_count(), len)));
    }
    Ok(b)
}

/// The buffer's elements as a mutable slice.
///
/// # Safety
/// The buffer must stay alive and unaliased while the slice is used.
pub unsafe fn slice_mut<'a, T: Element>(b: &'a PyBuffer<T>) -> &'a mut [T] {
    std::slice::from_raw_parts_mut(b.buf_ptr() as *mut T, b.item_count())
}

/// Refuses buffers that overlap (the same array passed twice).
pub fn disjoint(spans: &[(&str, usize, usize)]) -> PyResult<()> {
    for (i, a) in spans.iter().enumerate() {
        for b in &spans[i + 1..] {
            if a.2 > 0 && b.2 > 0 && a.1 < b.1 + b.2 && b.1 < a.1 + a.2 {
                return Err(err(format!("{} and {} share memory", a.0, b.0)));
            }
        }
    }
    Ok(())
}

/// The (name, start address, length in bytes) of a buffer, for `disjoint`.
pub fn span<T: Element>(name: &'static str, b: &PyBuffer<T>) -> (&'static str, usize, usize) {
    (name, b.buf_ptr() as usize, b.len_bytes())
}

/// The observation buffers of N entries, in this order: rows f32[N,6,312], row_ids i32[N,6,8], field
/// f32[N,86], last f32[N,45], last_ids i32[N,4], mask u8[N,14], opp_prior f32[N,14], opp_preview i32[N,6],
/// opp_preview_seen u8[N,6], seat u8[N], kind u8[N], decision i64[N].
pub const OBS_BUFFERS: usize = 12;

/// The batch buffers, checked; `set_fallbacks` (i32[N]) is the caller's or an owned scratch.
pub struct BatchBufs {
    rows: PyBuffer<f32>,
    row_ids: PyBuffer<i32>,
    field: PyBuffer<f32>,
    last: PyBuffer<f32>,
    last_ids: PyBuffer<i32>,
    mask: PyBuffer<u8>,
    opp_prior: PyBuffer<f32>,
    opp_preview: PyBuffer<i32>,
    opp_preview_seen: PyBuffer<u8>,
    seat: PyBuffer<u8>,
    kind: PyBuffer<u8>,
    decision: PyBuffer<i64>,
    fallbacks: Option<PyBuffer<i32>>,
    scratch: std::cell::UnsafeCell<Vec<i32>>,
}

// SAFETY: the buffers are only written through `out`, one call at a time.
unsafe impl Sync for BatchBufs {}

impl BatchBufs {
    /// Checks the twelve observation buffers (and `set_fallbacks`, when given) for `n` entries: each
    /// writable, C-contiguous, of its element type and length, and none overlapping another.
    pub fn get(n: usize, a: [&Bound<'_, PyAny>; OBS_BUFFERS], fallbacks: Option<&Bound<'_, PyAny>>) -> PyResult<BatchBufs> {
        let b = BatchBufs {
            rows: writable(a[0], "rows", n * ROWS_LEN)?,
            row_ids: writable(a[1], "row_ids", n * ROW_IDS_LEN)?,
            field: writable(a[2], "field", n * FIELD)?,
            last: writable(a[3], "last", n * LAST)?,
            last_ids: writable(a[4], "last_ids", n * LAST_IDS)?,
            mask: writable(a[5], "mask", n * MASK)?,
            opp_prior: writable(a[6], "opp_prior", n * OPP_ACTIONS)?,
            opp_preview: writable(a[7], "opp_preview", n * PREVIEW)?,
            opp_preview_seen: writable(a[8], "opp_preview_seen", n * PREVIEW)?,
            seat: writable(a[9], "seat", n)?,
            kind: writable(a[10], "kind", n)?,
            decision: writable(a[11], "decision", n)?,
            fallbacks: fallbacks.map(|f| writable(f, "set_fallbacks", n)).transpose()?,
            scratch: std::cell::UnsafeCell::new(vec![0; n]),
        };
        let mut spans = vec![
            span("rows", &b.rows),
            span("row_ids", &b.row_ids),
            span("field", &b.field),
            span("last", &b.last),
            span("last_ids", &b.last_ids),
            span("mask", &b.mask),
            span("opp_prior", &b.opp_prior),
            span("opp_preview", &b.opp_preview),
            span("opp_preview_seen", &b.opp_preview_seen),
            span("seat", &b.seat),
            span("kind", &b.kind),
            span("decision", &b.decision),
        ];
        if let Some(f) = &b.fallbacks {
            spans.push(span("set_fallbacks", f));
        }
        disjoint(&spans)?;
        Ok(b)
    }

    /// # Safety
    /// As `slice_mut`: the buffers are held by `self` and were checked disjoint; one `out` at a time.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn out(&self) -> ObsBatch<'_> {
        ObsBatch {
            rows: slice_mut(&self.rows),
            row_ids: slice_mut(&self.row_ids),
            field: slice_mut(&self.field),
            last: slice_mut(&self.last),
            last_ids: slice_mut(&self.last_ids),
            mask: slice_mut(&self.mask),
            opp_prior: slice_mut(&self.opp_prior),
            opp_preview: slice_mut(&self.opp_preview),
            opp_preview_seen: slice_mut(&self.opp_preview_seen),
            seat: slice_mut(&self.seat),
            kind: slice_mut(&self.kind),
            decision: slice_mut(&self.decision),
            set_fallbacks: match &self.fallbacks {
                Some(f) => slice_mut(f),
                None => &mut *self.scratch.get(),
            },
        }
    }
}

/// A readable C-contiguous buffer of `T` with `len` elements, copied.
pub fn read_vec<T: Element + Copy>(py: Python<'_>, obj: &Bound<'_, PyAny>, name: &str, len: usize) -> PyResult<Vec<T>> {
    let b = PyBuffer::<T>::get(obj).map_err(|e| err(format!("{}: {}", name, e)))?;
    if b.item_count() != len {
        return Err(err(format!("{}: {} elements, need {}", name, b.item_count(), len)));
    }
    let s = b.as_slice(py).ok_or_else(|| err(format!("{}: buffer is not C-contiguous", name)))?;
    Ok(s.iter().map(|c| c.get()).collect())
}

/// `opp_sets` for `n` entries, copied: a sequence of six buffers (slot int8[n,3], moves int32[n,3,4], item
/// int32[n,3], ability int32[n,3], nature uint8[n,3], points uint8[n,3,6]), e.g. numpy arrays.
pub struct SetsOwned {
    /// Slot by token row, int8[n, 3] (-1: no set given).
    pub slot: Vec<i8>,
    /// Move ids, int32[n, 3, 4].
    pub moves: Vec<i32>,
    /// Item ids, int32[n, 3].
    pub item: Vec<i32>,
    /// Ability ids, int32[n, 3].
    pub ability: Vec<i32>,
    /// Nature indices, uint8[n, 3].
    pub nature: Vec<u8>,
    /// Stat points, uint8[n, 3, 6].
    pub points: Vec<u8>,
}

impl SetsOwned {
    /// Reads `opp_sets` for `n` entries from a sequence of six buffers.
    pub fn read(py: Python<'_>, t: &Bound<'_, PyAny>, n: usize) -> PyResult<SetsOwned> {
        let items: Vec<Bound<'_, PyAny>> = t.try_iter().and_then(|it| it.collect::<PyResult<Vec<_>>>()).map_err(|_| err("opp_sets: a sequence (slot, moves, item, ability, nature, points)"))?;
        if items.len() != 6 {
            return Err(err(format!("opp_sets: {} arrays, need 6 (slot, moves, item, ability, nature, points)", items.len())));
        }
        Ok(SetsOwned {
            slot: read_vec::<i8>(py, &items[0], "opp_sets slot (int8)", n * 3)?,
            moves: read_vec::<i32>(py, &items[1], "opp_sets moves (int32)", n * 12)?,
            item: read_vec::<i32>(py, &items[2], "opp_sets item (int32)", n * 3)?,
            ability: read_vec::<i32>(py, &items[3], "opp_sets ability (int32)", n * 3)?,
            nature: read_vec::<u8>(py, &items[4], "opp_sets nature (uint8)", n * 3)?,
            points: read_vec::<u8>(py, &items[5], "opp_sets points (uint8)", n * 18)?,
        })
    }

    /// The sets as the environment reads them.
    pub fn view(&self) -> env::OppSets<'_> {
        env::OppSets { slot: &self.slot, moves: &self.moves, item: &self.item, ability: &self.ability, nature: &self.nature, points: &self.points }
    }

    /// Entry `i`'s sets.
    pub fn game(&self, i: usize) -> OppSet {
        self.view().game(i)
    }
}

/// Observation options: `threads` (at least 1) and whether damage estimates are computed.
pub fn options(threads: usize, damage: bool) -> ObsOptions {
    ObsOptions { threads: threads.max(1), damage }
}

fn block_name(b: Block) -> &'static str {
    match b {
        Block::Row => "rows",
        Block::RowIds => "row_ids",
        Block::Field => "field",
        Block::Last => "last",
        Block::LastIds => "last_ids",
        Block::Mask => "mask",
        Block::Table => "table",
    }
}

/// The vocabulary an id feature indexes.
fn vocab_of(f: &Feature) -> Option<&'static str> {
    match f.id {
        "F1-3" | "L2-2.1" | "L2-2.2" => Some("species"),
        "F2-6" => Some("items"),
        "F2-7" => Some("abilities"),
        "F7-13" | "F3-14" | "L2-1.1" | "L2-1.2" => Some("moves"),
        _ => None,
    }
}

/// Every feature of the layout: (id, name, block, offset, size, repeats, slot, encoding, scale, lo, hi,
/// vocabulary, missing). `missing`: -1 in the player's view while unknown (its lo is then -1).
#[pyfunction]
pub fn features(py: Python<'_>) -> PyResult<Vec<Bound<'_, pyo3::types::PyTuple>>> {
    FEATURES
        .iter()
        .map(|f| {
            let head = (f.id, f.name, block_name(f.block), f.offset, f.size, f.repeats, f.slot, f.encoding, f.scale, f.lo, f.hi, vocab_of(f)).into_pyobject(py)?;
            let mut v: Vec<Bound<'_, PyAny>> = head.iter().collect();
            v.push(pyo3::types::PyBool::new(py, f.missing).to_owned().into_any());
            pyo3::types::PyTuple::new(py, v)
        })
        .collect()
}

/// Sizes the layout needs: vocabularies, shapes, move-slot placement.
#[pyfunction]
pub fn layout_sizes() -> Vec<(&'static str, usize)> {
    vec![
        ("species", vocab::SPECIES_VOCAB),
        ("moves", vocab::MOVE_VOCAB),
        ("items", vocab::ITEM_VOCAB),
        ("abilities", vocab::ABILITY_VOCAB),
        ("n_rows", N_ROWS),
        ("row", ROW),
        ("row_ids", ROW_IDS),
        ("field", FIELD),
        ("last", LAST),
        ("last_ids", LAST_IDS),
        ("mask", MASK),
        ("actions", obs::N_ACTIONS),
        ("opp_actions", env::N_OPP_ACTIONS),
        ("preview", PREVIEW),
        ("opp_set_rows", 3),
        ("natures", cg_engine::sim::data::NATURES.len()),
        ("move_base", MOVE_BASE),
        ("move_stride", MOVE_STRIDE),
    ]
}

/// Fills a writable uint8 buffer of species x moves (1 = the species can learn the move).
#[pyfunction]
pub fn learnset_into(table: &Bound<'_, PyAny>) -> PyResult<()> {
    let b = writable::<u8>(table, "table", vocab::SPECIES_VOCAB * vocab::MOVE_VOCAB)?;
    obs::learnset_table(unsafe { slice_mut(&b) });
    Ok(())
}
