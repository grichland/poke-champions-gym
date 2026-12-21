//! A guessed version of the hidden side as an ordinary per-seat game waiting on our seat's
//! decision.
//!
//! - `replay`: the record followed again with the version's picks, each step built from the record,
//!   our exact sheet and the version's six builds, and the two seats' views (and open views) fed
//!   from the rows and the built States step by step, as the replay environment feeds them. Our
//!   seat's earlier asked decisions keep their open observation (the history).
//! - `from_version`: the per-seat slot from the State of the last visit, its views and its picks.
//!   `truth` is the guessed State's own options; a pair mask given for our seat only takes pairs
//!   away (`masked_pairs`).
//! - Numbering: `decision` counts the decisions asked of our seat before this one; the slot waits
//!   on it with `asked_in_game = decision + 1`, as a slot of the environment does after asking it.
//! - A decision where our seat has exactly one pair is not a version's decision (the engine and the
//!   replay environment play it without asking): `from_version` refuses it (`SINGLE_PAIR`), and the
//!   history leaves such earlier decisions out.

pub mod call;
pub mod compare;
pub mod track;

use crate::doubles::{layout, offered, DCtx, DKind, DPending, DSlot, N_ACTIONS, N_PAIRS};
use crate::teams::{mix, Team};
use cg_engine::sim::data::Overrides;
use cg_engine::sim::doubles::DSideOptions;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{State, SIDES};
use cg_engine::sim::{Kind, MonSpec, Row};
use ingest::build::{build, Fill};
use ingest::follow::{self, Follower, Step};
use ingest::line::Line;
use obs::doubles::open::{observe_open_into, open_ready, DOpen, OpenEntries, OpenKind};
use players::doubles::view::DView;

/// What a version's slot is made from (the last visit of its replay and the caller's numbers).
#[derive(Clone, Debug)]
pub struct VersionParts {
    /// the built State at the decision
    pub state: State,
    /// ours exact; theirs the version's six builds
    pub rosters: [Team; 2],
    /// the pool indices of the two teams
    pub team_ids: [usize; 2],
    /// roster index by brought slot, as followed
    pub picks: follow::Picks,
    /// both seats' views at the decision
    pub views: [DView; 2],
    /// both seats' open views at the decision
    pub open_views: [DView; 2],
    /// our seat, and Turn or Replace
    pub ours: u8,
    pub kind: DKind,
    /// the game's own pair mask for our seat; it only takes pairs away
    pub ours_mask: Option<[[u8; 45]; 45]>,
    /// the rows of the last step
    pub rows: Vec<Row>,
    /// the slot's episode number
    pub episode: u64,
    /// the slot's episode seed
    pub episode_seed: u64,
    /// decisions asked of our seat before this one
    pub decision: u64,
    /// engine steps played before the decision
    pub steps: u32,
}

fn deciding(k: Kind) -> bool {
    matches!(k, Kind::Turn | Kind::Replace)
}

/// The named reason of a refused decision where our seat has exactly one pair.
pub const SINGLE_PAIR: &str = "single_pair";

/// The refusal text of such a decision.
pub fn single_pair_error() -> String {
    format!("{}: our seat has one legal pair at this decision (no versions; the game plays that pair)", SINGLE_PAIR)
}

/// Whether an error of `from_version` or `versions_for` is the single-pair refusal.
pub fn is_single_pair(e: &str) -> bool {
    e.contains(SINGLE_PAIR)
}

/// The named reason of a version that leaves our seat one pair where the given mask holds two or
/// more.
pub const VERSION_ONE_PAIR: &str = "version_one_pair";

/// The error text of such a version (the call drops it and counts it).
pub fn version_one_pair_error() -> String {
    format!("{}: the version leaves our seat one pair where the given mask holds more", VERSION_ONE_PAIR)
}

/// Whether an error of `from_version` is a version leaving our seat one pair against the given
/// mask.
pub fn is_version_one_pair(e: &str) -> bool {
    e.contains(VERSION_ONE_PAIR)
}

/// The pairs of `t` that a given mask also allows.
pub fn masked_pairs(t: &DSideOptions, m: &[[u8; 45]; 45]) -> [bool; N_PAIRS] {
    let mut p = layout::pair_mask(t);
    for (k, x) in p.iter_mut().enumerate() {
        *x &= m[k / 45][k % 45] != 0;
    }
    p
}

/// The per-seat slot of a version (module doc). Errors: the State has ended; neither seat has a
/// decision; a pick is not four distinct roster indices; the kind is not the State's for our seat;
/// the given mask leaves our seat no pair; our seat's pairs (with the given mask) are exactly one
/// (`SINGLE_PAIR`, or `VERSION_ONE_PAIR` when the given mask holds two or more).
pub fn from_version(cx: &mut DCtx, p: VersionParts) -> Result<DSlot, String> {
    let _ = &cx;
    if p.state.ended {
        return Err("from_version: the State has ended".into());
    }
    let ours = p.ours as usize;
    if ours >= SIDES {
        return Err(format!("from_version: seat {} (0 or 1)", p.ours));
    }
    for side in &p.picks {
        if side.iter().any(|&x| x as usize >= players::doubles::view::ROSTER) || (0..4).any(|i| side[..i].contains(&side[i])) {
            return Err(format!("from_version: picks {:?} are not four distinct roster indices", side));
        }
    }
    let truth = p.state.doubles_options();
    if !deciding(truth[0].kind) && !deciding(truth[1].kind) {
        return Err("from_version: no decision and not ended".into());
    }
    let want = match p.kind {
        DKind::Turn => Kind::Turn,
        DKind::Replace => Kind::Replace,
        DKind::Preview => return Err("from_version: a version has no preview decision".into()),
    };
    if truth[ours].kind != want {
        return Err(format!("from_version: the State asks our seat for {:?}, not {:?}", truth[ours].kind, p.kind));
    }
    let own = layout::pair_mask(&truth[ours]);
    if !own.iter().any(|x| *x) {
        return Err("from_version: our seat has no legal pair".into());
    }
    let given = match &p.ours_mask {
        Some(m) => masked_pairs(&truth[ours], m),
        None => own,
    };
    // with a given mask, the single-pair refusal is the mask's alone
    let shown = p.ours_mask.map(|m| m.iter().flatten().filter(|x| **x != 0).count());
    match given.iter().filter(|x| **x).count() {
        0 => return Err("from_version: the given mask leaves our seat no legal pair".into()),
        1 if shown.map_or(false, |n| n >= 2) => return Err(format!("from_version: {}", version_one_pair_error())),
        1 => return Err(format!("from_version: {}", single_pair_error())),
        _ => {}
    }
    let mut s = DSlot::new(0, p.rosters);
    s.team_ids = p.team_ids;
    s.state = p.state;
    s.in_preview = false;
    s.picks = [Some(p.picks[0]), Some(p.picks[1])];
    s.episode = p.episode;
    s.draw_episode = p.episode;
    s.episode_seed = p.episode_seed;
    s.steps = p.steps;
    s.views = p.views;
    s.open_views = Some(Box::new(p.open_views));
    s.rows = p.rows;
    s.seat_mode = Some(["random", "random"]);
    s.truth = truth;
    for side in 0..SIDES {
        s.opts[side] = offered(&s.state, side, &truth[side]);
    }
    s.pending = DPending { seat: p.ours, kind: p.kind, pos: 0 };
    s.mask = [false; N_ACTIONS];
    s.fresh = false;
    s.act_rows.clear();
    s.act_steps = 0;
    s.decision = p.decision;
    s.asked_in_game = p.decision + 1;
    s.rng = Seeded::new(mix(p.episode_seed, p.decision));
    s.keep_end = true;
    s.ended = false;
    // our seat 1 waits while seat 0 decides too: seat 0's pair is its first legal one (a turn's
    // pairs are both given by `expand`; this only plays a replace)
    if ours == 1 && deciding(truth[0].kind) {
        let m = layout::pair_mask(&truth[0]);
        if let Some(first) = (0..N_PAIRS).find(|&k| m[k]) {
            let (l, r) = layout::unpair(first as u16);
            s.chosen[0] = [layout::pos_choice(&truth[0].pos[0], l), layout::pos_choice(&truth[0].pos[1], r)];
        }
    }
    Ok(s)
}

/// One of our seat's earlier asked decisions, as its open observation showed it.
#[derive(Clone, Debug)]
pub struct HistEntry {
    /// the decision's number among our seat's asked decisions
    pub decision: u64,
    /// the reader's step it was asked at
    pub step: usize,
    /// the values the builder set by a rule at that step
    pub fills: Vec<Fill>,
    /// the open observation
    pub obs: Box<DOpen>,
    /// the observation's batch entries
    pub entries: OpenEntries,
}

/// A version's replay at its last visit.
#[derive(Clone, Debug)]
pub struct Replayed {
    /// the built State at the last visit
    pub state: State,
    /// both seats' views
    pub views: [DView; 2],
    /// both seats' open views
    pub open_views: [DView; 2],
    /// the rows of the last step
    pub rows: Vec<Row>,
    /// engine steps before the last visit
    pub steps: u32,
    /// the kind of the last visit's decision
    pub kind: DKind,
    /// decisions asked of our seat before the last
    pub decision: u64,
    /// our seat's earlier asked decisions, oldest first
    pub history: Vec<HistEntry>,
    /// the values the builder set by a rule at the last visit
    pub fills: Vec<Fill>,
}

/// The Follower over `lines` with the brought order `order` and the mirror; its steps.
pub fn follow_steps(lines: &[Line], order: follow::Picks, mirror: [bool; 2]) -> Result<Vec<Step>, String> {
    let mut f = Follower::new_mirrored(order, mirror);
    for l in lines {
        f.feed(l).map_err(|s| format!("the reader stopped at a {} line: {}", l.kind(), stop_word(&s)))?;
    }
    f.finish().map_err(|s| format!("the reader stopped at the end: {}", stop_word(&s)))?;
    Ok(f.take_steps())
}

fn stop_word(s: &follow::Stop) -> String {
    let t = format!("{:?}", s);
    t.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string()
}

/// The open kind of a decision of the reader at a built State.
pub fn open_kind_of(k: follow::Kind) -> OpenKind {
    match k {
        follow::Kind::Turn => OpenKind::Turn,
        follow::Kind::EndReplace => OpenKind::ReplaceEnd,
        follow::Kind::MidReplace => OpenKind::ReplaceMid,
    }
}

/// The replay of one version (module doc): `steps` from `follow_steps` with `order`, `sheets` by
/// side, our seat `seat`. The last step must ask our seat.
pub fn replay(steps: &[Step], order: follow::Picks, sheets: [&[MonSpec; 6]; 2], seat: usize, ov: &Overrides) -> Result<Replayed, String> {
    if steps.len() < 2 {
        return Err("no decision in the log".into());
    }
    let last = steps.len() - 1;
    let ld = steps[last].decision.as_ref().ok_or("the last step has no decision")?;
    if !ld.asked[seat] {
        return Err("the last decision does not ask the seat".into());
    }
    let mut views = [DView::preview(0, sheets[0], sheets[1]), DView::preview(1, sheets[1], sheets[0])];
    let mut open_views = [DView::preview_open(0, sheets[0], sheets[1]), DView::preview_open(1, sheets[1], sheets[0])];
    let teams = [&sheets[0][..], &sheets[1][..]];
    let mut history = Vec::new();
    let mut asked = 0u64;
    let mut state = State::default();
    let mut fills = Vec::new();
    for (j, s) in steps.iter().enumerate().skip(1) {
        let (Some(d), Some(rec)) = (&s.decision, &s.record) else { return Err(format!("step {} has no decision or record", j)) };
        let built = build(rec, teams, &order, d, ov).map_err(|e| format!("the builder at step {}: {}", j, ingest::game::class_word(&e)))?;
        state = built.state;
        let built_fills = built.fills;
        for w in 0..2 {
            if j == 1 {
                views[w].start(&state, order[w], order[1 - w], &steps[0].rows);
                open_views[w].start(&state, order[w], order[1 - w], &steps[0].rows);
            } else {
                views[w].update(&state, order[1 - w], &steps[j - 1].rows);
                open_views[w].update(&state, order[1 - w], &steps[j - 1].rows);
            }
        }
        if j < last && d.asked[seat] {
            let truth = state.doubles_options();
            // a decision with one pair is not asked by the game: not in the history
            let pairs = layout::pair_mask(&truth[seat]).iter().filter(|x| **x).count();
            if pairs >= 2 {
                let v = &open_views[seat];
                open_ready(v).map_err(|e| format!("an earlier decision's open view: {}", e))?;
                let kind = open_kind_of(d.kind);
                let mut o = Box::<DOpen>::default();
                observe_open_into(v, &truth[seat], kind, o.out());
                let entries = OpenEntries { seat: seat as u8, kind: kind.code(), slot: 0, episode: 0, decision: asked as i64, turn: v.turn, pending: 1, has_decision: 1 };
                history.push(HistEntry { decision: asked, step: j, fills: built_fills.clone(), obs: o, entries });
            }
        }
        if j < last && d.asked[seat] {
            asked += 1;
        }
        fills = built_fills;
    }
    let kind = if ld.kind == follow::Kind::Turn { DKind::Turn } else { DKind::Replace };
    Ok(Replayed { state, views, open_views, rows: steps[last - 1].rows.clone(), steps: (last - 1) as u32, kind, decision: asked, history, fills })
}
