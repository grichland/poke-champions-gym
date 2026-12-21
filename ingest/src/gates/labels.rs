//! The seat labels on the tapes. On the plain read (the tape's picks): at every decision, each deciding seat's
//! label from the built State and its pair mask, with the engine's own pair against it and the engine's asking
//! rule against the built one. On the game read (`Replay`: picks read from the log with the tape's four given,
//! sides whose leads stood against roster order read mirrored): every step visited, its masks against the
//! engine's relabelled options and each asked seat's engine pair, relabelled, against its label. And the last
//! decision of a game whose last turn is empty, or that ended with a replace owed.

use super::follower::{Example, TapeIn};
use crate::build::build;
use crate::follow::{Kind, Why, BROUGHT};
use crate::game::{Record, Replay};
use crate::label::{asked, mask_of, seat_label, shows_one, Class, Ctx, SeatLabel, N_SINGLE};
use crate::mirror::Relabel;
use crate::follow::Step;
use cg_engine::sim::data::NO_OVERRIDES;
use cg_engine::sim::doubles::{DSideOptions, PosChoice};
use cg_engine::sim::options::Kind as OptKind;
use cg_engine::sim::state::State;
use cg_engine::sim::MonSpec;
use players::doubles::layout::{choice_action, pair, N_PAIRS};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
/// The counts of the seat-label check, summed over tapes.
pub struct LabelCounts {
    // the plain read
    pub decisions: usize,
    /// Decisions the builder gave no State for (counted by the state section).
    pub not_built: usize,
    pub asked: usize,
    pub filled: usize,
    /// Misses of asked and of filled seats, by variant.
    pub misses: BTreeMap<String, usize>,
    pub filled_misses: BTreeMap<String, usize>,
    /// Of the misses, those at decisions whose built options differ from the engine's.
    pub misses_options_differ: usize,
    pub true_outside: usize,
    pub pair_not_true: usize,
    pub shows_one_many: usize,
    pub asked_differ: usize,
    /// Of those, at decisions whose built options differ from the engine's.
    pub asked_differ_options: usize,
    pub open_kind_differ: usize,
    /// Asked seats by class (full, part, unseen, of which widened), and positions known and unseen.
    pub classes: BTreeMap<String, usize>,
    pub positions: usize,
    pub pos_known: usize,
    pub pos_unseen: usize,
    // the game read
    pub games: usize,
    pub mirrored_sides: usize,
    pub left: BTreeMap<String, usize>,
    pub visits: usize,
    pub visit_asked: usize,
    pub visit_classes: BTreeMap<String, usize>,
    /// Asked seats whose label left out a switch to a member never seen.
    pub completed_removals: usize,
    pub cuts: BTreeMap<String, usize>,
    /// Of the cuts, at steps whose built options differ from the engine's relabelled.
    pub cuts_options_differ: usize,
    pub mask_differ: usize,
    pub visit_true_outside: usize,
    pub visit_pair_not_true: usize,
    /// Asked decisions numbered other than 0, 1, 2, ... in walk order.
    pub numbering: usize,
    // the last decision
    pub empty_last: usize,
    pub empty_last_not_never: usize,
    pub owed: usize,
    pub owed_no_decision: usize,
}

impl LabelCounts {
    /// Adds another tally's counts.
    pub fn merge(&mut self, o: LabelCounts) {
        let add = |a: &mut BTreeMap<String, usize>, b: BTreeMap<String, usize>| {
            for (k, v) in b {
                *a.entry(k).or_default() += v;
            }
        };
        add(&mut self.misses, o.misses);
        add(&mut self.filled_misses, o.filled_misses);
        add(&mut self.classes, o.classes);
        add(&mut self.left, o.left);
        add(&mut self.visit_classes, o.visit_classes);
        add(&mut self.cuts, o.cuts);
        self.decisions += o.decisions;
        self.not_built += o.not_built;
        self.asked += o.asked;
        self.filled += o.filled;
        self.misses_options_differ += o.misses_options_differ;
        self.true_outside += o.true_outside;
        self.pair_not_true += o.pair_not_true;
        self.shows_one_many += o.shows_one_many;
        self.asked_differ += o.asked_differ;
        self.asked_differ_options += o.asked_differ_options;
        self.open_kind_differ += o.open_kind_differ;
        self.positions += o.positions;
        self.pos_known += o.pos_known;
        self.pos_unseen += o.pos_unseen;
        self.games += o.games;
        self.mirrored_sides += o.mirrored_sides;
        self.visits += o.visits;
        self.visit_asked += o.visit_asked;
        self.completed_removals += o.completed_removals;
        self.cuts_options_differ += o.cuts_options_differ;
        self.mask_differ += o.mask_differ;
        self.visit_true_outside += o.visit_true_outside;
        self.visit_pair_not_true += o.visit_pair_not_true;
        self.numbering += o.numbering;
        self.empty_last += o.empty_last;
        self.empty_last_not_never += o.empty_last_not_never;
        self.owed += o.owed;
        self.owed_no_decision += o.owed_no_decision;
    }

    /// The counts that must be 0.
    pub fn mismatches(&self) -> usize {
        let m: usize = self.misses.values().sum::<usize>() + self.filled_misses.values().sum::<usize>();
        m + self.true_outside
            + self.pair_not_true
            + self.shows_one_many
            + self.asked_differ
            + self.open_kind_differ
            + self.left.values().sum::<usize>()
            + self.cuts.values().sum::<usize>()
            + self.mask_differ
            + self.visit_true_outside
            + self.visit_pair_not_true
            + self.numbering
            + self.empty_last_not_never
            + self.owed_no_decision
    }
}

fn class_name(l: &SeatLabel) -> &'static str {
    match l.class {
        Class::Full => "full",
        Class::Part => "part",
        Class::Unseen => "unseen",
    }
}

fn count_class(l: &SeatLabel, m: &mut BTreeMap<String, usize>) {
    *m.entry(class_name(l).into()).or_default() += 1;
    if l.widened {
        *m.entry("unseen, of which widened".into()).or_default() += 1;
    }
}

/// The pair of a seat's engine choices under its options.
fn true_pair(o: &DSideOptions, c: &[PosChoice; 2]) -> (u16, u16) {
    (choice_action(&o.pos[0], c[0]), choice_action(&o.pos[1], c[1]))
}

fn inside(l: &SeatLabel, mask: &[bool; N_PAIRS], lp: u16, rp: u16) -> bool {
    (lp as usize) < N_SINGLE && (rp as usize) < N_SINGLE && l.left[lp as usize] && l.right[rp as usize] && mask[pair(lp, rp) as usize]
}

/// The engine's State at each of the Follower's decisions.
fn truths<'a>(t: &'a TapeIn) -> Vec<&'a State> {
    let mut v: Vec<&State> = t.steps.iter().map(|e| &e.before).collect();
    if t.capped {
        v.push(t.steps.last().map_or(t.start, |e| &e.after));
    }
    v
}

fn deciding(o: &DSideOptions) -> bool {
    matches!(o.kind, OptKind::Turn | OptKind::Replace)
}

/// The label checks on one tape the Follower read to the end (`fsteps`, with the tape's picks).
pub fn check(t: &TapeIn, fsteps: &[Step], c: &mut LabelCounts, ex: Example) {
    let teams = [t.teams[0].as_slice(), t.teams[1].as_slice()];
    let none = [false; BROUGHT];
    for (k, truth) in truths(t).into_iter().enumerate() {
        let Some(fs) = fsteps.get(k + 1) else { break };
        let (Some(dec), Some(rec)) = (&fs.decision, &fs.record) else { continue };
        c.decisions += 1;
        let Ok(built) = build(rec, teams, &t.picks, dec, &NO_OVERRIDES) else {
            c.not_built += 1;
            continue;
        };
        let label = format!("{} decision {} ({:?} turn {})", t.label, k, dec.kind, dec.turn);
        let (ob, ot) = (built.state.doubles_options(), truth.doubles_options());
        let opts_differ = ob != ot;
        if (dec.kind == Kind::MidReplace) != built.state.turn_unfinished() {
            c.open_kind_differ += 1;
            ex("labels open kind".into(), label.clone());
        }
        for seat in 0..2 {
            let (mb, mt) = (mask_of(&ob[seat]), mask_of(&ot[seat]));
            let asked_b = asked(&ob[seat], &mb);
            if asked_b != asked(&ot[seat], &mt) {
                c.asked_differ += 1;
                c.asked_differ_options += opts_differ as usize;
                ex(format!("labels asked differs{}", if opts_differ { " (built options differ)" } else { "" }), format!("{} p{}", label, seat + 1));
            }
            if !deciding(&ob[seat]) {
                continue;
            }
            let cx = Ctx { state: &built.state, side: seat, opts: &ob[seat], mask: &mb, picks: &t.picks[seat], completed: &none };
            let l = match seat_label(dec, &cx) {
                Ok(l) => l,
                Err(m) => {
                    let map = if asked_b { &mut c.misses } else { &mut c.filled_misses };
                    *map.entry(format!("{:?}", m)).or_default() += 1;
                    c.misses_options_differ += opts_differ as usize;
                    ex(format!("labels miss {:?}{}", m, if opts_differ { " (built options differ)" } else { "" }), format!("{} p{}: labels {:?}", label, seat + 1, dec.labels[seat]));
                    continue;
                }
            };
            if asked_b {
                c.asked += 1;
                count_class(&l, &mut c.classes);
                c.positions += 2;
                c.pos_known += l.pos_known.iter().filter(|x| **x).count();
                c.pos_unseen += l.pos_unseen.iter().filter(|x| **x).count();
                for (pos, set) in [&l.left, &l.right].into_iter().enumerate() {
                    if shows_one(dec.labels[seat][pos].why) && set.iter().filter(|x| **x).count() > 1 {
                        c.shows_one_many += 1;
                        ex("labels shown but not one".into(), format!("{} p{} position {}", label, seat + 1, pos));
                    }
                }
            } else {
                c.filled += 1;
            }
            let Some(cs) = t.steps.get(k).and_then(|e| e.chosen[seat]) else { continue };
            let (lp, rp) = true_pair(&ot[seat], &cs);
            if !inside(&l, &mb, lp, rp) {
                c.true_outside += 1;
                ex("labels true pair outside".into(), format!("{} p{}: true {:?}", label, seat + 1, cs));
            } else if l.pair.map_or(false, |p| p != pair(lp, rp)) {
                c.pair_not_true += 1;
                ex("labels pair not the true one".into(), format!("{} p{}", label, seat + 1));
            }
        }
    }
    replay(t, c, ex);
}

/// The game read: the tape as a clean-set game with its four given.
fn replay(t: &TapeIn, c: &mut LabelCounts, ex: Example) {
    let six = |v: &Vec<MonSpec>| -> Option<[MonSpec; 6]> { v.as_slice().try_into().ok() };
    let (Some(s0), Some(s1)) = (six(&t.teams[0]), six(&t.teams[1])) else { return };
    let lines: Vec<String> = t.logs.iter().flatten().cloned().collect();
    let rec = Record { lines, true_picks: Some(t.picks), ..Default::default() };
    c.games += 1;
    let r = match Replay::open_why(&rec, [&s0, &s1], &NO_OVERRIDES) {
        Ok(r) => r,
        Err((l, cut)) => {
            *c.left.entry(format!("{:?}", l)).or_default() += 1;
            ex(format!("labels game left out {:?}", l), format!("{}: {:?}", t.label, cut.map(|x| (x.cause, x.step, x.turn, x.line_kind))));
            return;
        }
    };
    c.mirrored_sides += r.picks().iter().filter(|p| p.mirror).count();
    let rl = Relabel::new(&t.picks, r.picks());
    let truths = truths(t);
    let mut w = r.walker();
    let mut expect = 0u64;
    while let Some(v) = w.next(&NO_OVERRIDES) {
        let v = match v {
            Ok(v) => v,
            Err(cut) => {
                let differ = cut.step >= 1
                    && truths.get(cut.step - 1).map_or(false, |tr| {
                        let rec = r.step(cut.step).and_then(|s| s.record.as_ref());
                        let dec = r.step(cut.step).and_then(|s| s.decision.as_ref());
                        let order = [r.picks()[0].order, r.picks()[1].order];
                        let b = rec.zip(dec).and_then(|(rec, d)| build(rec, [&s0[..], &s1[..]], &order, d, &NO_OVERRIDES).ok());
                        b.map_or(true, |b| b.state.doubles_options() != rl.options(&tr.doubles_options()))
                    });
                *c.cuts.entry(format!("{:?}", cut.cause)).or_default() += 1;
                c.cuts_options_differ += differ as usize;
                ex(format!("labels game cut {:?}{}", cut.cause, if differ { " (built options differ)" } else { "" }), format!("{} step {} turn {} {:?}", t.label, cut.step, cut.turn, cut.line_kind));
                break;
            }
        };
        c.visits += 1;
        if w.asked_so_far() != expect {
            c.numbering += 1;
        }
        expect = w.asked_so_far() + v.asked.len() as u64;
        let Some(truth) = truths.get(v.step - 1) else { continue };
        let rt = rl.options(&truth.doubles_options());
        let label = format!("{} step {} ({:?} turn {})", t.label, v.step, v.kind, v.turn);
        for seat in 0..2 {
            if mask_of(&rt[seat]) != v.mask[seat] {
                c.mask_differ += 1;
                ex("labels game mask differs from the engine's relabelled".into(), format!("{} p{}", label, seat + 1));
            }
        }
        let chosen = t.steps.get(v.step - 1).map(|e| rl.chosen(&e.chosen));
        for a in &v.asked {
            let seat = a.seat as usize;
            c.visit_asked += 1;
            count_class(&a.label, &mut c.visit_classes);
            let comp = &r.picks()[seat].completed;
            let legal_completed = (0..BROUGHT).any(|s| comp[s] && (0..N_PAIRS).any(|p| v.mask[seat][p] && (p / N_SINGLE == 40 + s || p % N_SINGLE == 40 + s)));
            c.completed_removals += (legal_completed && !a.label.widened) as usize;
            let Some(cs) = chosen.and_then(|x| x[seat]) else { continue };
            let (lp, rp) = true_pair(&rt[seat], &cs);
            if !inside(&a.label, &v.mask[seat], lp, rp) {
                c.visit_true_outside += 1;
                ex("labels game true pair outside".into(), format!("{} p{}: true {:?}", label, seat + 1, cs));
            } else if a.label.pair.map_or(false, |p| p != pair(lp, rp)) {
                c.visit_pair_not_true += 1;
                ex("labels game pair not the true one".into(), format!("{} p{}", label, seat + 1));
            }
        }
    }
    // the last decision of a game whose last turn is empty, or that ended with a replace owed
    let last = r.step(r.steps() - 1).and_then(|s| s.decision.as_ref());
    if r.read_to_end() && r.last_turn_empty() {
        c.empty_last += 1;
        let ok = last.map_or(false, |d| d.kind == Kind::Turn && !d.played && (0..2).all(|s| !d.asked[s] || d.labels[s].iter().all(|l| l.why == Why::NeverPlayed)));
        if !ok {
            c.empty_last_not_never += 1;
            ex("labels empty last turn not never played".into(), t.label.to_string());
        }
    }
    if r.owed_at_end() {
        c.owed += 1;
        if !last.map_or(false, |d| d.kind != Kind::Turn && !d.played) {
            c.owed_no_decision += 1;
            ex("labels replace owed with no decision".into(), t.label.to_string());
        }
    }
}

/// The section LABELS of `ingest_tapes`.
pub fn report(c: &LabelCounts) {
    let sum = |m: &BTreeMap<String, usize>| m.values().sum::<usize>();
    let classes = |m: &BTreeMap<String, usize>| {
        ["full", "part", "unseen", "unseen, of which widened"].iter().map(|k| format!("{} {}", k, m.get(*k).copied().unwrap_or(0))).collect::<Vec<_>>().join(", ")
    };
    println!("LABELS plain read: decisions {} not built {} (the state section's); asked seats {} filled seats checked {}", c.decisions, c.not_built, c.asked, c.filled);
    println!("LABELS classes of asked seats: {}; positions {} known {} unseen {}", classes(&c.classes), c.positions, c.pos_known, c.pos_unseen);
    println!("LABELS misses of asked seats {} of filled seats {} (must be 0); of them at decisions whose built options differ {}", sum(&c.misses), sum(&c.filled_misses), c.misses_options_differ);
    for (k, n) in &c.misses {
        println!("  asked {:30} {}", k, n);
    }
    for (k, n) in &c.filled_misses {
        println!("  filled {:29} {}", k, n);
    }
    println!(
        "LABELS true pair outside the allowed pairs {} pair not the true one {} shown but more than one single {} (must be 0)",
        c.true_outside, c.pair_not_true, c.shows_one_many
    );
    println!(
        "LABELS asked from the built mask differing from the engine's rule {} (must be 0; of them the built options differ {}); open kind differing from the unfinished turn {} (must be 0)",
        c.asked_differ, c.asked_differ_options, c.open_kind_differ
    );
    println!("LABELS game read: games {} left out {} (must be 0); sides read mirrored {}; steps visited {} asked seats {}", c.games, sum(&c.left), c.mirrored_sides, c.visits, c.visit_asked);
    for (k, n) in &c.left {
        println!("  left out {:27} {}", k, n);
    }
    println!("LABELS game read classes: {}; completed removals {}", classes(&c.visit_classes), c.completed_removals);
    println!("LABELS game read cuts {} (must be 0); of them at steps whose built options differ from the engine's relabelled {}", sum(&c.cuts), c.cuts_options_differ);
    for (k, n) in &c.cuts {
        println!("  cut {:32} {}", k, n);
    }
    println!(
        "LABELS game read masks differing from the engine's relabelled {} true pair outside {} pair not the true one {} decisions misnumbered {} (must be 0)",
        c.mask_differ, c.visit_true_outside, c.visit_pair_not_true, c.numbering
    );
    println!(
        "LABELS last turn empty: games {} last decision not never played {} (must be 0); replace owed at the end: games {} with no unplayed replace {} (must be 0)",
        c.empty_last, c.empty_last_not_never, c.owed, c.owed_no_decision
    );
    println!("LABELS mismatches {} (must be 0)", c.mismatches());
}
