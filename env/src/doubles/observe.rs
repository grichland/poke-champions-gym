//! The doubles observation for every pending decision (`contracts/MODEL-DOUBLES.md`):
//! `obs::doubles` per game, written into caller-provided flat arrays shaped [N, ...] on the
//! environment's workers; and the labels of an `act` (the action each decision took, and whether
//! the game refused it).

use super::{DKind, DPending, DSlot, DoublesEnv};
use crate::pool::{Chunks, Shards};
use cg_engine::sim::doubles::PosKind;
use cg_engine::sim::Kind;
use obs::doubles::{observe_doubles_into, DObs, DObsOut, First, LENS};
use players::doubles::Decision;

/// Every array of a batch: `obs::doubles::LENS[i]` elements per game for the twelve observation
/// arrays, then one entry per game for seat, kind, position and decision id. The arrays are named
/// and laid out as in `contracts/MODEL-DOUBLES.md` section 2.
pub struct DObsBatch<'a> {
    pub rows: &'a mut [f32],
    pub row_ids: &'a mut [i32],
    pub field: &'a mut [f32],
    pub positions: &'a mut [f32],
    pub pos_rows: &'a mut [i32],
    pub last: &'a mut [f32],
    pub last_ids: &'a mut [i32],
    pub context: &'a mut [f32],
    pub context_ids: &'a mut [i32],
    pub actions: &'a mut [f32],
    pub action_ids: &'a mut [i32],
    pub mask: &'a mut [u8],
    pub seat: &'a mut [u8],
    pub kind: &'a mut [u8],
    pub pos: &'a mut [u8],
    pub decision: &'a mut [i64],
}

impl DObsBatch<'_> {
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
            self.context_ids.len(),
            self.actions.len(),
            self.action_ids.len(),
            self.mask.len(),
        ];
        for (i, (&l, &per)) in lens.iter().zip(LENS.iter()).enumerate() {
            if l != n * per {
                return Err(format!("observe: {} has {} elements, need {} x {}", obs::doubles::layout::ARRAYS[i].name, l, n, per));
            }
        }
        if self.kind.len() != n || self.pos.len() != n || self.decision.len() != n {
            return Err(format!("observe: seat, kind, position and decision need {} entries each", n));
        }
        Ok(n)
    }

    /// Game `i`'s part (relative to this batch).
    fn one(&mut self, i: usize) -> DObsOut<'_> {
        let s = |k: usize| i * LENS[k]..(i + 1) * LENS[k];
        DObsOut {
            rows: &mut self.rows[s(0)],
            row_ids: &mut self.row_ids[s(1)],
            field: &mut self.field[s(2)],
            positions: &mut self.positions[s(3)],
            pos_rows: &mut self.pos_rows[s(4)],
            last: &mut self.last[s(5)],
            last_ids: &mut self.last_ids[s(6)],
            context: &mut self.context[s(7)],
            context_ids: &mut self.context_ids[s(8)],
            actions: &mut self.actions[s(9)],
            action_ids: &mut self.action_ids[s(10)],
            mask: &mut self.mask[s(11)],
        }
    }
}

/// Owned arrays for a batch of `n` games (benchmarks and tests; Python passes its own), named as in
/// `DObsBatch`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DObsBufs {
    pub rows: Vec<f32>,
    pub row_ids: Vec<i32>,
    pub field: Vec<f32>,
    pub positions: Vec<f32>,
    pub pos_rows: Vec<i32>,
    pub last: Vec<f32>,
    pub last_ids: Vec<i32>,
    pub context: Vec<f32>,
    pub context_ids: Vec<i32>,
    pub actions: Vec<f32>,
    pub action_ids: Vec<i32>,
    pub mask: Vec<u8>,
    pub seat: Vec<u8>,
    pub kind: Vec<u8>,
    pub pos: Vec<u8>,
    pub decision: Vec<i64>,
}

impl DObsBufs {
    /// Zeroed arrays for `n` games.
    pub fn new(n: usize) -> DObsBufs {
        DObsBufs {
            rows: vec![0.0; n * LENS[0]],
            row_ids: vec![0; n * LENS[1]],
            field: vec![0.0; n * LENS[2]],
            positions: vec![0.0; n * LENS[3]],
            pos_rows: vec![0; n * LENS[4]],
            last: vec![0.0; n * LENS[5]],
            last_ids: vec![0; n * LENS[6]],
            context: vec![0.0; n * LENS[7]],
            context_ids: vec![0; n * LENS[8]],
            actions: vec![0.0; n * LENS[9]],
            action_ids: vec![0; n * LENS[10]],
            mask: vec![0; n * LENS[11]],
            seat: vec![0; n],
            kind: vec![0; n],
            pos: vec![0; n],
            decision: vec![0; n],
        }
    }

    /// The arrays as a batch to write into.
    pub fn batch(&mut self) -> DObsBatch<'_> {
        DObsBatch {
            rows: &mut self.rows,
            row_ids: &mut self.row_ids,
            field: &mut self.field,
            positions: &mut self.positions,
            pos_rows: &mut self.pos_rows,
            last: &mut self.last,
            last_ids: &mut self.last_ids,
            context: &mut self.context,
            context_ids: &mut self.context_ids,
            actions: &mut self.actions,
            action_ids: &mut self.action_ids,
            mask: &mut self.mask,
            seat: &mut self.seat,
            kind: &mut self.kind,
            pos: &mut self.pos,
            decision: &mut self.decision,
        }
    }

    /// A hash of every array (bit patterns of the floats).
    pub fn hash(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut eat = |x: u64| {
            h ^= x;
            h = h.wrapping_mul(0x100_0000_01b3);
        };
        for v in [&self.rows, &self.field, &self.positions, &self.last, &self.context, &self.actions] {
            v.iter().for_each(|x| eat(x.to_bits() as u64));
        }
        for v in [&self.row_ids, &self.pos_rows, &self.last_ids, &self.context_ids, &self.action_ids] {
            v.iter().for_each(|x| eat(*x as u32 as u64));
        }
        for v in [&self.mask, &self.seat, &self.kind, &self.pos] {
            v.iter().for_each(|x| eat(*x as u64));
        }
        self.decision.iter().for_each(|x| eat(*x as u64));
        h
    }
}

/// The decision one `act` answered in a game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DLabel {
    /// the decision id the action answered (the observation's `decision`)
    pub decision: u64,
    /// the seat that decided
    pub seat: u8,
    /// the kind of decision
    pub kind: DKind,
    /// the position decided for, 0 left, 1 right (0 at preview)
    pub pos: u8,
    /// the action taken
    pub action: u16,
    /// the game refused the choice (a hidden trap or Imprison) and asks the seat again from its
    /// left position
    pub refused: bool,
}

impl DSlot {
    /// The left position's choice of this turn when the right one is asked after it.
    pub fn first_choice(&self) -> Option<First> {
        let p = self.pending;
        if p.kind == DKind::Preview || p.pos != 1 {
            return None;
        }
        let seat = p.seat as usize;
        let c = self.chosen[seat][0]?;
        let po = &self.opts[seat].pos[0];
        let action = self.told_action(seat, 0, c);
        let locked = po.kind == PosKind::Move && self.state.sides[seat].slot_at(0).map_or(false, |slot| self.state.locked_move((seat, slot)).is_some());
        let n = self.pos_mask(seat, 0).iter().filter(|x| **x).count();
        let filled = po.kind == PosKind::Pass || locked || (self.truth[seat].kind == Kind::Replace && n == 1);
        Some(First { action, filled })
    }

    /// The pending decision as the observation reads it.
    pub fn decision_view(&self) -> Decision<'_> {
        assert!(self.seat_mode.is_none(), "a per-seat game has no per-position decision view");
        let p = self.pending;
        let po = &self.opts[p.seat as usize].pos[(p.pos as usize).min(1)];
        let forced = p.kind == DKind::Turn && po.kind == PosKind::Move && (po.struggle || po.forced.is_some());
        Decision { kind: p.kind, pos: p.pos, mask: &self.mask, partner: self.partner(), forced }
    }

    /// The observation of the pending decision for the seat asked.
    pub fn observe_into(&self, out: DObsOut<'_>) {
        assert!(self.seat_mode.is_none(), "a per-seat game has no per-position observation");
        let seat = self.pending.seat as usize;
        observe_doubles_into(&self.views[seat], &self.decision_view(), self.first_choice(), out);
    }
}

impl DoublesEnv {
    /// Game g's observation for its pending seat (per-position mode only: panics in per-seat mode).
    pub fn observe_game(&self, g: usize, out: &mut DObs) {
        self.slots[g].observe_into(out.out());
    }

    /// Every game's observation for its pending seat, on `threads` threads of the environment's
    /// workers (None: all of them). The same for any thread count.
    pub fn observe_batch(&self, mut out: DObsBatch<'_>, threads: Option<usize>) -> Result<(), String> {
        if self.per_seat() {
            return Err("observe: a per-seat environment has no per-position observation".into());
        }
        let n = out.games()?;
        if n != self.len() {
            return Err(format!("observe: arrays for {} games, the environment has {}", n, self.len()));
        }
        let fill = |a: usize, part: &mut DObsBatch<'_>| {
            for i in 0..part.seat.len() {
                let s = &self.slots[a + i];
                let p: DPending = s.pending;
                part.seat[i] = p.seat;
                part.kind[i] = p.kind.code();
                part.pos[i] = p.pos;
                part.decision[i] = s.decision as i64;
                s.observe_into(part.one(i));
            }
        };
        let threads = threads.unwrap_or_else(|| self.threads()).max(1);
        let pool = self.workers.as_ref().filter(|_| threads > 1 && n >= 32);
        let Some(pool) = pool else {
            fill(0, &mut out);
            return Ok(());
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
            Shards::new(out.context_ids),
            Shards::new(out.actions),
            Shards::new(out.action_ids),
            Shards::new(out.mask),
        );
        let sh2 = (Shards::new(out.seat), Shards::new(out.kind), Shards::new(out.pos), Shards::new(out.decision));
        let job = |w: usize| {
            if w >= threads {
                return;
            }
            while let Some(c) = chunks.take() {
                let (a, b) = (c * ch, ((c + 1) * ch).min(n));
                let r = |k: usize| (a * LENS[k], b * LENS[k]);
                // each chunk is handed out once: these parts are this worker's alone
                let mut part = unsafe {
                    DObsBatch {
                        rows: sh.0.part(r(0).0, r(0).1),
                        row_ids: sh.1.part(r(1).0, r(1).1),
                        field: sh.2.part(r(2).0, r(2).1),
                        positions: sh.3.part(r(3).0, r(3).1),
                        pos_rows: sh.4.part(r(4).0, r(4).1),
                        last: sh.5.part(r(5).0, r(5).1),
                        last_ids: sh.6.part(r(6).0, r(6).1),
                        context: sh.7.part(r(7).0, r(7).1),
                        context_ids: sh.8.part(r(8).0, r(8).1),
                        actions: sh.9.part(r(9).0, r(9).1),
                        action_ids: sh.10.part(r(10).0, r(10).1),
                        mask: sh.11.part(r(11).0, r(11).1),
                        seat: sh2.0.part(a, b),
                        kind: sh2.1.part(a, b),
                        pos: sh2.2.part(a, b),
                        decision: sh2.3.part(a, b),
                    }
                };
                fill(a, &mut part);
            }
        };
        pool.run(&job);
        Ok(())
    }

    /// `act`, and per game the decision it answered and whether the game refused the action.
    pub fn act_labelled(&mut self, actions: &[u16], labels: &mut [DLabel]) -> Result<(), String> {
        let n = self.len();
        if labels.len() != n {
            return Err(format!("act: {} labels for {} games", labels.len(), n));
        }
        for (g, l) in labels.iter_mut().enumerate() {
            let s = &self.slots[g];
            *l = DLabel { decision: s.decision, seat: s.pending.seat, kind: s.pending.kind, pos: s.pending.pos, action: actions.get(g).copied().unwrap_or(0), refused: false };
        }
        self.act(actions)?;
        // per-seat mode offers only what the game accepts: nothing is refused
        let per_seat = self.per_seat();
        for (g, l) in labels.iter_mut().enumerate() {
            let s = &self.slots[g];
            // a refusal asks the same seat again from its left position (or its right one when the
            // left is filled) without playing a step; an accepted choice moves on to a later
            // position, seat or step
            l.refused = !per_seat && !self.results[g].done && l.kind != DKind::Preview && s.act_steps == 0 && s.pending.seat == l.seat && s.pending.pos <= l.pos && s.pending.kind == l.kind;
        }
        Ok(())
    }
}
