//! The open (perfect-information) observation of per-seat games (`obs::doubles::open`,
//! `docs/doubles-interface.md` section 3 and `contracts/MODEL-DOUBLES-OPEN.md`): for each game the
//! pending seat's or a given seat's observation from its open view and true options, with the batch
//! entries, written into caller-provided flat arrays shaped [N, ...] on the environment's workers.
//! Nothing in the environment changes.

use super::{DSlot, DoublesEnv, MAX_UNASKED_RUN};
use crate::pool::{Chunks, Pool, Shards};
use obs::doubles::open::{observe_open_into, open_ready, DOpen, DOpenOut, OpenEntries, ARRAYS, KIND_ENDED, LENS};
use players::doubles::layout::pair_mask;

/// Every array of a batch: `obs::doubles::open::LENS[i]` elements per game for the eleven arrays,
/// then one value per game for each entry. The arrays and entries are named and laid out as in
/// `contracts/MODEL-DOUBLES-OPEN.md`.
pub struct DOpenBatch<'a> {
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
    pub seat: &'a mut [u8],
    pub kind: &'a mut [u8],
    pub slot: &'a mut [i32],
    pub episode: &'a mut [u64],
    pub decision: &'a mut [i64],
    pub turn: &'a mut [u16],
    pub pending: &'a mut [u8],
    pub has_decision: &'a mut [u8],
}

impl DOpenBatch<'_> {
    /// The games the arrays hold, checked against every length.
    pub fn games(&self) -> Result<usize, String> {
        let n = self.seat.len();
        let lens = [
            self.rows.len(),
            self.row_ids.len(),
            self.field.len(),
            self.positions.len(),
            self.pos_rows.len(),
            self.last.len(),
            self.last_ids.len(),
            self.context.len(),
            self.actions.len(),
            self.action_ids.len(),
            self.pair_mask.len(),
        ];
        for (i, (&l, &per)) in lens.iter().zip(LENS.iter()).enumerate() {
            if l != n * per {
                return Err(format!("observe_open: {} has {} elements, need {} x {}", ARRAYS[i].name, l, n, per));
            }
        }
        let entries = [
            ("kind", self.kind.len()),
            ("slot", self.slot.len()),
            ("episode", self.episode.len()),
            ("decision", self.decision.len()),
            ("turn", self.turn.len()),
            ("pending", self.pending.len()),
            ("has_decision", self.has_decision.len()),
        ];
        if let Some((name, l)) = entries.iter().find(|x| x.1 != n) {
            return Err(format!("observe_open: {} has {} entries, need {} (one per game, as seat)", name, l, n));
        }
        Ok(n)
    }

    /// Game `i`'s arrays (relative to this batch).
    pub(super) fn one(&mut self, i: usize) -> DOpenOut<'_> {
        let s = |k: usize| i * LENS[k]..(i + 1) * LENS[k];
        DOpenOut {
            rows: &mut self.rows[s(0)],
            row_ids: &mut self.row_ids[s(1)],
            field: &mut self.field[s(2)],
            positions: &mut self.positions[s(3)],
            pos_rows: &mut self.pos_rows[s(4)],
            last: &mut self.last[s(5)],
            last_ids: &mut self.last_ids[s(6)],
            context: &mut self.context[s(7)],
            actions: &mut self.actions[s(8)],
            action_ids: &mut self.action_ids[s(9)],
            pair_mask: &mut self.pair_mask[s(10)],
        }
    }

    pub(super) fn set(&mut self, i: usize, e: &OpenEntries) {
        self.seat[i] = e.seat;
        self.kind[i] = e.kind;
        self.slot[i] = e.slot;
        self.episode[i] = e.episode;
        self.decision[i] = e.decision;
        self.turn[i] = e.turn;
        self.pending[i] = e.pending;
        self.has_decision[i] = e.has_decision;
    }
}

/// Owned arrays for a batch of `n` games (tests and tools; Python passes its own), named as in
/// `DOpenBatch`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DOpenBufs {
    pub rows: Vec<f32>,
    pub row_ids: Vec<i32>,
    pub field: Vec<f32>,
    pub positions: Vec<f32>,
    pub pos_rows: Vec<i32>,
    pub last: Vec<f32>,
    pub last_ids: Vec<i32>,
    pub context: Vec<f32>,
    pub actions: Vec<f32>,
    pub action_ids: Vec<i32>,
    pub pair_mask: Vec<u8>,
    pub seat: Vec<u8>,
    pub kind: Vec<u8>,
    pub slot: Vec<i32>,
    pub episode: Vec<u64>,
    pub decision: Vec<i64>,
    pub turn: Vec<u16>,
    pub pending: Vec<u8>,
    pub has_decision: Vec<u8>,
}

impl DOpenBufs {
    /// Zeroed arrays for `n` games.
    pub fn new(n: usize) -> DOpenBufs {
        DOpenBufs {
            rows: vec![0.0; n * LENS[0]],
            row_ids: vec![0; n * LENS[1]],
            field: vec![0.0; n * LENS[2]],
            positions: vec![0.0; n * LENS[3]],
            pos_rows: vec![0; n * LENS[4]],
            last: vec![0.0; n * LENS[5]],
            last_ids: vec![0; n * LENS[6]],
            context: vec![0.0; n * LENS[7]],
            actions: vec![0.0; n * LENS[8]],
            action_ids: vec![0; n * LENS[9]],
            pair_mask: vec![0; n * LENS[10]],
            seat: vec![0; n],
            kind: vec![0; n],
            slot: vec![0; n],
            episode: vec![0; n],
            decision: vec![0; n],
            turn: vec![0; n],
            pending: vec![0; n],
            has_decision: vec![0; n],
        }
    }

    /// The arrays as a batch to write into.
    pub fn batch(&mut self) -> DOpenBatch<'_> {
        DOpenBatch {
            rows: &mut self.rows,
            row_ids: &mut self.row_ids,
            field: &mut self.field,
            positions: &mut self.positions,
            pos_rows: &mut self.pos_rows,
            last: &mut self.last,
            last_ids: &mut self.last_ids,
            context: &mut self.context,
            actions: &mut self.actions,
            action_ids: &mut self.action_ids,
            pair_mask: &mut self.pair_mask,
            seat: &mut self.seat,
            kind: &mut self.kind,
            slot: &mut self.slot,
            episode: &mut self.episode,
            decision: &mut self.decision,
            turn: &mut self.turn,
            pending: &mut self.pending,
            has_decision: &mut self.has_decision,
        }
    }

    /// Game `i`'s observation and entries.
    pub fn get(&self, i: usize) -> (DOpen, OpenEntries) {
        let mut o = DOpen::default();
        {
            let out = o.out();
            let s = |k: usize| i * LENS[k]..(i + 1) * LENS[k];
            out.rows.copy_from_slice(&self.rows[s(0)]);
            out.row_ids.copy_from_slice(&self.row_ids[s(1)]);
            out.field.copy_from_slice(&self.field[s(2)]);
            out.positions.copy_from_slice(&self.positions[s(3)]);
            out.pos_rows.copy_from_slice(&self.pos_rows[s(4)]);
            out.last.copy_from_slice(&self.last[s(5)]);
            out.last_ids.copy_from_slice(&self.last_ids[s(6)]);
            out.context.copy_from_slice(&self.context[s(7)]);
            out.actions.copy_from_slice(&self.actions[s(8)]);
            out.action_ids.copy_from_slice(&self.action_ids[s(9)]);
            out.pair_mask.copy_from_slice(&self.pair_mask[s(10)]);
        }
        let e = OpenEntries {
            seat: self.seat[i],
            kind: self.kind[i],
            slot: self.slot[i],
            episode: self.episode[i],
            decision: self.decision[i],
            turn: self.turn[i],
            pending: self.pending[i],
            has_decision: self.has_decision[i],
        };
        (o, e)
    }

    /// A hash of every array and entry (bit patterns of the floats).
    pub fn hash(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut eat = |x: u64| {
            h ^= x;
            h = h.wrapping_mul(0x100_0000_01b3);
        };
        for v in [&self.rows, &self.field, &self.positions, &self.last, &self.context, &self.actions] {
            v.iter().for_each(|x| eat(x.to_bits() as u64));
        }
        for v in [&self.row_ids, &self.pos_rows, &self.last_ids, &self.action_ids, &self.slot] {
            v.iter().for_each(|x| eat(*x as u32 as u64));
        }
        for v in [&self.pair_mask, &self.seat, &self.kind, &self.pending, &self.has_decision] {
            v.iter().for_each(|x| eat(*x as u64));
        }
        self.episode.iter().for_each(|x| eat(*x));
        self.decision.iter().for_each(|x| eat(*x as u64));
        self.turn.iter().for_each(|x| eat(*x as u64));
        h
    }
}

impl DSlot {
    /// Per-seat mode: whether `observe_open_into` can write `seat`'s observation without a panic
    /// (the writer's own conditions); an ended game always can.
    pub fn open_ready(&self, seat: usize) -> Result<(), String> {
        if self.ended {
            return Ok(());
        }
        let ov = self.open_views.as_ref().ok_or("no open views (a per-position game)")?;
        open_ready(&ov[seat])
    }

    /// Per-seat mode: `seat`'s open observation at the pending decision, and its batch entries. A
    /// game kept after its end (`keep_end`) gives the all-zero observation with `kind` 255 and
    /// every other entry 0.
    pub fn observe_open_into(&self, seat: usize, out: DOpenOut<'_>) -> OpenEntries {
        if self.ended {
            out.rows.fill(0.0);
            out.row_ids.fill(0);
            out.field.fill(0.0);
            out.positions.fill(0.0);
            out.pos_rows.fill(0);
            out.last.fill(0.0);
            out.last_ids.fill(0);
            out.context.fill(0.0);
            out.actions.fill(0.0);
            out.action_ids.fill(0);
            out.pair_mask.fill(0);
            return OpenEntries { kind: KIND_ENDED, ..OpenEntries::default() };
        }
        let ov = self.open_views.as_ref().expect("a per-seat game has open views");
        let v = &ov[seat];
        let t = &self.truth[seat];
        observe_open_into(v, t, self.open_kind(), out);
        let pairs = pair_mask(t).iter().filter(|x| **x).count();
        OpenEntries {
            seat: seat as u8,
            kind: self.pending.kind.code(),
            slot: self.index as i32,
            episode: self.episode,
            decision: self.decision as i64,
            turn: v.turn,
            pending: (seat == self.pending.seat as usize) as u8,
            has_decision: (pairs >= 2) as u8,
        }
    }

    /// `observe_open_into` into an owned observation.
    pub fn observe_open(&self, seat: usize, out: &mut DOpen) -> OpenEntries {
        self.observe_open_into(seat, out.out())
    }
}

impl DoublesEnv {
    /// Every game's open observation, for its pending seat (`seat` None) or for `seat` in every
    /// game, on `threads` threads of the environment's workers (None: all of them). Per-seat
    /// environments only. A game kept after its end gives `kind` 255 and zeros. The same for any
    /// thread count; nothing in the environment changes. Every check runs before the first write;
    /// after an `Err` the contents of `out` are undefined.
    pub fn observe_open(&self, seat: Option<u8>, out: DOpenBatch<'_>, threads: Option<usize>) -> Result<(), String> {
        if !self.per_seat() {
            return Err("observe_open: a per-position environment has no open observation (per_seat=True)".into());
        }
        if let Some(s) = seat.filter(|&s| s > 1) {
            return Err(format!("observe_open: seat {} (0 or 1)", s));
        }
        let n = out.games()?;
        if n != self.len() {
            return Err(format!("observe_open: arrays for {} games, the environment has {}", n, self.len()));
        }
        if let Some(g) = self.slots.iter().position(|s| s.stuck) {
            return Err(format!("observe_open: game {} is stuck: {} games in a row ended before any decision was asked", g, MAX_UNASKED_RUN));
        }
        // what the writer asserts, checked for every game before any is written: no panic on a
        // worker
        for (g, s) in self.slots.iter().enumerate() {
            let who = seat.unwrap_or(s.pending.seat) as usize;
            s.open_ready(who).map_err(|e| format!("observe_open: game {}: {}", g, e))?;
        }
        let threads = threads.unwrap_or_else(|| self.threads()).max(1);
        write_open(&self.slots, seat, out, self.workers.as_deref().filter(|_| threads > 1 && n >= 32), threads);
        Ok(())
    }
}

/// Writes every slot's open observation into `out` (checked by the caller: lengths, `open_ready`),
/// on `threads` threads of `pool` when given; the same for any thread count.
pub(super) fn write_open(slots: &[DSlot], seat: Option<u8>, mut out: DOpenBatch<'_>, pool: Option<&Pool>, threads: usize) {
    let n = slots.len();
    let fill = |a: usize, part: &mut DOpenBatch<'_>| {
        for i in 0..part.seat.len() {
            let s = &slots[a + i];
            let who = seat.unwrap_or(s.pending.seat) as usize;
            let e = s.observe_open_into(who, part.one(i));
            part.set(i, &e);
        }
    };
    let Some(pool) = pool else {
        fill(0, &mut out);
        return;
    };
    let ch = (n / (pool.threads() * 8)).clamp(8, 256);
    let chunks = Chunks::new(n.div_ceil(ch));
    let sh = (
        Shards::new(out.rows),
        Shards::new(out.row_ids),
        Shards::new(out.field),
        Shards::new(out.positions),
        Shards::new(out.pos_rows),
        Shards::new(out.last),
        Shards::new(out.last_ids),
        Shards::new(out.context),
        Shards::new(out.actions),
        Shards::new(out.action_ids),
        Shards::new(out.pair_mask),
    );
    let se = (
        Shards::new(out.seat),
        Shards::new(out.kind),
        Shards::new(out.slot),
        Shards::new(out.episode),
        Shards::new(out.decision),
        Shards::new(out.turn),
        Shards::new(out.pending),
        Shards::new(out.has_decision),
    );
    let job = |w: usize| {
        if w >= threads {
            return;
        }
        while let Some(c) = chunks.take() {
            let (a, b) = (c * ch, ((c + 1) * ch).min(n));
            let r = |k: usize| (a * LENS[k], b * LENS[k]);
            // each chunk is handed out once: these parts are this worker's alone
            let mut part = unsafe {
                DOpenBatch {
                    rows: sh.0.part(r(0).0, r(0).1),
                    row_ids: sh.1.part(r(1).0, r(1).1),
                    field: sh.2.part(r(2).0, r(2).1),
                    positions: sh.3.part(r(3).0, r(3).1),
                    pos_rows: sh.4.part(r(4).0, r(4).1),
                    last: sh.5.part(r(5).0, r(5).1),
                    last_ids: sh.6.part(r(6).0, r(6).1),
                    context: sh.7.part(r(7).0, r(7).1),
                    actions: sh.8.part(r(8).0, r(8).1),
                    action_ids: sh.9.part(r(9).0, r(9).1),
                    pair_mask: sh.10.part(r(10).0, r(10).1),
                    seat: se.0.part(a, b),
                    kind: se.1.part(a, b),
                    slot: se.2.part(a, b),
                    episode: se.3.part(a, b),
                    decision: se.4.part(a, b),
                    turn: se.5.part(a, b),
                    pending: se.6.part(a, b),
                    has_decision: se.7.part(a, b),
                }
            };
            fill(a, &mut part);
        }
    };
    pool.run(&job);
}
