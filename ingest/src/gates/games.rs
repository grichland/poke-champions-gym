//! Engine games in public form: a game played with seeded random legal choices is written as lines with HP as
//! a percent, read back with picks inferred from its lines and mirroring, followed, and built at every
//! decision. The engine's side is relabelled into the frame of the read (`crate::mirror`) and the tape checks
//! run on it: rows, views, choices, structure, picks, the State with the percent rule for HP, and the options.

use super::follower::{self, engine_decision, EngStep, FollowCounts, TapeIn};
use super::state::{self, StateCounts};
use crate::build::build;
use crate::follow::{is_illusion_user, Refusal, BROUGHT};
use crate::line::{parse, Line};
use crate::mirror::Relabel;
use crate::picks::{infer, infer_given, refusal};
use crate::write::{HpMode, Writer};
use cg_engine::sim::data::NO_OVERRIDES;
use cg_engine::sim::doubles::{PosChoice, PosKind};
use cg_engine::sim::log::Row;
use cg_engine::sim::state::{State, MAX_ACTIVE};
use cg_engine::sim::{MonSpec, Seeded};
use players::doubles::layout::{pos_choice, pos_mask};
use players::doubles::view::{opp_pct, DView};
use players::Rng;
use std::collections::BTreeMap;

/// Steps after which a game is cut (its last decision is kept, never played).
pub const STEP_CAP: usize = 400;

/// The left-out reason of a game the engine could not start or step.
pub const LEFT_ENGINE: &str = "the engine refused to start or step the game";

/// The left-out reason of a game whose picks could not be read from its lines.
pub const LEFT_PICKS: &str = "the picks could not be read from the lines";

#[derive(Clone, Debug, Default)]
/// The counts of the engine-game checks, summed over games.
pub struct GameCounts {
    pub games: usize,
    pub ended: usize,
    pub capped: usize,
    pub steps: usize,
    /// The engine met something it does not play (the game is still read).
    pub unimplemented: usize,
    pub left_out: BTreeMap<String, usize>,
    /// The writer's lines that do not parse back, or print back differently.
    pub parse_errors: usize,
    pub print_diffs: usize,
    pub sides: usize,
    pub sides_mirrored: usize,
    /// Sides with a member never seen; members completed in roster order, and those the engine brought.
    pub sides_unseen: usize,
    pub completed: usize,
    pub completed_equal: usize,
    /// Each inference rule of the writer: lines written, and of those, in steps whose rows the Follower read
    /// back equal to the engine's.
    pub writer_rules: BTreeMap<String, (usize, usize)>,
    /// Opposing Pokémon on the field at a decision: the view of the built State checked, showing the filled
    /// HP rounded up, and showing more than the logged percent.
    pub view_hp_checked: usize,
    pub view_hp_wrong: usize,
    pub view_hp_above_log: usize,
    /// Decisions whose view HP was not checked (a roster not of six, no record, a build error).
    pub view_hp_skipped: usize,
    pub follow: FollowCounts,
    pub state: StateCounts,
    /// The second count: members never seen completed in roster order, compared only where a completed member
    /// cannot change the result (its completed fields).
    pub mirror: super::mirrored::MirrorCounts,
    /// The reveal check against the true sheets.
    pub reveals: crate::reveal::check::RevealCounts,
    /// The guessed side's check against the true sheets.
    pub guess: crate::guess::check::GuessCounts,
    /// The log cut at each decision and read again.
    pub cut: super::cut::CutCounts,
    /// Examples by key, each with its game number (the lowest numbers are kept).
    pub examples: BTreeMap<String, Vec<(usize, String)>>,
}

impl GameCounts {
    /// Adds another tally's counts, keeping at most `max_ex` examples per key.
    pub fn merge(&mut self, o: GameCounts, max_ex: usize) {
        self.games += o.games;
        self.ended += o.ended;
        self.capped += o.capped;
        self.steps += o.steps;
        self.unimplemented += o.unimplemented;
        self.parse_errors += o.parse_errors;
        self.print_diffs += o.print_diffs;
        self.sides += o.sides;
        self.sides_mirrored += o.sides_mirrored;
        self.sides_unseen += o.sides_unseen;
        self.completed += o.completed;
        self.completed_equal += o.completed_equal;
        self.view_hp_checked += o.view_hp_checked;
        self.view_hp_wrong += o.view_hp_wrong;
        self.view_hp_above_log += o.view_hp_above_log;
        self.view_hp_skipped += o.view_hp_skipped;
        for (k, v) in o.left_out {
            *self.left_out.entry(k).or_default() += v;
        }
        for (k, (a, b)) in o.writer_rules {
            let e = self.writer_rules.entry(k).or_default();
            e.0 += a;
            e.1 += b;
        }
        self.follow.merge(o.follow);
        self.state.merge(o.state);
        self.mirror.merge(o.mirror);
        self.reveals.merge(o.reveals, max_ex);
        self.guess.merge(o.guess, max_ex);
        self.cut.merge(o.cut);
        for (k, v) in o.examples {
            let e = self.examples.entry(k.clone()).or_default();
            e.extend(v);
            e.sort_by_key(|x| x.0);
            if k != "game dump" {
                e.truncate(max_ex);
            }
        }
    }
}

/// Random legal choices for the sides asked at a State, as the random doubles player makes them (uniform over
/// each position's mask, the left position first); None when a position has no legal choice.
fn random_choices(st: &State, asked: [bool; 2], rng: &mut Rng) -> Option<[Option<[PosChoice; MAX_ACTIVE]>; 2]> {
    let opts = st.doubles_options();
    let mut out = [None; 2];
    for side in 0..2 {
        if !asked[side] {
            continue;
        }
        let o = &opts[side];
        let mut cs = [PosChoice::Pass; MAX_ACTIVE];
        for pos in 0..MAX_ACTIVE {
            let later = (pos + 1..MAX_ACTIVE).filter(|&p| o.pos[p].kind == PosKind::Switch).count();
            let m = pos_mask(&o.pos[pos], o.kind, o.need, &cs[..pos], later);
            let legal: Vec<u16> = (0..m.len()).filter(|&a| m[a]).map(|a| a as u16).collect();
            if legal.is_empty() {
                return None;
            }
            cs[pos] = pos_choice(&o.pos[pos], legal[rng.below(legal.len())])?;
        }
        out[side] = Some(cs);
    }
    Some(out)
}

/// One engine game: both rosters of six, the picks (roster index by brought slot), the seed of its outcomes
/// and choices, and its number (for labels and the order of examples).
pub struct GameIn<'a> {
    pub teams: &'a [Vec<MonSpec>; 2],
    pub picks: [[u8; BROUGHT]; 2],
    pub seed: u64,
    pub number: usize,
    pub set: &'a str,
}

/// Plays game `g`, writes it in public form, reads it back and runs the tape checks on it: the
/// counts of that one game.
pub fn run_game(g: &GameIn, max_ex: usize) -> GameCounts {
    let mut c = GameCounts { games: 1, ..Default::default() };
    let label = format!("{} game {}", g.set, g.number);
    let mut found: Vec<(String, String)> = Vec::new();
    if g.teams.iter().flatten().any(|s| is_illusion_user(s.species)) {
        *c.left_out.entry(Refusal::Illusion.text().into()).or_default() += 1;
        return c;
    }
    // play
    let mut o = Seeded::new(g.seed);
    let mut rng = Rng::new(g.seed ^ 0x5851_f42d_4c95_7f2d);
    let mut rows: Vec<Row> = Vec::new();
    let teams = [g.teams[0].as_slice(), g.teams[1].as_slice()];
    let mut st = match State::start_doubles(teams, g.picks, &mut o, Some(&mut rows)) {
        Ok(s) => s,
        Err(e) => {
            *c.left_out.entry(LEFT_ENGINE.into()).or_default() += 1;
            found.push(("engine error".into(), format!("{}: {}", label, e)));
            return finish(c, found, g.number, max_ex);
        }
    };
    let start = st;
    let start_rows = rows.clone();
    let mut w = Writer::new(teams, g.picks, HpMode::Public);
    let text = |ls: Vec<Line>| -> Vec<String> { ls.iter().map(|l| l.to_string()).collect() };
    let mut logs: Vec<Vec<String>> = vec![text(w.start(&st, &rows))];
    let mut fired: Vec<Vec<&'static str>> = vec![w.inferred.iter().map(|x| x.rule).collect()];
    let mut eng: Vec<EngStep> = Vec::new();
    let mut capped = false;
    while let Some((_, asked)) = engine_decision(&st) {
        if eng.len() >= STEP_CAP {
            capped = true;
            break;
        }
        let Some(chosen) = random_choices(&st, asked, &mut rng) else {
            *c.left_out.entry(LEFT_ENGINE.into()).or_default() += 1;
            found.push(("engine error".into(), format!("{}: a position with no legal choice", label)));
            return finish(c, found, g.number, max_ex);
        };
        rows.clear();
        let before = st;
        if let Err(e) = st.step_doubles(chosen, &mut o, Some(&mut rows)) {
            *c.left_out.entry(LEFT_ENGINE.into()).or_default() += 1;
            found.push(("engine error".into(), format!("{} step {}: {}", label, eng.len(), e)));
            return finish(c, found, g.number, max_ex);
        }
        logs.push(text(w.step(&chosen, &rows, &st)));
        fired.push(w.inferred.iter().map(|x| x.rule).collect());
        eng.push(EngStep { rows: rows.clone(), before, after: st, chosen });
    }
    c.steps += eng.len();
    c.ended += st.ended as usize;
    c.capped += capped as usize;
    c.unimplemented += (st.unimpl.count > 0) as usize;
    // read back
    let mut lines: Vec<Line> = Vec::new();
    for t in logs.iter().flatten() {
        match parse(t) {
            Ok(l) => {
                if !l.is_ignored() && &l.to_string() != t {
                    c.print_diffs += 1;
                    found.push(("writer line printed back differently".into(), format!("{}: {}", label, t)));
                }
                lines.push(l);
            }
            Err(e) => {
                c.parse_errors += 1;
                found.push(("writer line does not parse".into(), format!("{}: {} <- {}", label, t, e)));
            }
        }
    }
    if let Some(r) = refusal(&lines) {
        *c.left_out.entry(r.text().into()).or_default() += 1;
        return finish(c, found, g.number, max_ex);
    }
    // the members each side brought are given (a member never seen is completed in the second count below)
    let read = match infer_given(&lines, Some(&g.picks)) {
        Ok(r) => r,
        Err(e) => {
            *c.left_out.entry(LEFT_PICKS.into()).or_default() += 1;
            found.push(("picks not read".into(), format!("{}: {:?}", label, e)));
            return finish(c, found, g.number, max_ex);
        }
    };
    if let Ok(plain) = infer(&lines) {
        for side in 0..2 {
            let p = &plain[side];
            c.sides_unseen += ((p.seen as usize) < BROUGHT) as usize;
            for i in (0..BROUGHT).filter(|&i| p.completed[i]) {
                c.completed += 1;
                c.completed_equal += g.picks[side].contains(&p.order[i]) as usize;
            }
        }
    }
    c.sides += 2;
    c.sides_mirrored += read[0].mirror as usize + read[1].mirror as usize;
    // the engine's game relabelled into the read's frame
    let rl = Relabel::new(&g.picks, &read);
    let mlogs: Vec<Vec<String>> = logs.iter().map(|v| v.iter().map(|t| rl.line(t)).collect()).collect();
    let mstart = rl.state(&start);
    let mstart_rows: Vec<Row> = start_rows.iter().map(|r| rl.row(r)).collect();
    let msteps: Vec<EngStep> = eng
        .iter()
        .map(|e| EngStep { rows: e.rows.iter().map(|r| rl.row(r)).collect(), before: rl.state(&e.before), after: rl.state(&e.after), chosen: rl.chosen(&e.chosen) })
        .collect();
    let picks = [read[0].order, read[1].order];
    // INGEST_GAME_DUMP=<number>: that game's lines as read, by step, and the engine's rows
    if std::env::var("INGEST_GAME_DUMP").map_or(false, |d| d == g.number.to_string()) {
        for (k, v) in mlogs.iter().enumerate() {
            let rows = if k == 0 { &mstart_rows } else { &msteps[k - 1].rows };
            let mut t = format!("{} step {}
", label, k as i64 - 1);
            for l in v {
                t += &format!("    L {}
", l);
            }
            for r in rows {
                t += &format!("    R {:?}
", r);
            }
            found.push(("game dump".into(), t));
        }
    }
    let tin = TapeIn { label: &label, logs: &mlogs, teams: g.teams, picks, mirror: [read[0].mirror, read[1].mirror], start: &mstart, start_rows: &mstart_rows, steps: &msteps, capped, public: true, play: false, recs: &[] };
    let mut ex = |k: String, t: String| found.push((k, t));
    let Some(fsteps) = follower::check(&tin, &mut c.follow, &mut ex) else { return finish(c, found, g.number, max_ex) };
    c.reveals = crate::reveal::check::game(&fsteps, &lines, [&g.teams[0], &g.teams[1]], &g.picks, &label, max_ex);
    c.guess = crate::guess::check::game(&fsteps, [&g.teams[0], &g.teams[1]], &picks, &NO_OVERRIDES, &crate::guess::check::Plain, &label, max_ex);
    // the lines as played, read with the mirror flag, give the same steps
    super::mirrored::check_flagged(&lines, &read, &fsteps, &label, &mut c.mirror, &mut ex);
    state::check(&tin, &fsteps, &mut c.state, &mut ex);
    super::cut::check(&tin, Some((&lines, [read[0].mirror, read[1].mirror])), &fsteps, &mut c.cut, &mut ex);
    // the second count, in the engine's own frame: the read with members never seen completed
    let own = TapeIn { label: &label, logs: &logs, teams: g.teams, picks: g.picks, mirror: [false; 2], start: &start, start_rows: &start_rows, steps: &eng, capped, public: true, play: false, recs: &[] };
    super::mirrored::completed(&own, &lines, &mut c.mirror, &mut ex);
    // the writer's rules: right when the step's rows read back equal
    for (k, rules) in fired.iter().enumerate() {
        let equal = c.follow.step_equal.get(k).copied().unwrap_or(false);
        for r in rules {
            let e = c.writer_rules.entry(r.to_string()).or_default();
            e.0 += 1;
            e.1 += equal as usize;
        }
    }
    view_hp(&tin, &fsteps, &mut c, &mut ex);
    finish(c, found, g.number, max_ex)
}

/// The view of each seat, kept on the Follower's rows and the built States: at every decision each opposing
/// Pokémon on the field shows the built HP rounded up.
fn view_hp(t: &TapeIn, fsteps: &[crate::follow::Step], c: &mut GameCounts, ex: follower::Example) {
    let six = |v: &Vec<MonSpec>| -> Option<[MonSpec; 6]> { v.as_slice().try_into().ok() };
    let n = t.steps.len() + t.capped as usize;
    let (Some(t0), Some(t1)) = (six(&t.teams[0]), six(&t.teams[1])) else {
        c.view_hp_skipped += n;
        ex("view HP not checked".into(), format!("{}: a roster not of six", t.label));
        return;
    };
    let teams = [t.teams[0].as_slice(), t.teams[1].as_slice()];
    let mut views = [DView::preview(0, &t0, &t1), DView::preview(1, &t1, &t0)];
    for k in 0..n {
        // the decision asked before step k, after the rows of the steps before it; the views stop at the first
        // decision they cannot follow, and every decision from there is counted
        let built = (|| {
            let (fs, prev) = (fsteps.get(k + 1)?, fsteps.get(k)?);
            let (dec, rec) = (fs.decision.as_ref()?, fs.record.as_ref()?);
            Some((build(rec, teams, &t.picks, dec, &NO_OVERRIDES).ok()?, prev))
        })();
        let Some((b, prev)) = built else {
            c.view_hp_skipped += n - k;
            ex("view HP not checked".into(), format!("{} decision {} and the {} after it", t.label, k, n - k - 1));
            break;
        };
        let s = &b.state;
        for seat in 0..2 {
            if k == 0 {
                views[seat].start(s, t.picks[seat], t.picks[1 - seat], &prev.rows);
            } else {
                views[seat].update(s, t.picks[1 - seat], &prev.rows);
            }
        }
        let truth = t.steps.get(k).map_or_else(|| t.steps.last().map_or(t.start, |e| &e.after), |e| &e.before);
        for seat in 0..2 {
            let opp = 1 - seat;
            let sd = &s.sides[opp];
            for pos in 0..MAX_ACTIVE {
                let Some(slot) = sd.slot_at(pos) else { continue };
                let m = &sd.mons[slot];
                if m.fainted {
                    continue;
                }
                let r = t.picks[opp][slot] as usize;
                let v = &views[seat].sides[1].mons[r];
                c.view_hp_checked += 1;
                if v.hp_pct != opp_pct(m.hp, m.maxhp) {
                    c.view_hp_wrong += 1;
                    ex("view HP".into(), format!("{} decision {}: p{} slot {} view {} built {}/{}", t.label, k, opp + 1, slot, v.hp_pct, m.hp, m.maxhp));
                }
                let e = &truth.sides[opp].mons[slot];
                if let crate::line::Hp::Value { hp, .. } = crate::hp::public(e.hp, e.maxhp) {
                    c.view_hp_above_log += (v.hp_pct > hp as f32) as usize;
                }
            }
        }
    }
}

fn finish(mut c: GameCounts, found: Vec<(String, String)>, number: usize, max_ex: usize) -> GameCounts {
    for (k, t) in found {
        let e = c.examples.entry(k.clone()).or_default();
        if e.len() < max_ex || k == "game dump" {
            e.push((number, t));
        }
    }
    c
}

/// The online reading on one engine game: the game played as `run_game` plays it, written with HP as a percent
/// for both sides, or (`mixed`) once per seat with that seat's side exact and the other a percent, then read line
/// by line through the online reader as each seat and compared with the offline reading (`online::check_game`).
/// Returns the counts and the examples (kind, text).
pub fn run_online(g: &GameIn, mixed: bool) -> (super::online::OnlineCounts, Vec<(String, String)>) {
    use super::online::{check_game_offers, OnlineCounts, Offers, REVIVAL_TEAMS};
    let mut c = OnlineCounts::default();
    let mut found: Vec<(String, String)> = Vec::new();
    let label = format!("{} game {}", g.set, g.number);
    let refused = |c: &mut OnlineCounts, why: &str| *c.n.entry(format!("games left out: {}", why)).or_default() += 1;
    if g.teams.iter().flatten().any(|s| is_illusion_user(s.species)) {
        refused(&mut c, Refusal::Illusion.text());
        return (c, found);
    }
    let mut o = Seeded::new(g.seed);
    let mut rng = Rng::new(g.seed ^ 0x5851_f42d_4c95_7f2d);
    let mut rows: Vec<Row> = Vec::new();
    let teams = [g.teams[0].as_slice(), g.teams[1].as_slice()];
    let Ok(mut st) = State::start_doubles(teams, g.picks, &mut o, Some(&mut rows)) else {
        refused(&mut c, LEFT_ENGINE);
        return (c, found);
    };
    if g.teams.iter().flatten().any(|m| m.moves.contains(&cg_engine::sim::data::moves::REVIVALBLESSING)) {
        *c.n.entry(REVIVAL_TEAMS.to_string()).or_default() += 1;
    }
    let modes: Vec<HpMode> = if mixed { vec![HpMode::Mixed(0), HpMode::Mixed(1)] } else { vec![HpMode::Public] };
    let mut ws: Vec<Writer> = modes.iter().map(|&m| Writer::new(teams, g.picks, m)).collect();
    let mut texts: Vec<Vec<String>> = ws.iter_mut().map(|w| w.start(&st, &rows).iter().map(|l| l.to_string()).collect()).collect();
    let mut steps = 0;
    // what the engine's request shows of each side's locks at each turn decision
    let mut offers: Vec<Option<Offers>> = Vec::new();
    while let Some((kind, asked)) = engine_decision(&st) {
        if steps >= STEP_CAP {
            break;
        }
        offers.push((kind == crate::follow::Kind::Turn).then(|| engine_offers(&st)));
        let Some(chosen) = random_choices(&st, asked, &mut rng) else {
            refused(&mut c, LEFT_ENGINE);
            return (c, found);
        };
        rows.clear();
        if st.step_doubles(chosen, &mut o, Some(&mut rows)).is_err() {
            refused(&mut c, LEFT_ENGINE);
            return (c, found);
        }
        for (w, t) in ws.iter_mut().zip(texts.iter_mut()) {
            t.extend(w.step(&chosen, &rows, &st).iter().map(|l| l.to_string()));
        }
        steps += 1;
    }
    for (k, t) in texts.iter().enumerate() {
        let lines: Vec<Line> = t.iter().filter_map(|x| parse(x).ok()).collect();
        // a game left out is counted once, not once per seat's writing
        if lines.len() != t.len() {
            if k == 0 {
                refused(&mut c, "a written line does not parse");
            }
            continue;
        }
        if let Some(r) = refusal(&lines) {
            if k == 0 {
                refused(&mut c, r.text());
            }
            continue;
        }
        let seats: &[usize] = if mixed { &[k][..] } else { &[0, 1] };
        let mut ex = |a: String, b: String| found.push((a, b));
        check_game_offers(&label, &lines, g.picks, teams, seats, &offers, &mut c, &mut ex);
    }
    // a game read once per seat is still one game
    if let Some(n) = c.n.get_mut(super::online::TAPES) {
        *n = (*n).min(1);
    }
    (c, found)
}

/// The locks the engine's request shows at a turn decision: a move position whose Pokémon has a locked move (a
/// rampage, a recharge, a charging move, Uproar) is locked; positions as the game shows them.
pub fn engine_offers(st: &State) -> super::online::Offers {
    let o = st.doubles_options();
    let mut out = [[None; 2]; 2];
    for side in 0..2 {
        for pos in 0..MAX_ACTIVE.min(2) {
            let Some(slot) = st.sides[side].slot_at(pos) else { continue };
            if o[side].pos[pos].kind == PosKind::Move {
                out[side][pos] = Some(st.locked_move((side, slot)).is_some());
            }
        }
    }
    out
}
