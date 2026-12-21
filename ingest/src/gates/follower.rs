//! The Follower's checks on one tape, against the engine's replay of it: the rows a doubles view reads, the
//! views themselves, the choices each position is allowed, the decisions one for one with the tape's steps,
//! and the picks read from the log alone.

use super::KindCount;
use crate::follow::{Decision, Follower, Kind, Step, Stop, BROUGHT};
use crate::label::{fits, legal, shows_one};
use crate::line::{parse, Line};
use crate::picks;
use cg_engine::sim::data::*;
use cg_engine::sim::doubles::PosChoice;
use cg_engine::sim::log::{Fx, ItemWhat, Row, Who};
use cg_engine::sim::options::Kind as OptKind;
use cg_engine::sim::state::State;
use cg_engine::sim::MonSpec;
use players::doubles::view::DView;
use std::collections::BTreeMap;

/// The left-out reason of a tape whose teams are not two rosters of six.
pub const LEFT_NOT_SIX: &str = "a roster that is not six";

/// The fixed exemption of Shell Bell's heal after a redirected move: the engine's Hp row names the Pokémon the
/// move was aimed at, the log the Pokémon that was hit; the row pair and the views that differ only in which
/// Pokémon is marked as holding Shell Bell are exempt.
pub const EXEMPT_SHELL_BELL: &str = "Shell Bell's heal after a redirected move (its row pair; views differing only in the Shell Bell holder)";
/// Its exact count of row pairs on the tapes: any other number fails.
pub const SHELL_BELL_ROWS: usize = 2;
/// Its exact count of differing views on the tapes: any other number fails.
pub const SHELL_BELL_VIEWS: usize = 3;

/// The engine's side of one step.
pub struct EngStep {
    pub rows: Vec<Row>,
    /// The State the step's decision was asked at.
    pub before: State,
    pub after: State,
    pub chosen: [Option<[PosChoice; 2]>; 2],
}

/// Choice counts under one rule.
#[derive(Clone, Copy, Debug, Default)]
pub struct WhyCount {
    pub positions: usize,
    pub fully: usize,
    pub partly: usize,
    pub unseen: usize,
    /// The tape's choice is not allowed.
    pub outside: usize,
    /// The log shows the choice but more than one is allowed.
    pub not_one: usize,
}

#[derive(Clone, Debug, Default)]
/// The counts of the Follower's checks, summed over tapes.
pub struct FollowCounts {
    pub left_out: BTreeMap<String, usize>,
    pub followed: usize,
    /// Tapes where the Follower met a line it could not place.
    pub unplaced: usize,
    // rows
    pub rows: BTreeMap<String, KindCount>,
    /// Unmatched rows by their projection with the Pokémon left out ("E" engine only, "F" follower only).
    pub row_diff: BTreeMap<String, usize>,
    pub rows_hp_no_line: usize,
    /// Rows and views under the Shell Bell exemption.
    pub shell_bell_rows: usize,
    pub shell_bell_views: usize,
    pub boosts_collapsed: usize,
    /// The engine's stage changes (one per Pokémon, stat and amount) and those not matched on either side.
    pub boost_stages: usize,
    pub boost_stages_differ: usize,
    pub encore_filled: usize,
    pub steps_rows_equal: usize,
    pub steps_compared: usize,
    /// Steps whose engine rows hold each of the named mechanics.
    pub covered: BTreeMap<String, usize>,
    // views
    pub views_compared: usize,
    pub views_differ: usize,
    // choices
    pub choices: BTreeMap<String, WhyCount>,
    pub never_played_positions: usize,
    // structure
    pub engine_kinds: BTreeMap<String, usize>,
    pub follower_kinds: BTreeMap<String, usize>,
    pub kind_mismatch: usize,
    pub asked_mismatch: usize,
    pub count_mismatch: usize,
    pub capped: usize,
    // picks
    pub pick_sides: usize,
    pub came_out_not_picked: usize,
    pub leads_wrong: usize,
    /// The leads right but the order of the picks not the one the interface fixes.
    pub order_wrong: usize,
    /// Sides where both other members came out, and those of them in the tape's order (not gated).
    pub others_both_seen: usize,
    pub others_in_tape_order: usize,
    pub completed: usize,
    pub completed_equal: usize,
    pub mirrored: usize,
    pub sides_unseen_pick: usize,
    /// The last game read: whether the start's rows and then each step's were equal (not merged).
    pub step_equal: Vec<bool>,
}

impl FollowCounts {
    /// Adds another tally's counts.
    pub fn merge(&mut self, o: FollowCounts) {
        let add = |a: &mut BTreeMap<String, usize>, b: BTreeMap<String, usize>| {
            for (k, v) in b {
                *a.entry(k).or_default() += v;
            }
        };
        add(&mut self.left_out, o.left_out);
        add(&mut self.covered, o.covered);
        add(&mut self.row_diff, o.row_diff);
        add(&mut self.engine_kinds, o.engine_kinds);
        add(&mut self.follower_kinds, o.follower_kinds);
        self.followed += o.followed;
        self.unplaced += o.unplaced;
        for (k, v) in o.rows {
            let e = self.rows.entry(k).or_default();
            e.compared += v.compared;
            e.equal += v.equal;
            e.tape_only += v.tape_only;
            e.writer_only += v.writer_only;
        }
        for (k, v) in o.choices {
            let e = self.choices.entry(k).or_default();
            e.positions += v.positions;
            e.fully += v.fully;
            e.partly += v.partly;
            e.unseen += v.unseen;
            e.outside += v.outside;
            e.not_one += v.not_one;
        }
        self.rows_hp_no_line += o.rows_hp_no_line;
        self.shell_bell_rows += o.shell_bell_rows;
        self.shell_bell_views += o.shell_bell_views;
        self.boosts_collapsed += o.boosts_collapsed;
        self.boost_stages += o.boost_stages;
        self.boost_stages_differ += o.boost_stages_differ;
        self.encore_filled += o.encore_filled;
        self.steps_rows_equal += o.steps_rows_equal;
        self.steps_compared += o.steps_compared;
        self.views_compared += o.views_compared;
        self.views_differ += o.views_differ;
        self.never_played_positions += o.never_played_positions;
        self.kind_mismatch += o.kind_mismatch;
        self.asked_mismatch += o.asked_mismatch;
        self.count_mismatch += o.count_mismatch;
        self.capped += o.capped;
        self.pick_sides += o.pick_sides;
        self.came_out_not_picked += o.came_out_not_picked;
        self.leads_wrong += o.leads_wrong;
        self.order_wrong += o.order_wrong;
        self.others_both_seen += o.others_both_seen;
        self.others_in_tape_order += o.others_in_tape_order;
        self.completed += o.completed;
        self.completed_equal += o.completed_equal;
        self.mirrored += o.mirrored;
        self.sides_unseen_pick += o.sides_unseen_pick;
    }

    /// Engine rows and Follower rows that did not match, over every kind.
    pub fn row_mismatches(&self) -> usize {
        self.rows.values().map(|c| c.tape_only + c.writer_only).sum()
    }
    /// Steps where the tape's choice is not allowed.
    pub fn choice_outside(&self) -> usize {
        self.choices.values().map(|c| c.outside).sum()
    }
    /// Steps where the log shows the choice but more than one is allowed.
    pub fn choice_not_one(&self) -> usize {
        self.choices.values().map(|c| c.not_one).sum()
    }
    /// Decisions whose kind, seats asked or count differ from the engine's.
    pub fn structure_mismatches(&self) -> usize {
        self.kind_mismatch + self.asked_mismatch + self.count_mismatch
    }
    /// Pick errors: a Pokémon that came out though not picked, wrong leads, a wrong order.
    pub fn pick_mismatches(&self) -> usize {
        self.came_out_not_picked + self.leads_wrong + self.order_wrong
    }
}

/// Examples are kept by the caller through this.
pub type Example<'a> = &'a mut dyn FnMut(String, String);

pub(crate) fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Turn => "turn",
        Kind::EndReplace => "replace at the end of a turn",
        Kind::MidReplace => "replace in the middle of a turn",
    }
}

/// The kind of decision the engine asks at a State, and the sides it asks.
pub(crate) fn engine_decision(s: &State) -> Option<(Kind, [bool; 2])> {
    if s.ended {
        return None;
    }
    let o = s.doubles_options();
    let asked = [0, 1].map(|i| matches!(o[i].kind, OptKind::Turn | OptKind::Replace));
    let kind = if !s.mid_turn {
        Kind::Turn
    } else if s.queue.len == 0 {
        Kind::EndReplace
    } else {
        Kind::MidReplace
    };
    Some((kind, asked))
}

// --------------------------------------------------------------------------------------------- rows

fn fx_class(f: Fx) -> String {
    match f {
        Fx::Item(i) => format!("item {}", i.id()),
        Fx::Ability(a) => format!("ability {}", a.id()),
        _ => "other".into(),
    }
}

fn item_class(f: Fx) -> String {
    match f {
        Fx::Item(i) => format!("item {}", i.id()),
        _ => "other".into(),
    }
}

fn of_if_held(by: Fx, of: Option<Who>) -> Option<Who> {
    match by {
        Fx::Item(_) | Fx::Ability(_) => of,
        _ => None,
    }
}

/// A row as a doubles view reads it; None for the kinds it does not read.
pub fn project(r: &Row) -> Option<String> {
    Some(match *r {
        Row::Turn(n) => format!("turn {}", n),
        Row::Enter { p, forced } => format!("enter {:?} forced {}", p, forced),
        Row::VolatileEnd { p, c, by } => format!("volatile_end {:?} {} {:?}", p, c.id(), by),
        Row::Move { p, mv, target, called_by, .. } => {
            format!("move {:?} {} at {:?} own {}", p, mv.id(), target, called_by == Fx::None)
        }
        Row::Prepare { p, mv } => format!("prepare {:?} {}", p, mv.id()),
        Row::Cant { p, why, mv } => format!("cant {:?} {:?} {}", p, why, mv.id()),
        Row::Volatile { p, c, detail, .. } => {
            if c == conds::DISABLE || c == conds::ENCORE {
                format!("volatile {:?} {} {:?}", p, c.id(), detail)
            } else {
                format!("volatile {:?} {}", p, c.id())
            }
        }
        Row::Pp { p, mv, .. } => format!("pp {:?} {}", p, mv.id()),
        Row::Once { p, fx, of } => format!("once {:?} {:?} {:?}", p, fx, of),
        Row::Hp { p, cause, of, .. } => format!("hp {:?} {} of {:?}", p, fx_class(cause), of),
        Row::Status { p, st, by, of, .. } => format!("status {:?} {:?} {} of {:?}", p, st, fx_class(by), of_if_held(by, of)),
        Row::Cure { p, by, .. } => format!("cure {:?} {}", p, item_class(by)),
        Row::Boost { p, by, .. } => format!("boost {:?} {}", p, item_class(by)),
        Row::Ability { p, ab, .. } => format!("ability {:?} {}", p, ab.id()),
        Row::AbilityChange { p, to, .. } => format!("ability_change {:?} {}", p, to.id()),
        Row::Item { p, item, what, .. } => {
            let gone = matches!(what, ItemWhat::Used | ItemWhat::Removed);
            format!("item {:?} {} {}", p, item.id(), if gone { "gone" } else { "held" })
        }
        Row::MegaStone { p, stone } => format!("mega_stone {:?} {}", p, stone.id()),
        Row::Mega { p, form } => format!("mega {:?} {}", p, form.id()),
        Row::Transform { p, into } => format!("transform {:?} {:?}", p, into),
        Row::Weather { w, by, of } => format!("weather {} {:?} {:?}", w.id(), by, of),
        Row::Field { c, start, by, of } => format!("field {} {} {:?} {:?}", c.id(), start, by, of),
        Row::Side { side, c, what, p, by } => format!("side {} {} {:?} {:?} {:?}", side, c.id(), what, p, by),
        _ => return None,
    })
}

/// The engine Hp rows the log has no line for (no HP changed, not from a move: Disguise, Ice Face). Healing
/// Wish writes its line at full HP too.
fn hp_no_line(r: &Row) -> bool {
    matches!(*r, Row::Hp { before, after, cause, .. } if before == after && !matches!(cause, Fx::Move(_)) && cause != Fx::Cond(conds::HEALINGWISH))
}

/// The projection of a step's rows, with consecutive equal Boost rows made one.
/// `keep_unchanged`: the Follower's rows of a log that shows percents, where a line can leave the shown HP as
/// it was.
fn projected(rows: &[Row], hp_skip: &mut usize, collapsed: &mut usize, keep_unchanged: bool) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = Vec::new();
    for r in rows {
        if !keep_unchanged && hp_no_line(r) {
            *hp_skip += 1;
            continue;
        }
        let Some(p) = project(r) else { continue };
        if r.kind() == "boost" && out.last().map_or(false, |x| x.0 == p) {
            *collapsed += 1;
            continue;
        }
        out.push((p, r.kind()));
    }
    out
}

fn lcs(a: &[(String, &str)], b: &[(String, &str)]) -> (Vec<bool>, Vec<bool>) {
    let (n, m) = (a.len(), b.len());
    let mut t = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[at(i, j)] = if a[i].0 == b[j].0 { t[at(i + 1, j + 1)] + 1 } else { t[at(i + 1, j)].max(t[at(i, j + 1)]) };
        }
    }
    let (mut ma, mut mb) = (vec![false; n], vec![false; m]);
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i].0 == b[j].0 {
            ma[i] = true;
            mb[j] = true;
            i += 1;
            j += 1;
        } else if t[at(i + 1, j)] >= t[at(i, j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
    (ma, mb)
}

/// A projection with the Pokémon it names left out.
fn head(p: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for ch in p.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A step's stage changes, one per Pokémon, stat and amount, with the item that caused it; sorted, since a
/// Boost row of the engine holds every stat one call changed by the same amount.
fn stages(rows: &[Row]) -> Vec<(Who, usize, i8, String)> {
    let mut v = Vec::new();
    for r in rows {
        if let Row::Boost { p, by_stat, by } = *r {
            for (k, &d) in by_stat.iter().enumerate() {
                if d != 0 {
                    v.push((p, k, d, item_class(by)));
                }
            }
        }
    }
    v.sort();
    v
}

/// The stage changes of a step on both sides; unmatched ones are counted and shown.
fn compare_stages(eng: &[Row], fol: &[Row], label: &str, c: &mut FollowCounts, ex: Example) {
    let (a, b) = (stages(eng), stages(fol));
    c.boost_stages += a.len();
    let (mut i, mut j, mut only) = (0, 0, Vec::new());
    while i < a.len() || j < b.len() {
        match (a.get(i), b.get(j)) {
            (Some(x), Some(y)) if x == y => {
                i += 1;
                j += 1;
            }
            (Some(x), y) if y.map_or(true, |y| x < y) => {
                only.push(format!("E {:?}", x));
                i += 1;
            }
            (_, Some(y)) => {
                only.push(format!("F {:?}", y));
                j += 1;
            }
            _ => break,
        }
    }
    if !only.is_empty() {
        c.boost_stages_differ += only.len();
        ex("rows boost stages".into(), format!("{}: {}", label, only.join(", ")));
    }
}

fn compare_rows(eng: &[Row], fol: &[Row], public: bool, label: &str, c: &mut FollowCounts, ex: Example) -> bool {
    compare_stages(eng, fol, label, c, ex);
    let mut skip = 0;
    let mut col = 0;
    let a = projected(eng, &mut skip, &mut col, false);
    let mut col_f = 0;
    let b = projected(fol, &mut 0, &mut col_f, public);
    c.rows_hp_no_line += skip;
    c.boosts_collapsed += col;
    let (mut ma, mut mb) = lcs(&a, &b);
    shell_bell_pairs(&a, &b, &mut ma, &mut mb, c);
    let mut first: Option<String> = None;
    for (x, ok) in a.iter().zip(&ma) {
        let e = c.rows.entry(x.1.to_string()).or_default();
        e.compared += 1;
        if *ok {
            e.equal += 1;
        } else {
            e.tape_only += 1;
            *c.row_diff.entry(format!("E {}", head(&x.0))).or_default() += 1;
            first.get_or_insert(format!("rows engine_only {}", x.1));
        }
    }
    for (x, ok) in b.iter().zip(&mb) {
        if !*ok {
            c.rows.entry(x.1.to_string()).or_default().writer_only += 1;
            *c.row_diff.entry(format!("F {}", head(&x.0))).or_default() += 1;
            first.get_or_insert(format!("rows follower_only {}", x.1));
        }
    }
    c.steps_compared += 1;
    let equal = first.is_none();
    match first {
        None => c.steps_rows_equal += 1,
        Some(k) => {
            let mut t = format!("{}\n", label);
            for (x, ok) in a.iter().zip(&ma) {
                t += &format!("  {} E {}\n", if *ok { " " } else { "!" }, x.0);
            }
            for (x, ok) in b.iter().zip(&mb) {
                t += &format!("  {} F {}\n", if *ok { " " } else { "!" }, x.0);
            }
            ex(k, t);
        }
    }
    equal
}

/// The Shell Bell projection of an Hp row, without its `of`: "hp <p> item shellbell".
fn shell_bell_heal(p: &str) -> Option<&str> {
    let (head, _) = p.split_once(" of ")?;
    (head.starts_with("hp ") && head.ends_with(" item shellbell")).then_some(head)
}

/// An unmatched engine Shell Bell heal and an unmatched Follower one of the same Pokémon in a step are the fixed
/// exemption: both are marked matched and counted.
fn shell_bell_pairs(a: &[(String, &str)], b: &[(String, &str)], ma: &mut [bool], mb: &mut [bool], c: &mut FollowCounts) {
    for i in 0..a.len() {
        let Some(x) = shell_bell_heal(&a[i].0).filter(|_| !ma[i]) else { continue };
        if let Some(j) = (0..b.len()).find(|&j| !mb[j] && shell_bell_heal(&b[j].0) == Some(x)) {
            ma[i] = true;
            mb[j] = true;
            c.shell_bell_rows += 2;
        }
    }
}

fn coverage(rows: &[Row], c: &mut FollowCounts) {
    let mut seen: Vec<&'static str> = Vec::new();
    for r in rows {
        let k = match *r {
            Row::Transform { .. } => "Transform or Imposter",
            Row::Once { fx: Fx::Ability(a), .. } | Row::Ability { ab: a, .. } if a == abilities::COMMANDER => "Commander",
            Row::Volatile { c: x, .. } if x == conds::COMMANDING => "Commander",
            Row::Revive { .. } => "Revival Blessing",
            Row::Mega { .. } => "Mega Evolution",
            _ => continue,
        };
        if !seen.contains(&k) {
            seen.push(k);
            *c.covered.entry(k.to_string()).or_default() += 1;
        }
    }
}

// --------------------------------------------------------------------------------------------- views

fn view_diff(a: &DView, b: &DView) -> String {
    let (x, y) = (format!("{:#?}", a), format!("{:#?}", b));
    let (xl, yl): (Vec<&str>, Vec<&str>) = (x.lines().collect(), y.lines().collect());
    let mut out = String::new();
    let mut n = 0;
    for i in 0..xl.len().max(yl.len()) {
        let (p, q) = (xl.get(i).copied().unwrap_or(""), yl.get(i).copied().unwrap_or(""));
        if p != q {
            // the path of fields above it, for context
            let indent = |l: &str| l.len() - l.trim_start().len();
            let mut ctx: Vec<String> = vec![];
            let mut d = indent(p);
            for (j, l) in xl[..i.min(xl.len())].iter().enumerate().rev() {
                if indent(l) < d {
                    d = indent(l);
                    // a list element's place in its list
                    let k = xl[..j].iter().rev().take_while(|m| indent(m) >= d).filter(|m| indent(m) == d && !m.trim_start().starts_with(['}', ']', ')'])).count();
                    ctx.push(format!("{}#{}", l.trim(), k));
                }
            }
            out += &format!("  at {}\n    engine   {}\n    follower {}\n", ctx.iter().rev().map(|s| s.trim()).collect::<Vec<_>>().join(" "), p.trim(), q.trim());
            n += 1;
            if n >= 6 {
                break;
            }
        }
    }
    out
}

/// Two views with every Pokémon marked as holding Shell Bell in one and unknown in the other made unknown in both.
fn without_shell_bell_marks(a: &DView, b: &DView) -> (DView, DView) {
    use players::doubles::view::ItemSeen;
    let (mut x, mut y) = (*a, *b);
    for side in 0..2 {
        for r in 0..x.sides[side].mons.len() {
            let (p, q) = (&mut x.sides[side].mons[r].item, &mut y.sides[side].mons[r].item);
            let bell = ItemSeen::Held(items::SHELLBELL);
            if (*p == bell && *q == ItemSeen::Unknown) || (*q == bell && *p == ItemSeen::Unknown) {
                *p = ItemSeen::Unknown;
                *q = ItemSeen::Unknown;
            }
        }
    }
    (x, y)
}

fn views_ok(ve: &[DView; 2], vf: &[DView; 2], label: &str, c: &mut FollowCounts, ex: Example) {
    for seat in 0..2 {
        c.views_compared += 1;
        if ve[seat] != vf[seat] {
            let (x, y) = without_shell_bell_marks(&ve[seat], &vf[seat]);
            if x == y {
                c.shell_bell_views += 1;
                continue;
            }
            c.views_differ += 1;
            ex("views differ".into(), format!("{} seat {}
{}", label, seat + 1, view_diff(&x, &y)));
        }
    }
}

// --------------------------------------------------------------------------------------------- choices

fn check_choices(d: &Decision, e: &EngStep, picks: &[[u8; BROUGHT]; 2], label: &str, c: &mut FollowCounts, ex: Example) {
    let opts = e.before.doubles_options();
    for side in 0..2 {
        let Some(cs) = e.chosen[side] else { continue };
        for pos in 0..2 {
            let po = &opts[side].pos[pos];
            let all = legal(po);
            let l = d.labels[side][pos];
            let allowed: Vec<PosChoice> = all.iter().copied().filter(|&x| fits(&l, x, &e.before, side, pos, po, &picks[side])).collect();
            let w = c.choices.entry(format!("{:?}", l.why)).or_default();
            w.positions += 1;
            if allowed.len() == 1 {
                w.fully += 1;
            } else if allowed.len() == all.len() {
                w.unseen += 1;
            } else {
                w.partly += 1;
            }
            let chosen = cs[pos];
            if !allowed.contains(&chosen) {
                w.outside += 1;
                ex(format!("choice outside {:?}", l.why), format!("{} p{} position {}: tape {:?}, label {:?}, allowed {:?}", label, side + 1, pos, chosen, l, allowed));
            } else if shows_one(l.why) && allowed.len() != 1 {
                w.not_one += 1;
                ex(format!("choice not one {:?}", l.why), format!("{} p{} position {}: tape {:?}, label {:?}, allowed {:?}", label, side + 1, pos, chosen, l, allowed));
            }
        }
    }
}

// --------------------------------------------------------------------------------------------- picks

fn check_picks(lines: &[Line], tape: &[[u8; BROUGHT]; 2], c: &mut FollowCounts, label: &str, ex: Example) {
    let Ok(p) = picks::infer(lines) else { return };
    let Ok((came, _)) = picks::came_out(lines) else { return };
    for side in 0..2 {
        let (got, want) = (&p[side], &tape[side]);
        c.pick_sides += 1;
        c.mirrored += got.mirror as usize;
        for i in (0..BROUGHT).filter(|&i| !got.completed[i]) {
            if !want.contains(&got.order[i]) {
                c.came_out_not_picked += 1;
                ex("picks came out, not picked".into(), format!("{} p{}: inferred {:?}, tape {:?}", label, side + 1, got, want));
            }
        }
        let leads = [want[0], want[1]];
        let seen = (got.seen as usize).clamp(2, BROUGHT);
        if got.leads != leads {
            c.leads_wrong += 1;
            ex("picks leads".into(), format!("{} p{}: inferred {:?}, tape {:?}", label, side + 1, got, want));
        } else {
            // the leads in roster order, played the other way round when mirrored; the other two in roster
            // order; completed exactly at the slots whose member never came out
            let played = got.as_played();
            let rising = |s: &[u8]| s.windows(2).all(|w| w[0] < w[1]);
            let completed_ok = (0..BROUGHT).all(|i| got.completed[i] == !came[side].contains(&got.order[i]));
            let ok = rising(&got.order[..2])
                && played[..2] == leads
                && got.mirror == (leads[0] > leads[1])
                && rising(&got.order[2..])
                && completed_ok;
            if !ok {
                c.order_wrong += 1;
                ex("picks order".into(), format!("{} p{}: inferred {:?}, tape {:?}", label, side + 1, got, want));
            }
        }
        if seen == BROUGHT {
            c.others_both_seen += 1;
            if got.as_played()[2..] == want[2..] {
                c.others_in_tape_order += 1;
            }
        }
        if (got.seen as usize) < BROUGHT {
            c.sides_unseen_pick += 1;
        }
        for i in (0..BROUGHT).filter(|&i| got.completed[i]) {
            c.completed += 1;
            if want.contains(&got.order[i]) {
                c.completed_equal += 1;
            }
        }
    }
}

// --------------------------------------------------------------------------------------------- one tape

/// One tape as the checks read it: its logs, teams, picks and the engine's replay.
pub struct TapeIn<'a> {
    pub label: &'a str,
    /// Every record's log lines in order (the start record first).
    pub logs: &'a [Vec<String>],
    pub teams: &'a [Vec<MonSpec>; 2],
    pub picks: [[u8; BROUGHT]; 2],
    /// Each side read mirrored (its positions exchanged from the log's own).
    pub mirror: [bool; 2],
    pub start: &'a State,
    pub start_rows: &'a [Row],
    pub steps: &'a [EngStep],
    pub capped: bool,
    /// HP is shown as a percent: the built HP is checked by the floor and fill rules, not for equality
    pub public: bool,
    /// The play check runs on this game when it falls in the sample.
    pub play: bool,
    /// Each step's tape record (choices, forced outcomes, Showdown's request), in the order of `steps`.
    pub recs: &'a [&'a rig::json::Json],
}

/// The five checks on one tape; the Follower's steps when it read the tape to the end.
pub fn check(t: &TapeIn, c: &mut FollowCounts, ex: Example) -> Option<Vec<Step>> {
    let lines: Vec<Line> = t.logs.iter().flatten().filter_map(|x| parse(x).ok()).collect();
    if let Some(r) = picks::refusal(&lines) {
        *c.left_out.entry(r.text().into()).or_default() += 1;
        return None;
    }
    let six = |v: &Vec<MonSpec>| -> Option<[MonSpec; 6]> { v.as_slice().try_into().ok() };
    let (Some(t0), Some(t1)) = (six(&t.teams[0]), six(&t.teams[1])) else {
        *c.left_out.entry(LEFT_NOT_SIX.into()).or_default() += 1;
        return None;
    };
    c.followed += 1;
    let mut f = Follower::new(t.picks);
    f.set_mirror(t.mirror);
    let mut stop: Option<Stop> = None;
    for l in &lines {
        if let Err(s) = f.feed(l) {
            stop = Some(s);
            break;
        }
    }
    if stop.is_none() {
        if let Err(s) = f.finish() {
            stop = Some(s);
        }
    }
    if let Some(s) = stop {
        match s {
            Stop::Refused(r) => *c.left_out.entry(r.text().into()).or_default() += 1,
            Stop::Unplaced { turn, why } => {
                c.unplaced += 1;
                ex("unplaced line".into(), format!("{} turn {}: {}", t.label, turn, why));
            }
        }
        c.followed -= 1;
        return None;
    }
    // the picks of the tapes followed to the end
    check_picks(&lines, &t.picks, c, t.label, ex);
    let fsteps = f.take_steps();
    c.capped += t.capped as usize;
    let want = 1 + t.steps.len() + t.capped as usize;
    if fsteps.len() != want {
        c.count_mismatch += 1;
        ex("structure step count".into(), format!("{}: follower {} steps, tape {} (+{} capped)", t.label, fsteps.len(), 1 + t.steps.len(), t.capped as usize));
    }
    // views: two per seat, one on the engine's rows and one on the Follower's, both on the engine's States
    let mut ve = [DView::preview(0, &t0, &t1), DView::preview(1, &t1, &t0)];
    let mut vf = ve;
    let fstart: &[Row] = fsteps.first().map_or(&[], |s| s.rows.as_slice());
    c.step_equal.clear();
    let start_equal = compare_rows(t.start_rows, fstart, t.public, &format!("{} new", t.label), c, ex);
    c.step_equal.push(start_equal);
    coverage(t.start_rows, c);
    for seat in 0..2 {
        ve[seat].start(t.start, t.picks[seat], t.picks[1 - seat], t.start_rows);
        vf[seat].start(t.start, t.picks[seat], t.picks[1 - seat], fstart);
    }
    views_ok(&ve, &vf, &format!("{} new", t.label), c, ex);
    for (k, e) in t.steps.iter().enumerate() {
        let label = format!("{} step {}", t.label, k);
        let Some(fs) = fsteps.get(k + 1) else { break };
        // structure
        let eng = engine_decision(&e.before);
        if let Some((kind, asked)) = eng {
            *c.engine_kinds.entry(kind_name(kind).into()).or_default() += 1;
            match &fs.decision {
                Some(d) => {
                    *c.follower_kinds.entry(kind_name(d.kind).into()).or_default() += 1;
                    if d.kind != kind {
                        c.kind_mismatch += 1;
                        ex("structure kind".into(), format!("{}: engine {:?}, follower {:?}", label, kind, d.kind));
                    } else if d.asked != asked {
                        c.asked_mismatch += 1;
                        ex("structure asked".into(), format!("{}: engine {:?}, follower {:?}", label, asked, d.asked));
                    }
                    check_choices(d, e, &t.picks, &label, c, ex);
                }
                None => {
                    c.kind_mismatch += 1;
                    ex("structure kind".into(), format!("{}: engine {:?}, follower none", label, kind));
                }
            }
        }
        // rows and views
        let equal = compare_rows(&e.rows, &fs.rows, t.public, &label, c, ex);
        c.step_equal.push(equal);
        c.encore_filled += fs.encore_filled;
        coverage(&e.rows, c);
        for seat in 0..2 {
            ve[seat].update(&e.after, t.picks[1 - seat], &e.rows);
            vf[seat].update(&e.after, t.picks[1 - seat], &fs.rows);
        }
        views_ok(&ve, &vf, &label, c, ex);
    }
    // the decision asked and never played
    if fsteps.len() == want && t.capped {
        let last = t.steps.last().map_or(t.start, |e| &e.after);
        let fs = &fsteps[want - 1];
        match (engine_decision(last), &fs.decision) {
            (Some((kind, asked)), Some(d)) => {
                *c.engine_kinds.entry(kind_name(kind).into()).or_default() += 1;
                *c.follower_kinds.entry(kind_name(d.kind).into()).or_default() += 1;
                if d.kind != kind || d.asked != asked || d.played {
                    c.kind_mismatch += 1;
                    ex("structure never played".into(), format!("{}: engine {:?} {:?}, follower {:?}", t.label, kind, asked, d));
                }
                for side in 0..2 {
                    if asked[side] {
                        c.never_played_positions += 2;
                    }
                }
            }
            (e, f) => {
                c.kind_mismatch += 1;
                ex("structure never played".into(), format!("{}: engine {:?}, follower {:?}", t.label, e, f));
            }
        }
    }
    Some(fsteps)
}
