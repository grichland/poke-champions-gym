//! The mirror check on Showdown's own text: a tape read with picks inferred from its log and mirroring, built
//! at every decision, and compared with the engine's snapshot and options relabelled the same way. A second
//! count reads it with members never seen completed in roster order and compares only what a completed
//! member cannot change: the options by position and the faint counts.

use super::follower::{Example, TapeIn};
use super::state::{classify, options_pp, pp_settled, StateCounts};
use crate::follow::Kind;
use crate::build::build;
use crate::diff::all_diffs;
use crate::follow::{Follower, Step};
use crate::line::{parse, Line};
use crate::mirror::Relabel;
use crate::picks::{infer, infer_given, Picks};
use cg_engine::sim::data::NO_OVERRIDES;
use cg_engine::sim::doubles::DSideOptions;
use cg_engine::sim::state::State;
use rig::doubles::{first_diff, snapshot};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
/// The counts of the mirror check, summed over tapes.
pub struct MirrorCounts {
    /// Tapes with a side whose leads stood against roster order, and those sides.
    pub tapes: usize,
    pub sides: usize,
    /// Reads that stopped on a line or failed to build.
    pub unplaced: usize,
    pub build_errors: usize,
    pub decisions: usize,
    /// The built State against the engine's relabelled one, path by path with the state section's named
    /// exemptions: mismatched paths by field, the exemptions, the proposals and the fills outside their bound.
    pub snap_by_field: BTreeMap<String, usize>,
    pub snap_exempt: BTreeMap<String, usize>,
    pub snap_proposed: BTreeMap<String, usize>,
    pub snap_outside: BTreeMap<String, usize>,
    /// Mismatched paths of the mirrored read beyond those of the plain read at the same decision, by field.
    pub not_in_plain: usize,
    /// The rig's snapshot of the two differs where no path does.
    pub snap_disagree: usize,
    /// Decisions with a snapshot difference, and of those where the plain read's snapshot differs too.
    pub snap_differ: usize,
    pub snap_plain_too: usize,
    /// Tapes or games whose picks `infer` could not read, decisions with no record, and decisions past the end
    /// of a read (none is compared).
    pub infer_failed: usize,
    pub no_record: usize,
    pub short: usize,
    /// Options parts differing from the engine's relabelled options, by name; and of those, parts where the
    /// plain read's options differ at the same decision.
    pub opt_by_field: BTreeMap<String, usize>,
    pub opt_plain_too: usize,
    /// The State built from the mirrored read against the plain read's built State relabelled, by field.
    pub paths_vs_plain: BTreeMap<String, usize>,
    /// Those paths under the state section's exemptions (a fill of the mirrored read).
    pub vs_plain_exempt: BTreeMap<String, usize>,
    /// Decisions where the plain read gave no built State to compare with.
    pub vs_plain_skipped: usize,
    /// The second count, members completed in roster order.
    pub completed_decisions: usize,
    pub completed_sides_wrong_member: usize,
    pub completed_opt_by_field: BTreeMap<String, usize>,
    pub completed_faints_differ: usize,
    /// Options parts that differ only by the position the hidden-trap entries are told at (`TRAP_CONVENTION`),
    /// in the mirror check and in the second count.
    pub trap_convention: usize,
    pub completed_trap_convention: usize,
    /// The same for Imprison's hidden move entries (`IMPRISON_CONVENTION`).
    pub imprison_convention: usize,
    pub completed_imprison_convention: usize,
    /// Options parts at a position whose lock is a fill no line settles, by the fill's name.
    pub opt_exempt: BTreeMap<String, usize>,
    pub completed_opt_exempt: BTreeMap<String, usize>,
    /// Reads with the mirror flag on the lines as played, and those whose steps differ from the read of the
    /// relabelled lines.
    pub flag_reads: usize,
    pub flag_differ: usize,
}

/// The hidden-trap entries are attached to the last position in play: `State::doubles_options` tells a trap by
/// an ability not yet revealed to every position but that one, which gets the switches as hidden entries. The
/// position is a convention of the frame (a mirrored read exchanges a and b); which Pokémon is trapped is
/// `mon.trapped`, compared in the state paths. These checks compare the entries per side: a position offered
/// hidden switches counts as trapped there.
pub const TRAP_CONVENTION: &str = "hidden-trap entries compared per side (the last position in play is a convention)";

/// The same convention for Imprison: `State::doubles_options` gives a move Imprison disables, not yet revealed,
/// as a hidden move entry at the last position in play and as a plain disabled move elsewhere. Compared per
/// side: a hidden move entry counts as the move disabled there (its move entry is off in both).
pub const IMPRISON_CONVENTION: &str = "Imprison's hidden moves compared per side (the last position in play is a convention)";

/// Both sides' options with the hidden entries told: hidden switches become the trap (`traps`), and hidden
/// moves plain disabled moves (`imprison`).
fn told(o: &[DSideOptions; 2], traps: bool, imprison: bool) -> [DSideOptions; 2] {
    let mut out = *o;
    for so in out.iter_mut() {
        for po in so.pos.iter_mut() {
            if traps && po.hidden_switches.iter().any(|x| *x) {
                po.trapped = true;
                po.hidden_switches = Default::default();
            }
            if imprison {
                po.hidden_moves = Default::default();
            }
        }
    }
    out
}

/// The options parts differing with the hidden entries compared per side, and the parts that differ only by
/// where those entries are told: (parts, hidden-trap entries, Imprison's hidden moves).
#[cfg(test)]
fn options_per_side(built: &[DSideOptions; 2], truth: &[DSideOptions; 2], c: &mut StateCounts, fills: &[crate::build::Fill]) -> (Vec<String>, usize, usize) {
    options_per_side_pp(built, truth, c, fills, None)
}

/// `options_per_side`, with `settled` the built options with the filled PP put at the compared State's
/// (`pp_settled`): a part that differs only by that PP is the fill's exemption.
fn options_per_side_pp(built: &[DSideOptions; 2], truth: &[DSideOptions; 2], c: &mut StateCounts, fills: &[crate::build::Fill], settled: Option<&[DSideOptions; 2]>) -> (Vec<String>, usize, usize) {
    let told_s = |t: bool, i: bool| settled.map(|s| told(s, t, i));
    let count = |a: &[DSideOptions; 2], b: &[DSideOptions; 2], s: Option<[DSideOptions; 2]>| {
        let mut n = StateCounts::default();
        options_pp(a, b, &mut n, fills, s.as_ref());
        n.opt_by_field.values().sum::<usize>()
    };
    let raw = count(built, truth, settled.copied());
    let traps = count(&told(built, true, false), &told(truth, true, false), told_s(true, false));
    let before = c.opt_by_field.values().sum::<usize>();
    let parts = options_pp(&told(built, true, true), &told(truth, true, true), c, fills, told_s(true, true).as_ref());
    let after = c.opt_by_field.values().sum::<usize>() - before;
    (parts, raw.saturating_sub(traps), traps.saturating_sub(after))
}

impl MirrorCounts {
    /// Adds another tally's counts.
    pub fn merge(&mut self, o: MirrorCounts) {
        self.tapes += o.tapes;
        self.sides += o.sides;
        self.unplaced += o.unplaced;
        self.build_errors += o.build_errors;
        self.decisions += o.decisions;
        self.snap_differ += o.snap_differ;
        self.not_in_plain += o.not_in_plain;
        self.snap_disagree += o.snap_disagree;
        self.infer_failed += o.infer_failed;
        self.no_record += o.no_record;
        self.short += o.short;
        self.snap_plain_too += o.snap_plain_too;
        self.opt_plain_too += o.opt_plain_too;
        self.completed_decisions += o.completed_decisions;
        self.vs_plain_skipped += o.vs_plain_skipped;
        self.completed_sides_wrong_member += o.completed_sides_wrong_member;
        self.completed_faints_differ += o.completed_faints_differ;
        self.trap_convention += o.trap_convention;
        self.completed_trap_convention += o.completed_trap_convention;
        self.imprison_convention += o.imprison_convention;
        self.completed_imprison_convention += o.completed_imprison_convention;
        for (k, v) in o.opt_exempt {
            *self.opt_exempt.entry(k).or_default() += v;
        }
        for (k, v) in o.completed_opt_exempt {
            *self.completed_opt_exempt.entry(k).or_default() += v;
        }
        self.flag_reads += o.flag_reads;
        self.flag_differ += o.flag_differ;
        for (a, b) in [(&mut self.opt_by_field, o.opt_by_field), (&mut self.paths_vs_plain, o.paths_vs_plain), (&mut self.completed_opt_by_field, o.completed_opt_by_field), (&mut self.vs_plain_exempt, o.vs_plain_exempt), (&mut self.snap_by_field, o.snap_by_field), (&mut self.snap_exempt, o.snap_exempt), (&mut self.snap_proposed, o.snap_proposed), (&mut self.snap_outside, o.snap_outside)] {
            for (k, v) in b {
                *a.entry(k).or_default() += v;
            }
        }
    }
    /// Every count that must be 0.
    pub fn mismatches(&self) -> usize {
        self.unplaced + self.build_errors + self.snap_by_field.values().sum::<usize>() + self.snap_disagree + self.opt_by_field.values().sum::<usize>() + self.paths_vs_plain.values().sum::<usize>() + self.vs_plain_skipped + self.skipped()
    }
    /// Differences in the completed games' options and faints.
    pub fn completed_mismatches(&self) -> usize {
        self.completed_opt_by_field.values().sum::<usize>() + self.completed_faints_differ
    }
    /// Reads and decisions not compared (they count as mismatches).
    pub fn skipped(&self) -> usize {
        self.infer_failed + self.no_record + self.short
    }
}

/// Mismatched paths counted by field, a queued action once whatever fields of it differ: which of them differ
/// depends on the frame's slot numbers, the action that differs does not.
fn by_key(diffs: &[crate::diff::Diff]) -> BTreeMap<&'static str, i64> {
    let mut m = BTreeMap::new();
    let mut actions: Vec<&str> = Vec::new();
    for d in diffs {
        if d.field.starts_with("queue.") {
            if !actions.contains(&d.at.as_str()) {
                actions.push(&d.at);
                *m.entry("queue entries").or_default() += 1;
            }
        } else {
            *m.entry(d.field).or_default() += 1;
        }
    }
    m
}

/// The Follower's steps on a log relabelled for `read`, with the read's picks.
fn follow_relabelled(t: &TapeIn, rl: &Relabel, read: &[Picks; 2]) -> Result<Vec<Step>, String> {
    let lines: Vec<Line> = t.logs.iter().flatten().filter_map(|x| parse(&rl.line(x)).ok()).collect();
    let mut f = Follower::new([read[0].order, read[1].order]);
    f.set_mirror([read[0].mirror, read[1].mirror]);
    for l in &lines {
        f.feed(l).map_err(|e| format!("{:?}", e))?;
    }
    f.finish().map_err(|e| format!("{:?}", e))?;
    Ok(f.take_steps())
}

/// The Follower's steps on the lines as played, read with the mirror flag of `read`.
pub(crate) fn follow_flagged(lines: &[Line], read: &[Picks; 2]) -> Result<Vec<Step>, String> {
    let mut f = Follower::new_mirrored([read[0].order, read[1].order], [read[0].mirror, read[1].mirror]);
    for l in lines {
        f.feed(l).map_err(|e| format!("{:?}", e))?;
    }
    f.finish().map_err(|e| format!("{:?}", e))?;
    Ok(f.take_steps())
}

/// The read with the mirror flag against the read of the relabelled lines (`steps`): counted, and an example
/// when they differ.
pub(crate) fn check_flagged(lines: &[Line], read: &[Picks; 2], steps: &[Step], label: &str, c: &mut MirrorCounts, ex: Example) {
    c.flag_reads += 1;
    let flagged = follow_flagged(lines, read);
    let differ = match &flagged {
        Ok(v) => v.len() != steps.len() || v.iter().zip(steps).any(|(a, b)| a != b),
        Err(_) => true,
    };
    if differ {
        c.flag_differ += 1;
        let at = match &flagged {
            Ok(v) => v.iter().zip(steps).position(|(a, b)| a != b).map_or(format!("{} steps against {}", v.len(), steps.len()), |k| format!("step {}", k)),
            Err(e) => e.clone(),
        };
        ex("mirror flag read differs from the relabelled read".into(), format!("{}: {}", label, at));
    }
}

/// The engine's State at each decision of the tape.
fn truths<'a>(t: &'a TapeIn) -> Vec<&'a State> {
    let mut v: Vec<&State> = t.steps.iter().map(|e| &e.before).collect();
    if t.capped {
        v.push(t.steps.last().map_or(t.start, |e| &e.after));
    }
    v
}

/// The mirror check on one tape the Follower read to the end (`plain` its steps with the tape's picks).
pub fn check(t: &TapeIn, plain: &[Step], c: &mut MirrorCounts, ex: Example) {
    let lines: Vec<Line> = t.logs.iter().flatten().filter_map(|x| parse(x).ok()).collect();
    let Ok(read) = infer_given(&lines, Some(&t.picks)) else {
        c.infer_failed += 1;
        ex("mirror picks not read".into(), t.label.to_string());
        return;
    };
    if !(read[0].mirror || read[1].mirror) {
        return;
    }
    c.tapes += 1;
    c.sides += read[0].mirror as usize + read[1].mirror as usize;
    let teams = [t.teams[0].as_slice(), t.teams[1].as_slice()];
    let rl = Relabel::new(&t.picks, &read);
    let picks = [read[0].order, read[1].order];
    let msteps = match follow_relabelled(t, &rl, &read) {
        Ok(s) => s,
        Err(e) => {
            c.unplaced += 1;
            ex("mirror read stopped".into(), format!("{}: {}", t.label, e));
            return;
        }
    };
    check_flagged(&lines, &read, &msteps, t.label, c, ex);
    for (k, truth) in truths(t).into_iter().enumerate() {
        let (Some(ms), Some(ps)) = (msteps.get(k + 1), plain.get(k + 1)) else {
            c.short += 1;
            ex("mirror decision past the end of a read".into(), format!("{} decision {}", t.label, k));
            continue;
        };
        let (Some(dec), Some(rec)) = (&ms.decision, &ms.record) else {
            c.no_record += 1;
            ex("mirror decision with no record".into(), format!("{} decision {}", t.label, k));
            continue;
        };
        let label = format!("{} decision {} ({:?} turn {})", t.label, k, dec.kind, dec.turn);
        c.decisions += 1;
        let (built, fills) = match build(rec, teams, &picks, dec, &NO_OVERRIDES) {
            Ok(b) => (b.state, b.fills),
            Err(e) => {
                c.build_errors += 1;
                ex("mirror build error".into(), format!("{}: {}", label, e));
                continue;
            }
        };
        let plain_b = match (&ps.decision, &ps.record) {
            (Some(d), Some(r)) => build(r, teams, &t.picks, d, &NO_OVERRIDES).ok(),
            _ => None,
        };
        let plain_built = plain_b.as_ref().map(|b| b.state);
        let rt = rl.state(truth);
        // the built State against the engine's relabelled, path by path with the state section's exemptions
        let raw = all_diffs(&built, &rt);
        let snap = first_diff(&snapshot(&built), &snapshot(&rt), "");
        if snap.is_some() && raw.is_empty() {
            c.snap_disagree += 1;
            ex("mirror snapshot disagrees with the paths".into(), label.clone());
        }
        if let Some(d) = &snap {
            c.snap_differ += 1;
            let plain_too = plain_built.map_or(true, |p| first_diff(&snapshot(&p), &snapshot(truth), "").is_some());
            c.snap_plain_too += plain_too as usize;
            ex(format!("mirror snapshot{}", if plain_too { " (plain read differs too)" } else { "" }), format!("{} {}: built {} truth {}", label, d.0, d.1, d.2));
        }
        let mid = (dec.kind == Kind::MidReplace).then_some(&rt);
        let diffs = classify(raw, &fills, &mut c.snap_exempt, &mut c.snap_proposed, &mut c.snap_outside, mid, &built, &rt);
        let mut by: BTreeMap<&str, i64> = BTreeMap::new();
        for d in &diffs {
            *c.snap_by_field.entry(d.field.to_string()).or_default() += 1;
        }
        for (k, n) in by_key(&diffs) {
            *by.entry(k).or_default() += n;
        }
        // the plain read's own mismatches at this decision, by field: the mirrored read's beyond them
        if !diffs.is_empty() {
            let plain_by: BTreeMap<&str, i64> = plain_b.as_ref().map_or_else(BTreeMap::new, |p| {
                let (mut e, mut pr, mut o) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
                let pmid = (dec.kind == Kind::MidReplace).then_some(truth);
                by_key(&classify(all_diffs(&p.state, truth), &p.fills, &mut e, &mut pr, &mut o, pmid, &p.state, truth))
            });
            let extra: i64 = by.iter().map(|(f, n)| (n - plain_by.get(f).copied().unwrap_or(0)).max(0)).sum();
            c.not_in_plain += extra as usize;
            let d = &diffs[0];
            ex(format!("mirror state {}{}", d.field, if extra > 0 { " (not in the plain read)" } else { "" }), format!("{} {}: built {} truth {}", label, d.at, d.a, d.b));
        }
        let mut scratch = StateCounts::default();
        let settled = pp_settled(&built, &rt, &fills).map(|s| s.doubles_options());
        let (parts, conv, imprison) = options_per_side_pp(&built.doubles_options(), &rl.options(&truth.doubles_options()), &mut scratch, &fills, settled.as_ref());
        c.trap_convention += conv;
        c.imprison_convention += imprison;
        if !parts.is_empty() {
            let mut plain_scratch = StateCounts::default();
            let plain_differs = plain_b.as_ref().map_or(true, |p| !options_per_side_pp(&p.state.doubles_options(), &truth.doubles_options(), &mut plain_scratch, &p.fills, pp_settled(&p.state, truth, &p.fills).map(|s| s.doubles_options()).as_ref()).0.is_empty());
            if plain_differs {
                c.opt_plain_too += scratch.opt_by_field.values().sum::<usize>();
            }
            ex("mirror options".into(), format!("{} {}", label, parts[0]));
        }
        for (k, v) in scratch.opt_by_field {
            *c.opt_by_field.entry(k).or_default() += v;
        }
        for (k, v) in scratch.opt_exempt {
            *c.opt_exempt.entry(k).or_default() += v;
        }
        if let Some(p) = plain_built {
            let rp = rl.state(&p);
            let mid = (dec.kind == Kind::MidReplace).then_some(&rp);
            let (mut proposed, mut outside) = (BTreeMap::new(), BTreeMap::new());
            let diffs = classify(all_diffs(&built, &rp), &fills, &mut c.vs_plain_exempt, &mut proposed, &mut outside, mid, &built, &rp);
            for d in &diffs {
                *c.paths_vs_plain.entry(d.field.to_string()).or_default() += 1;
            }
            if let Some(d) = diffs.first() {
                ex(format!("mirror against the plain read {}", d.field), format!("{} {}: mirrored {} plain {}", label, d.at, d.a, d.b));
            }
        } else {
            c.vs_plain_skipped += 1;
            ex("mirror against the plain read not compared".into(), label.clone());
        }
    }
    completed(t, &lines, c, ex);
}

/// The second count: members never seen completed in roster order.
pub(crate) fn completed(t: &TapeIn, lines: &[Line], c: &mut MirrorCounts, ex: Example) {
    let Ok(read) = infer(lines) else {
        c.infer_failed += 1;
        ex("mirror completed picks not read".into(), t.label.to_string());
        return;
    };
    for side in 0..2 {
        let mut a = read[side].order;
        let mut b = t.picks[side];
        a.sort_unstable();
        b.sort_unstable();
        c.completed_sides_wrong_member += (a != b) as usize;
    }
    let teams = [t.teams[0].as_slice(), t.teams[1].as_slice()];
    let rl = Relabel::new(&t.picks, &read);
    let picks = [read[0].order, read[1].order];
    let Ok(msteps) = follow_relabelled(t, &rl, &read) else {
        c.completed_faints_differ += 1;
        ex("mirror completed read stopped".into(), t.label.to_string());
        return;
    };
    for (k, truth) in truths(t).into_iter().enumerate() {
        let Some(ms) = msteps.get(k + 1) else {
            c.short += 1;
            ex("mirror completed decision past the end of the read".into(), format!("{} decision {}", t.label, k));
            continue;
        };
        let (Some(dec), Some(rec)) = (&ms.decision, &ms.record) else {
            c.no_record += 1;
            ex("mirror completed decision with no record".into(), format!("{} decision {}", t.label, k));
            continue;
        };
        let Ok(b) = build(rec, teams, &picks, dec, &NO_OVERRIDES) else {
            c.completed_faints_differ += 1;
            continue;
        };
        c.completed_decisions += 1;
        let rt = rl.state(truth);
        let mut scratch = StateCounts::default();
        let settled = pp_settled(&b.state, &rt, &b.fills).map(|s| s.doubles_options());
        let (parts, conv, imprison) = options_per_side_pp(&b.state.doubles_options(), &rl.options(&truth.doubles_options()), &mut scratch, &b.fills, settled.as_ref());
        c.completed_trap_convention += conv;
        c.completed_imprison_convention += imprison;
        for (k, v) in scratch.opt_exempt.iter() {
            *c.completed_opt_exempt.entry(k.clone()).or_default() += v;
        }
        if let Some(p) = parts.first() {
            ex("mirror completed options".into(), format!("{} decision {} (read mirrored {:?}): {}", t.label, k, [read[0].mirror, read[1].mirror], p));
        }
        for (k, v) in scratch.opt_by_field {
            *c.completed_opt_by_field.entry(k).or_default() += v;
        }
        let faints = |s: &State| [0, 1].map(|i| (s.sides[i].total_fainted, s.sides[i].pokemon_left));
        if faints(&b.state) != faints(&rt) {
            c.completed_faints_differ += 1;
            ex("mirror completed faints".into(), format!("{} decision {}", t.label, k));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_trap_told_at_the_last_position_equals_one_told_as_trapped() {
        let mut built = [DSideOptions::default(); 2];
        let mut truth = built;
        built[0].pos[1].hidden_switches[2] = true;
        truth[0].pos[1].trapped = true;
        let mut c = StateCounts::default();
        let (parts, convention, _) = options_per_side(&built, &truth, &mut c, &[]);
        assert!(parts.is_empty());
        assert!(convention > 0);
        // a trap told on one side only still differs
        truth[0].pos[1].trapped = false;
        let (parts, _, _) = options_per_side(&built, &truth, &mut c, &[]);
        assert!(!parts.is_empty());
    }

    #[test]
    fn imprisons_hidden_moves_told_at_the_last_position_compare_per_side_on_their_own_line() {
        assert_eq!(crate::build::fill_text(crate::build::IMPRISON_CONVENTION), IMPRISON_CONVENTION);
        // the move is off at both positions; the hidden entry sits at the last position of each frame
        let mut built = [DSideOptions::default(); 2];
        built[1].pos[0].moves = [true, false, true, true];
        built[1].pos[1].moves = [true, true, false, true];
        let mut truth = built;
        built[1].pos[1].hidden_moves[2] = true;
        truth[1].pos[0].hidden_moves[1] = true;
        let mut c = StateCounts::default();
        let (parts, traps, imprison) = options_per_side(&built, &truth, &mut c, &[]);
        assert!(parts.is_empty());
        assert_eq!((traps, imprison), (0, 2));
        // a move usable in one State and disabled in the other still differs
        truth[1].pos[1].moves[2] = true;
        let (parts, _, _) = options_per_side(&built, &truth, &mut c, &[]);
        assert_eq!(parts.len(), 1);
        assert_eq!(c.opt_by_field.get("moves"), Some(&1));
    }
}
