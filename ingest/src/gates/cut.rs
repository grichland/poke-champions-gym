//! A log cut at a decision: the lines up to the point where the decision is asked (`Decision::at_line`), read
//! again with the same picks, as a reader that sees the game only so far reads it. The cut read must give the
//! whole read's decisions up to that one, mark every member that came out as seen, and build at its last
//! decision a State that differs from the engine's in no field the whole read gets right.

use super::follower::{Example, TapeIn};
use super::state::{classify, percent_damage, public_hp, StateCounts};
use crate::build::build;
use crate::diff::all_diffs;
use crate::follow::{Follower, Kind, Step};
use crate::line::{parse, Line};
use cg_engine::sim::data::NO_OVERRIDES;
use cg_engine::sim::state::State;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
/// The counts of the cut check, summed over tapes.
pub struct CutCounts {
    /// Cuts read, by the kind of the decision cut at.
    pub reads: BTreeMap<String, usize>,
    /// Cut reads that stopped, or whose decisions are not the whole read's up to the cut, by kind.
    pub structure: BTreeMap<String, usize>,
    /// Members that came out in the cut lines and are not seen in the last record, by kind.
    pub unseen: BTreeMap<String, usize>,
    /// Cuts whose last State was built and compared (the kinds `STATE_KINDS`).
    pub built: usize,
    pub build_errors: usize,
    /// State fields outside the exemptions in the cut read and not in the whole read, by field and kind (one per
    /// field and decision)
    pub cut_only: BTreeMap<String, usize>,
    /// The queue at a replace in the middle of a turn inside the value bound: fields of entries of a choice not yet
    /// shown that differ from the whole read's, by field and kind (one per field and decision; exempt).
    pub cut_only_queue: BTreeMap<String, usize>,
    /// The paths behind `cut_only` and `cut_only_queue`.
    pub cut_only_paths: usize,
    pub cut_only_queue_paths: usize,
}

impl CutCounts {
    /// Adds another tally's counts.
    pub fn merge(&mut self, o: CutCounts) {
        for (a, b) in [(&mut self.reads, o.reads), (&mut self.structure, o.structure), (&mut self.unseen, o.unseen), (&mut self.cut_only, o.cut_only), (&mut self.cut_only_queue, o.cut_only_queue)] {
            for (k, v) in b {
                *a.entry(k).or_default() += v;
            }
        }
        self.built += o.built;
        self.build_errors += o.build_errors;
        self.cut_only_paths += o.cut_only_paths;
        self.cut_only_queue_paths += o.cut_only_queue_paths;
    }
    /// Counts that must be 0.
    pub fn mismatches(&self) -> usize {
        self.structure.values().sum::<usize>() + self.unseen.values().sum::<usize>() + self.build_errors + self.cut_only.values().sum::<usize>()
    }
    /// The State paths behind the failures' fields.
    pub fn mismatch_paths(&self) -> usize {
        self.cut_only_paths
    }
    /// The printed lines of the cut check.
    pub fn report(&self) -> Vec<String> {
        let mut v = Vec::new();
        let sum = |m: &BTreeMap<String, usize>| m.values().sum::<usize>();
        let by = |m: &BTreeMap<String, usize>| m.iter().map(|(k, n)| format!("{} {}", k, n)).collect::<Vec<_>>().join(", ");
        v.push(format!("CUT logs cut where a decision is asked and read again: {} ({})", sum(&self.reads), by(&self.reads)));
        v.push(format!("CUT reads that stopped or whose decisions differ from the whole read's up to the cut {} (must be 0) {}", sum(&self.structure), by(&self.structure)));
        v.push(format!("CUT members that came out in the cut lines and are not seen in the last record {} (must be 0) {}", sum(&self.unseen), by(&self.unseen)));
        v.push(format!("CUT last States built {} build errors {} (must be 0)", self.built, self.build_errors));
        v.push(format!(
            "CUT State fields outside the exemptions in the cut read and not in the whole read, one per field and decision {} (must be 0; paths {}; a path wrong in both reads is the STATE section's):",
            sum(&self.cut_only),
            self.cut_only_paths
        ));
        for (k, n) in &self.cut_only {
            v.push(format!("  {:50} {}", k, n));
        }
        v.push(format!(
            "CUT class mid_queue_later (value bound): the queue at a replace in the middle of a turn, fields of entries of a choice not yet shown, one per field and decision {} (exempt; queue paths {})",
            sum(&self.cut_only_queue),
            self.cut_only_queue_paths
        ));
        for (k, n) in &self.cut_only_queue {
            v.push(format!("  {:50} {}", k, n));
        }
        v
    }
}

/// The kinds whose cut State is built and compared (the queue and the attack records of a replace).
const STATE_KINDS: [Kind; 2] = [Kind::MidReplace, Kind::EndReplace];

fn kind_word(k: Kind) -> &'static str {
    match k {
        Kind::Turn => "turn",
        Kind::EndReplace => "replace at the end of a turn",
        Kind::MidReplace => "replace in the middle of a turn",
    }
}

/// The fields outside the exemptions of a built State against the engine's, as the state check sorts them.
fn residue(t: &TapeIn, rec: &crate::follow::DBattle, dec: &crate::follow::Decision, truth: &State, label: &str) -> Result<(Vec<crate::diff::Diff>, State), String> {
    let teams = [t.teams[0].as_slice(), t.teams[1].as_slice()];
    let built = build(rec, teams, &t.picks, dec, &NO_OVERRIDES)?;
    let mut sc = StateCounts::default();
    let mut none = |_: String, _: String| {};
    let raw = all_diffs(&built.state, truth);
    let raw = if t.public { public_hp(&built.state, truth, raw, &mut sc) } else { raw };
    let raw = if t.public { percent_damage(&built, truth, raw, &mut sc, &mut none, label) } else { raw };
    let mid = (dec.kind == Kind::MidReplace).then_some(truth);
    let (mut e, mut p, mut o) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    Ok((classify(raw, &built.fills, &mut e, &mut p, &mut o, mid, &built.state, truth), built.state))
}

/// Every decision of the whole read but the last, cut and read again: `played` gives the lines as played with
/// each side's mirror flag (the read in the frame of `t`), else the lines of `t` are read.
pub fn check(t: &TapeIn, played: Option<(&[Line], [bool; 2])>, fsteps: &[Step], c: &mut CutCounts, ex: Example) {
    let own: Vec<Line>;
    let (lines, swap): (&[Line], [bool; 2]) = match played {
        Some(x) => x,
        None => {
            own = t.logs.iter().flatten().filter_map(|x| parse(x).ok()).collect();
            (&own, [false; 2])
        }
    };
    let truths: Vec<&State> = t.steps.iter().map(|e| &e.before).collect();
    for j in 1..fsteps.len().saturating_sub(1) {
        let Some(dec) = fsteps[j].decision.as_ref() else { continue };
        let kind = kind_word(dec.kind);
        *c.reads.entry(kind.into()).or_default() += 1;
        let label = format!("{} decision {} ({:?} turn {})", t.label, j - 1, dec.kind, dec.turn);
        let cut = &lines[..dec.at_line.min(lines.len())];
        let mut f = if played.is_some() { Follower::new_mirrored(t.picks, swap) } else { Follower::new(t.picks) };
        if played.is_none() {
            f.set_mirror(t.mirror);
        }
        let read = cut.iter().try_for_each(|l| f.feed(l).map(|_| ())).and_then(|_| f.finish());
        let steps = f.take_steps();
        let same = |a: &Step, b: &Step| match (&a.decision, &b.decision) {
            (Some(x), Some(y)) => x.kind == y.kind && x.turn == y.turn && x.asked == y.asked,
            (None, None) => true,
            _ => false,
        };
        let differ = (0..=j).find(|&i| match (steps.get(i), fsteps.get(i)) {
            (Some(a), Some(b)) => !same(a, b),
            _ => true,
        });
        if read.is_err() || differ.is_some() || steps.len() != j + 1 {
            *c.structure.entry(kind.into()).or_default() += 1;
            let at = differ.map_or(String::new(), |i| {
                let d = |s: Option<&Step>| s.and_then(|x| x.decision.as_ref()).map_or("none".to_string(), |d| format!("{:?} turn {} asked {:?}", d.kind, d.turn, d.asked));
                format!("; step {}: cut {} whole {}", i, d(steps.get(i)), d(fsteps.get(i)))
            });
            ex("cut read structure".into(), format!("{}: stopped {} steps {} of {}{}", label, read.is_err(), steps.len(), j + 1, at));
            continue;
        }
        let Some(rec) = steps[j].record.as_ref() else { continue };
        // every member that came out is seen in the last record
        if let Ok((came, _)) = crate::picks::came_out(cut) {
            for side in 0..2 {
                for &r in &came[side] {
                    if !rec.sides[side].mons.get(r as usize).map_or(false, |m| m.seen) {
                        *c.unseen.entry(kind.into()).or_default() += 1;
                        ex("cut read member not seen".into(), format!("{}: p{} member {}", label, side + 1, r));
                    }
                }
            }
        }
        if !STATE_KINDS.contains(&dec.kind) {
            continue;
        }
        let (Some(truth), Some(whole_rec)) = (truths.get(j - 1), fsteps[j].record.as_ref()) else { continue };
        c.built += 1;
        let ((cut_d, cut_s), (whole_d, whole_s)) = match (residue(t, rec, dec, truth, &label), residue(t, whole_rec, dec, truth, &label)) {
            (Ok(a), Ok(b)) => (a, b),
            (a, b) => {
                c.build_errors += 1;
                ex("cut build error".into(), format!("{}: cut {:?} whole {:?}", label, a.err(), b.err()));
                continue;
            }
        };
        // the queue at a replace in the middle of a turn: inside the value bound only entries of a choice not yet
        // shown differ from the whole read's (counted by field); outside it the queue paths fail
        let bound = if dec.kind == Kind::MidReplace { super::online::mid_queue_bound(rec, whole_rec, &cut_s.queue, &whole_s.queue, &t.picks) } else { None };
        let later = bound.is_some();
        let mut seen: Vec<&str> = Vec::new();
        for d in &cut_d {
            if whole_d.iter().any(|w| w.field == d.field && w.at == d.at) {
                continue;
            }
            if d.field.starts_with("queue.") && later {
                c.cut_only_queue_paths += 1;
            } else {
                c.cut_only_paths += 1;
            }
            if seen.contains(&d.field) {
                continue;
            }
            seen.push(d.field);
            let k = format!("{} {}", d.field, kind);
            if d.field.starts_with("queue.") && later {
                continue;
            }
            *c.cut_only.entry(k).or_default() += 1;
            ex(format!("cut read state {}", d.field), format!("{} {}: cut {} whole-or-truth {}", label, d.at, d.a, d.b));
        }
        if let Some(fields) = bound.filter(|_| cut_d.iter().any(|d| d.field.starts_with("queue.") && !whole_d.iter().any(|w| w.field == d.field && w.at == d.at))) {
            let mut once: Vec<&str> = Vec::new();
            for f in fields {
                if !once.contains(&f) {
                    once.push(f);
                    *c.cut_only_queue.entry(format!("{} {}", f, kind)).or_default() += 1;
                }
            }
        }
    }
}
