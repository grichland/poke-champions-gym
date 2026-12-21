//! The singles observation: the model's input tensors built from a `Battle` (what one player knows),
//! laid out as in `obs/features_proposed.csv` (the layout module is generated from it by
//! `tools/obs/gen_layout.py`). It depends only on the `Battle` and the static data (and, for the oracle
//! fill, the opponent's `Truth`), so it is the same in training and in live play. It writes into
//! caller-provided arrays without allocating.
//!
//! Rows: 0..3 our three brought Pokémon in pick order, 3..6 theirs (`row_order`). One layout has two
//! fills: `observe_into` (the player's view: anything unknown, or worked out from something unknown,
//! is -1) and `observe_oracle_into` (with the opponent's truth: everything filled). Shapes and
//! vocabularies are documented in contracts/MODEL.md and obs/README.md.

/// The doubles observation (contracts/MODEL-DOUBLES.md and MODEL-DOUBLES-OPEN.md).
pub mod doubles;
/// Generated offsets and widths of every singles feature.
pub mod layout;
/// Generated learnset bit table.
pub mod learnsets;
/// Id numbering of the embedding vocabularies.
pub mod vocab;
/// The volatile-condition bits of feature F3-5.
pub mod vols;

use battle::track::is_setup;
use battle::*;
use cg_engine::sim::calc::stat_from_points;
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use layout::*;
use players::estimate::{self, dex_power, estimate, Hit};
use players::order::turn_order;
use players::view::{grounded, hazard_loss, mega_fighter, mega_form_now, own_form_stats, speed, speed_range, vf, Fighter, FieldView};

/// Which array a feature lives in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    /// A Pokémon row (`rows`).
    Row,
    /// A Pokémon row's ids (`row_ids`).
    RowIds,
    /// The field block.
    Field,
    /// The last-turn block.
    Last,
    /// The last-turn block's ids.
    LastIds,
    /// The legal-action mask.
    Mask,
    /// The fixed learnset table (not part of each observation).
    Table,
}

/// Pokémon rows: 0..3 ours (`OUR_ROWS`), 3..6 theirs.
pub const N_ROWS: usize = 6;
/// Rows holding our own Pokémon (rows 0..3).
pub const OUR_ROWS: usize = 3;
/// Row of their active (or of the one that just left).
pub const THEIR_FIRST_ROW: usize = 3;
/// Floats per Pokémon row.
pub const ROW: usize = ROW_LEN;
/// Ids per Pokémon row.
pub const ROW_IDS: usize = ROWIDS_LEN;
/// Floats in the field block.
pub const FIELD: usize = FIELD_LEN;
/// Floats in the last-turn block.
pub const LAST: usize = LAST_LEN;
/// Ids in the last-turn block.
pub const LAST_IDS: usize = LASTIDS_LEN;
/// The action space shared by both players: 0-3 moves, 4-7 moves with Mega Evolution, 8-10 switch to
/// the side's row 0-2, 11-13 never legal.
pub const N_ACTIONS: usize = 14;
/// Width of the legal-action mask (equal to `N_ACTIONS`).
pub const MASK: usize = MASK_LEN;
/// The opponent's actions in the same space (8-10: their rows 3, 4, 5).
pub const OPP_ACTIONS: usize = N_ACTIONS;
/// Members of the opponent's team preview.
pub const PREVIEW: usize = 6;

const _: () = assert!(MASK == N_ACTIONS && battle::N_ACTIONS <= N_ACTIONS);

/// One observation as plain contiguous arrays (C layout, no padding between elements of an array).
#[repr(C)]
#[derive(Clone, Debug, PartialEq)]
pub struct ObsBuffers {
    /// [6, 312] f32
    pub rows: [[f32; ROW]; N_ROWS],
    /// [6, 8] i32
    pub row_ids: [[i32; ROW_IDS]; N_ROWS],
    /// [86] f32
    pub field: [f32; FIELD],
    /// [45] f32
    pub last: [f32; LAST],
    /// [4] i32
    pub last_ids: [i32; LAST_IDS],
    /// [14] u8, 1 = legal
    pub mask: [u8; MASK],
    /// [14] f32, how available each opponent action is (`opp_prior`)
    pub opp_prior: [f32; OPP_ACTIONS],
    /// [6] i32, the opponent's preview species (vocab ids), preview order
    pub opp_preview: [i32; PREVIEW],
    /// [6] u8, 1 once that preview member has appeared in battle
    pub opp_preview_seen: [u8; PREVIEW],
}

impl Default for ObsBuffers {
    fn default() -> Self {
        ObsBuffers {
            rows: [[0.0; ROW]; N_ROWS],
            row_ids: [[0; ROW_IDS]; N_ROWS],
            field: [0.0; FIELD],
            last: [0.0; LAST],
            last_ids: [0; LAST_IDS],
            mask: [0; MASK],
            opp_prior: [0.0; OPP_ACTIONS],
            opp_preview: [0; PREVIEW],
            opp_preview_seen: [0; PREVIEW],
        }
    }
}

/// The same arrays as caller-provided flat slices (rows 6*312, row_ids 6*8, field 86, last 45, last_ids 4,
/// mask 14, opp_prior 14, opp_preview 6, opp_preview_seen 6), e.g. one entry of a batch held by numpy.
pub struct ObsOut<'a> {
    /// Pokémon rows, `[6, ROW]` flattened.
    pub rows: &'a mut [f32],
    /// Pokémon row ids, `[6, ROW_IDS]` flattened.
    pub row_ids: &'a mut [i32],
    /// Field block.
    pub field: &'a mut [f32],
    /// Last-turn block.
    pub last: &'a mut [f32],
    /// Last-turn ids.
    pub last_ids: &'a mut [i32],
    /// Legal-action mask, 1 = legal.
    pub mask: &'a mut [u8],
    /// Availability of each opponent action (`opp_prior`).
    pub opp_prior: &'a mut [f32],
    /// The opponent's preview species as vocabulary ids.
    pub opp_preview: &'a mut [i32],
    /// 1 once that preview member has appeared in battle.
    pub opp_preview_seen: &'a mut [u8],
}

impl ObsBuffers {
    /// Borrows the buffers as flat slices.
    pub fn out(&mut self) -> ObsOut<'_> {
        ObsOut {
            rows: self.rows.as_flattened_mut(),
            row_ids: self.row_ids.as_flattened_mut(),
            field: &mut self.field,
            last: &mut self.last,
            last_ids: &mut self.last_ids,
            mask: &mut self.mask,
            opp_prior: &mut self.opp_prior,
            opp_preview: &mut self.opp_preview,
            opp_preview_seen: &mut self.opp_preview_seen,
        }
    }
}

/// Which damage estimates a fill computes (all of them normally; less only to measure their cost). A
/// skipped estimate leaves its columns at 0 (not -1).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    /// The actives' moves against each other.
    pub active: bool,
    /// The bench rows' moves against the opposing active.
    pub bench: bool,
    /// The opposing active's moves into each bench row (with the truth only).
    pub incoming_bench: bool,
}

impl Parts {
    /// Every estimate.
    pub const ALL: Parts = Parts { active: true, bench: true, incoming_bench: true };
    /// No estimate.
    pub const NONE: Parts = Parts { active: false, bench: false, incoming_bench: false };
}

/// Fills `out` with the player's observation of `b` for a request of kind `kind`.
pub fn observe(b: &Battle, kind: ReqKind, out: &mut ObsBuffers) {
    observe_into(b, kind, out.out(), true);
}

/// `observe` into flat slices; `damage: false` computes no estimate (their columns stay 0), for
/// speed measurements.
pub fn observe_into(b: &Battle, kind: ReqKind, o: ObsOut<'_>, damage: bool) {
    observe_parts(b, None, kind, o, if damage { Parts::ALL } else { Parts::NONE });
}

/// The opponent's team as it really is, for an oracle observation: the six sets by preview slot (the
/// opponent's roster order) and which three were brought.
#[derive(Clone, Copy, Debug)]
pub struct Truth<'a> {
    /// The opponent's six sets by preview slot.
    pub sets: &'a [MonSpec; 6],
    /// Which preview slots were brought.
    pub brought: [bool; 6],
}

impl<'a> Truth<'a> {
    /// The truth for `sets` with the brought slots `picks` (preview indices, taken modulo 6).
    pub fn of(sets: &'a [MonSpec; 6], picks: [u8; 3]) -> Truth<'a> {
        let mut brought = [false; 6];
        for p in picks {
            brought[p as usize % 6] = true;
        }
        Truth { sets, brought }
    }

    fn set(&self, w: Who) -> Option<&MonSpec> {
        (w.side == Side::Opp && self.brought[w.slot as usize % 6]).then(|| &self.sets[w.slot as usize % 6])
    }
}

/// The Battle `b` with everything about the opponent's three brought Pokémon seen: each is seen, its
/// species, item and ability are the set's where the Battle has not shown them (what the Battle shows,
/// a used-up, removed or exchanged item, a changed ability, a Mega form, stays), and its move slots are
/// the set's: revealed set moves keep their slots and PP, the other set moves fill the empty slots in set
/// order with full PP (a revealed move outside the set, a called one, is dropped). Our side is unchanged
/// but for our ability while transformed into one of theirs, when the Battle does not know it.
pub fn reveal(b: &Battle, t: &Truth) -> Battle {
    let mut o = *b;
    for i in 0..6 {
        if !t.brought[i] {
            continue;
        }
        let spec = &t.sets[i];
        let m = &mut o.sides[1].team[i];
        m.seen = true;
        m.species = m.species.or(Some(spec.species));
        if m.item == ItemState::Unknown {
            m.item = if spec.item.0 == 0 { ItemState::Gone(None) } else { ItemState::Held(spec.item) };
        }
        // an effect it set while its item was not known: it still held its own then
        let own = if spec.item.0 == 0 { ItemState::Gone(None) } else { ItemState::Held(spec.item) };
        o.setter_item_shown(Who { side: Side::Opp, slot: i as u8 }, own);
        let m = &mut o.sides[1].team[i];
        m.base_ability = m.base_ability.or(Some(spec.ability));
        m.ability = m.ability.or(Some(spec.ability));
        let set = &spec.moves[..(spec.nmoves as usize).min(4)];
        let (mut mv, mut pp) = ([None; 4], [0u8; 4]);
        for j in 0..4 {
            if let Some(x) = m.moves[j].filter(|x| set.contains(x)) {
                mv[j] = Some(x);
                pp[j] = m.pp_used[j];
            }
        }
        for &x in set {
            if !mv.contains(&Some(x)) {
                if let Some(e) = mv.iter().position(|y| y.is_none()) {
                    mv[e] = Some(x);
                }
            }
        }
        m.moves = mv;
        m.pp_used = pp;
    }
    // Transform copies the ability: ours is theirs when the Battle has not shown it
    if let Some(w) = o.active(Side::Own) {
        if let Some(sp) = o.side(Side::Own).active.transformed {
            if o.mon(w).ability.is_none() {
                let ab = opp_in_form(&o, t, sp).and_then(|i| o.sides[1].team[i].ability);
                o.mon_mut(w).ability = ab;
            }
        }
    }
    o
}

/// Their brought Pokémon a Transform of ours copied as `sp`: in that form now, or brought as it (it may
/// have Mega Evolved since).
fn opp_in_form(b: &Battle, t: &Truth, sp: SpeciesId) -> Option<usize> {
    let m = |i: usize| &b.sides[1].team[i];
    (0..6)
        .find(|&i| t.brought[i] && m(i).form.or(m(i).species) == Some(sp))
        .or_else(|| (0..6).find(|&i| t.brought[i] && t.sets[i].species == sp))
        // in another form of it now (Stance Change back to Shield): the copy keeps the form it took
        .or_else(|| (0..6).find(|&i| t.brought[i] && t.sets[i].species.data().base_species == sp.data().base_species))
}

/// The stats their transformed active copied from our Pokémon (Transform copies all but HP; [0] is our
/// Pokémon's HP, not theirs): known without the truth. None when their active is not transformed or the
/// copied form is none of our brought ones.
pub fn copied_own_stats(b: &Battle, w: Who) -> Option<[u16; 6]> {
    let a = &b.side(Side::Opp).active;
    if w.side != Side::Opp || a.slot != Some(w.slot) || a.out {
        return None;
    }
    let sp = a.transformed?;
    // our Pokémon it copied: in that form now, or brought as it (Mega Evolved since), or in another form of
    // it now (Stance Change back to Shield: the copy keeps the form it took)
    let ours = || b.picks.iter().flatten().map(|&s| s as usize);
    let src = ours()
        .find(|&s| b.sides[0].team[s].form.unwrap_or(b.sets[s].species) == sp)
        .or_else(|| ours().find(|&s| b.sets[s].species == sp))
        .or_else(|| ours().find(|&s| b.sets[s].species.data().base_species == sp.data().base_species))?;
    Some(own_form_stats(b, src, sp))
}

/// A Fighter's stats from the truth (HP stays): their brought Pokémon's set in its current form, or while
/// transformed the stats of our Pokémon it copied; ours while transformed, the set of theirs we copied.
fn true_fighter_stats(b: &Battle, t: &Truth, w: Who, f: &mut Fighter) {
    let a = &b.side(w.side).active;
    let into = a.transformed.filter(|_| f.active);
    match w.side {
        Side::Opp => {
            let Some(spec) = t.set(w) else { return };
            let m = b.mon(w);
            let mut st = set_stats(spec, m.form.or(m.species).unwrap_or(spec.species));
            if into.is_some() {
                let hp = st[0];
                st = copied_own_stats(b, w).unwrap_or(f.stats);
                st[0] = hp;
            }
            f.stats = st;
        }
        Side::Own => {
            let Some(sp) = into else { return };
            if let Some(i) = opp_in_form(b, t, sp) {
                let hp = f.stats[0];
                f.stats = set_stats(&t.sets[i], sp);
                f.stats[0] = hp;
            }
        }
    }
}

/// The observation of `b` with the opponent's truth: the Battle as `reveal` makes it, the real stats of
/// their sets, and their brought Pokémon not yet seen in rows 4-5. Every -1 of the player's fill is a real
/// value here. `mask`, the decision block and the field's `trapped` stay those of `b`, so actions and
/// labels line up with the player's observation.
pub fn observe_oracle_into(b: &Battle, t: &Truth, kind: ReqKind, o: ObsOut<'_>, damage: bool) {
    observe_parts(b, Some(t), kind, o, if damage { Parts::ALL } else { Parts::NONE });
}

/// `observe_oracle_into` into one buffer.
pub fn observe_oracle(b: &Battle, t: &Truth, kind: ReqKind, out: &mut ObsBuffers) {
    observe_oracle_into(b, t, kind, out.out(), true);
}

/// Either fill with only the estimates `parts` names (speed measurements).
#[doc(hidden)]
pub fn observe_parts(b: &Battle, t: Option<&Truth>, kind: ReqKind, o: ObsOut<'_>, parts: Parts) {
    let rows = row_order_with(b, t);
    let l = legal(b, kind);
    let dec = decision(b, kind);
    match t {
        None => write(Ctx::new(b, b, rows, l, dec, None), o, parts),
        Some(t) => {
            let ob = reveal(b, t);
            write(Ctx::new(&ob, b, rows, l, dec, Some(t)), o, parts)
        }
    }
}

fn write(c: Ctx<'_>, o: ObsOut<'_>, parts: Parts) {
    assert!(o.rows.len() == N_ROWS * ROW && o.row_ids.len() == N_ROWS * ROW_IDS && o.field.len() == FIELD);
    assert!(o.last.len() == LAST && o.last_ids.len() == LAST_IDS && o.mask.len() == MASK && o.opp_prior.len() == OPP_ACTIONS);
    assert!(o.opp_preview.len() == PREVIEW && o.opp_preview_seen.len() == PREVIEW);
    o.rows.fill(0.0);
    o.row_ids.fill(0);
    o.field.fill(0.0);
    o.last.fill(0.0);
    o.last_ids.fill(0);
    o.mask.fill(0);
    for (i, m) in c.legal.mask.iter().enumerate() {
        o.mask[i] = *m as u8;
    }
    let hits = c.damage(parts);
    for r in 0..N_ROWS {
        let f = &mut o.rows[r * ROW..(r + 1) * ROW];
        let ids = &mut o.row_ids[r * ROW_IDS..(r + 1) * ROW_IDS];
        c.row(r, f, ids, &hits);
    }
    c.field(o.field);
    c.last(o.last, o.last_ids);
    opp_prior_into(c.b, &c.rows, &c.dec, o.opp_prior, c.exact);
    for i in 0..PREVIEW {
        let m = &c.orig.sides[1].team[i];
        o.opp_preview[i] = vocab::species(m.preview.or(m.species));
        o.opp_preview_seen[i] = m.seen as u8;
    }
}

/// Stats (hp, atk, def, spa, spd, spe) of a set in `form`: its nature and points on the form's base
/// stats, HP from the species brought.
pub fn set_stats(spec: &MonSpec, form: SpeciesId) -> [u16; 6] {
    let base = form.data().base_stats;
    let mut out = [0u16; 6];
    for (i, st) in [Stat::Hp, Stat::Atk, Stat::Def, Stat::Spa, Stat::Spd, Stat::Spe].into_iter().enumerate() {
        let b = if i == 0 { spec.species.data().base_stats[0] } else { base[i] };
        out[i] = stat_from_points(b, spec.evs[i], st, spec.nature);
    }
    out
}

// ------------------------------------------------------------------ decision

/// What a decision is about (G10-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DecisionType {
    #[default]
    /// An ordinary turn: choose a move or a switch.
    Turn = 0,
    /// Our own pivot move (U-turn, Volt Switch, Flip Turn, Parting Shot, Chilly Reception, Baton Pass,
    /// Shed Tail) asks who comes in.
    Pivot = 1,
    /// Our Pokémon is leaving by something else (Eject Button, Eject Pack, Emergency Exit, Wimp Out, ...).
    ForcedExit = 2,
    /// Our Revival Blessing: which fainted Pokémon comes back.
    Revival = 3,
    /// Our active fainted.
    Fainted = 4,
}

/// The field's decision block (G10-x).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Decision {
    /// What the decision is about.
    pub kind: DecisionType,
    /// The opposing active has yet to act this turn.
    pub opp_yet_to_act: bool,
    /// The opponent is choosing a replacement at the same moment.
    pub opp_replacing_too: bool,
    /// The outgoing Pokémon passes something on (Baton Pass boosts or volatiles, Shed Tail's
    /// Substitute).
    pub passes_on: bool,
}

/// The decision block from the request kind and the Battle. A replace request read after the rows of
/// its turn (the training default) is classified from those rows; one asked before them (the live
/// game's order, `ctx.unread`) is classified from our own choice this turn: Revival Blessing, a pivot
/// move, else a fainted replacement, with the two opponent flags 0 (not shown yet).
pub fn decision(b: &Battle, kind: ReqKind) -> Decision {
    let own = b.side(Side::Own);
    let opp = b.side(Side::Opp);
    let opp_alive = b.active(Side::Opp).map_or(false, |w| !b.mon(w).fainted);
    let pivot = |m: MoveId| m.data().self_switch != SelfSwitch::No;
    let passes = |m: MoveId, a: &Active| match m.data().self_switch {
        SelfSwitch::ShedTail => true,
        SelfSwitch::CopyVolatile => a.boosts.iter().any(|x| *x != 0) || a.vols.iter().flatten().any(|v| !v.cond.data().no_copy),
        _ => false,
    };
    if kind == ReqKind::Turn {
        return Decision { kind: DecisionType::Turn, opp_yet_to_act: opp_alive, ..Decision::default() };
    }
    if b.ctx.unread {
        let c = b.ctx.own_choice;
        let k = if c == Some(moves::REVIVALBLESSING) {
            DecisionType::Revival
        } else if c.map_or(false, pivot) {
            DecisionType::Pivot
        } else {
            DecisionType::Fainted
        };
        let passes_on = k == DecisionType::Pivot && c.map_or(false, |m| passes(m, &own.active));
        return Decision { kind: k, passes_on, ..Decision::default() };
    }
    let a = &own.active;
    let fainted = a.slot.map_or(true, |s| own.team[s as usize].fainted);
    let now = &own.now;
    // a pivot move called by another (Copycat, Sleep Talk, Metronome) is the move that switches; one that
    // did not work (failed, missed, protected against, no effect) switches nothing, and an Eject Button
    // withdrawal is forced
    let used = now.called.filter(|m| pivot(*m)).or(now.mv);
    let worked = !(now.failed || now.missed || now.protected || now.eff == Some(Eff::Immune));
    let ejected = b.ctx.withdrawn[Side::Own.idx()].map_or(false, |(_, p)| !p);
    let own_pivot = now.mon.is_some() && now.mon == a.slot && used.map_or(false, pivot) && worked;
    // their Parting Shot our active reflected with Magic Bounce: the reflecting Pokémon is its user and
    // switches out (before or after its own action, which a switch-out cancels)
    let bounced = b.ctx.bounced[Side::Own.idx()].filter(|(s, _)| a.slot == Some(*s)).map(|(_, m)| m);
    let k = if a.slot.is_some() && !a.out && now.mv == Some(moves::REVIVALBLESSING) {
        DecisionType::Revival
    } else if fainted {
        DecisionType::Fainted
    } else if (own_pivot || bounced.is_some()) && !ejected {
        DecisionType::Pivot
    } else {
        DecisionType::ForcedExit
    };
    let used = if own_pivot { used } else { bounced };
    let passes_on = k == DecisionType::Pivot && used.map_or(false, |m| passes(m, a));
    let end_passed = b.ctx.residual || b.ctx.post_residual;
    // hurting itself in its confusion is its action this turn (no move or "can't" row comes for it)
    let opp_yet_to_act = opp_alive && opp.now.act == Act::None && !opp.now.confusion_hit && !end_passed;
    let opp_out = opp.active.slot.map_or(false, |s| opp.team[s as usize].fainted);
    let opp_left = b.sides[1].team.iter().filter(|t| t.fainted).count() < 3;
    let opp_replacing_too = k == DecisionType::Fainted && opp_out && opp_left;
    Decision { kind: k, opp_yet_to_act, opp_replacing_too, passes_on }
}

// ------------------------------------------------------------------ opponent prior

/// How available each opponent action is, from the Battle alone: 0 impossible, 1 certain, between an
/// estimate. On a turn: moves 0..4 of their active, a revealed move 1 (0 if shown disabled or out of PP),
/// every empty slot 1 (a move not shown yet can be in any of them). Mega 4..8: the plain move's value times 1 if its stone was
/// shown, 0 if another item was shown, the species has no Mega or the side already Mega Evolved, else 0.5.
/// Switches 9, 10 (rows 4, 5): a seen unfainted Pokémon 1, fainted 0, an empty row (a brought one not seen
/// yet) 1; all 0 while their active is shown trapped; 8 (row 3, their active) is 0. A recharge leaves only
/// entry 0. A lock the Battle believes in but cannot be sure still holds (a locked or charging move,
/// Encore, a Choice lock) never narrows: a locked or charging move's slot is live (entry 0 when it is not
/// one of the slots) and the rest stay as they are. Entry 0 is also live whenever Struggle is possible (no
/// live move is surely usable). At a replace: their replacements when they choose one at the same moment,
/// else none. Always at least one live entry: entry 0 stands for Struggle, a recharge and no action at this
/// step. Where the real game is at hand, `env` takes the oracle's opp_prior from the engine's options
/// instead (`env::labels::engine_prior`).
pub fn opp_prior(b: &Battle, kind: ReqKind, out: &mut [f32; OPP_ACTIONS]) {
    opp_prior_into(b, &row_order(b), &decision(b, kind), out, false);
}

/// `opp_prior` with the opponent's truth: exact 0 or 1.
pub fn opp_prior_oracle(b: &Battle, t: &Truth, kind: ReqKind, out: &mut [f32; OPP_ACTIONS]) {
    let rows = row_order_with(b, Some(t));
    let dec = decision(b, kind);
    opp_prior_into(&reveal(b, t), &rows, &dec, out, true);
}

/// `exact`: the Battle shows all their moves (revealed with the truth), so an empty slot is no move.
fn opp_prior_into(b: &Battle, rows: &[Option<Who>; N_ROWS], dec: &Decision, out: &mut [f32], exact: bool) {
    out.fill(0.0);
    let switches = |out: &mut [f32]| {
        for r in THEIR_FIRST_ROW + 1..N_ROWS {
            out[8 + r - THEIR_FIRST_ROW] = match rows[r] {
                Some(x) => b01(!b.mon(x).fainted),
                None => b01(!exact),
            };
        }
    };
    if dec.kind != DecisionType::Turn {
        if dec.opp_replacing_too {
            switches(out);
        }
        live(out);
        return;
    }
    let Some(w) = b.active(Side::Opp).filter(|w| !b.mon(*w).fainted) else {
        live(out);
        return;
    };
    let a = &b.side(Side::Opp).active;
    let m = b.mon(w);
    let pp = b.pp_left(w);
    let mv = row_moves(b, w);
    let prev_turn = b.turn.saturating_sub(1);
    // a recharge is certain; any other lock the Battle believes in (a locked or charging move, Encore, a
    // Choice lock) can end without a row, so it adds its move but never removes the others
    if matches!(a.lock, Lock::Recharge { turn } if turn == prev_turn) {
        out[0] = 1.0;
        return;
    }
    let believed = match a.lock {
        Lock::Charging { mv: Some(x), turn, .. } if turn == prev_turn => Some(x),
        Lock::Charging { mv: None, turn, .. } if turn == prev_turn => {
            let mut c = mv.iter().flatten().filter(|x| x.data().has_flag(flag::CHARGE));
            match (c.next(), c.next()) {
                (Some(&x), None) => Some(x),
                _ => None,
            }
        }
        Lock::Locked { mv: x, .. } => Some(x),
        _ => None,
    };
    // an empty slot may hold any move not shown yet (the truth puts the rest of the set there in set order)
    // a shown Assault Vest (not suppressed) rules out status moves; an unknown item does not
    let vest = matches!(m.item, ItemState::Held(i) if i.id() == "assaultvest") && !battle::legal::ignores_item(b, w);
    for j in 0..4 {
        out[j] = match mv[j] {
            Some(x) => {
                let disabled = vol(a, conds::DISABLE).map_or(false, |v| v.detail == VolDetail::Move(x));
                // Champions Last Resort: out while a revealed move (any, with the truth) is unused or it has
                // fewer than two
                let last_resort = x.id() == "lastresort" && battle::legal::last_resort_blocked(&mv, &a.used, exact);
                b01(!disabled && pp[j] != Some(0) && !(vest && battle::legal::vest_blocks(x)) && !last_resort)
            }
            None => b01(!exact),
        };
    }
    // a believed lock's move is live (entry 0 when it is not in the slots); a status move under a shown
    // Assault Vest stays out (then Struggle, below)
    if let Some(x) = believed.filter(|x| !(vest && battle::legal::vest_blocks(*x))) {
        out[mv.iter().position(|y| *y == Some(x)).unwrap_or(0)] = 1.0;
    }
    let form = m.form.or(m.species).or(m.preview);
    let mega = if b.side(Side::Opp).mega_used || m.mega {
        0.0
    } else {
        match (m.item, form) {
            (ItemState::Held(it), Some(f)) => b01(battle::items::mega_form(it, f).is_some()),
            (ItemState::Unknown, Some(f)) if has_mega(f) => 0.5,
            _ => 0.0,
        }
    };
    for j in 0..4 {
        out[4 + j] = out[j] * mega;
    }
    // Struggle (entry 0) is possible unless a live move is surely usable
    if !(0..4).any(|j| out[j] > 0.0 && surely_usable(b, w, &mv, j)) {
        out[0] = 1.0;
    }
    if !opp_trapped(b, w) {
        switches(out);
    }
    live(out);
}

/// The opposing active can surely choose its move in slot `j`: known, PP known left (never sure for a
/// transformed Pokémon's copied moves), not disabled, and nothing the Battle shows can block it (Taunt,
/// Torment, Heal Block, Throat Chop, Gravity, our Imprison, a move that cannot be used twice, Fake Out after
/// the first action, a lock or Encore on another move, a Choice item it may hold or Gorilla Tactics after
/// it used another move).
fn surely_usable(b: &Battle, w: Who, mv: &[Option<MoveId>; 4], j: usize) -> bool {
    let Some(x) = mv[j] else { return false };
    let a = &b.side(Side::Opp).active;
    // a transformed Pokémon's copied moves: their PP is only the Battle's estimate
    if a.transformed.is_some() {
        return false;
    }
    let d = x.data();
    if !matches!(b.pp_left(w)[j], Some(n) if n > 0) || vol(a, conds::DISABLE).map_or(false, |v| v.detail == VolDetail::Move(x)) {
        return false;
    }
    // a Choice item (held or maybe held) or Gorilla Tactics may lock it into the last move it used
    let m = b.mon(w);
    let may_choice = matches!(m.item, ItemState::Unknown) || matches!(m.item, ItemState::Held(i) if i.data().is_choice) || m.ability.map(|x| x.id()) == Some("gorillatactics");
    // (after Struggle the lock is on a move whose PP ran out)
    let last_other = a.last_move.map_or(false, |y| y != x);
    let other_lock = (may_choice && last_other) || mv.iter().flatten().any(|y| *y != x && (locked_into(b, w, *y) || a.choice_lock == Some(*y)));
    let imprisoned = b.active(Side::Own).map_or(false, |f| vol(&b.side(Side::Own).active, conds::IMPRISON).is_some() && row_moves(b, f).contains(&Some(x)));
    let blocked = (vol(a, conds::TAUNT).is_some() && d.category == Category::Status)
        || (vol(a, conds::TORMENT).is_some() && a.last_move == Some(x))
        || (vol(a, conds::HEALBLOCK).is_some() && d.has_flag(flag::HEAL))
        || (vol(a, conds::THROATCHOP).is_some() && d.has_flag(flag::SOUND))
        || (b.field.rooms[R_GRAVITY].is_some() && d.has_flag(flag::GRAVITY))
        || (d.has_flag(flag::CANTUSETWICE) && a.last_move == Some(x))
        || ((x.id() == "fakeout" || x.id() == "firstimpression") && a.move_actions > 0);
    let lock = match a.lock {
        Lock::Locked { .. } => true,
        Lock::Charging { turn, .. } => turn == b.turn.saturating_sub(1),
        _ => false,
    };
    !(other_lock || imprisoned || blocked || lock)
}

/// Entry 0 when nothing else is live.
fn live(out: &mut [f32]) {
    if out.iter().all(|x| *x == 0.0) {
        out[0] = 1.0;
    }
}

/// Whether some item gives this species a Mega form.
fn has_mega(s: SpeciesId) -> bool {
    static T: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| {
        let mut v = vec![false; SPECIES.len()];
        for i in 0..ITEMS.len() {
            for (base, _) in ItemId(i as u16).data().mega_stone {
                v[base.0 as usize] = true;
            }
        }
        v
    });
    t[s.0 as usize]
}

/// The Battle shows the opposing active cannot switch (`opp_trap` is Some(true)).
fn opp_trapped(b: &Battle, w: Who) -> bool {
    opp_trap(b, w) == Some(true)
}

/// Whether the opposing active `w` cannot switch out (G1-2.3): a trap on it (Mean Look, a partial trap or
/// Octolock while its user is in, No Retreat, Ingrain), Fairy Lock, or our Shadow Tag, Arena Trap or Magnet
/// Pull; never a Ghost; Shed Shell and Run Away free it. None while a trap applies and its item or ability
/// is not known (and under our Arena Trap, while what grounds it is not), or while ours is not known and could trap.
fn opp_trap(b: &Battle, w: Who) -> Option<bool> {
    let a = &b.side(Side::Opp).active;
    let m = b.mon(w);
    let ghost = b.types(w).map_or(true, |t| t.contains(&Type::Ghost)) || a.added_type == Some(Type::Ghost);
    if m.fainted || ghost {
        return Some(false);
    }
    let gastro = |x: &Active| vol(x, conds::GASTROACID).is_some();
    let known = m.item != ItemState::Unknown && m.ability.is_some();
    // a partial trap or Octolock holds only while its user is on the field
    let foe = b.active(Side::Own);
    let holds = |v: &Vol| match v.cond.id() {
        "trapped" | "noretreat" | "ingrain" => true,
        "partiallytrapped" | "octolock" => v.by.is_none() || v.by == foe,
        _ => false,
    };
    let fairy = b.field.rooms[R_FAIRYLOCK].map_or(false, |f| b.turn <= f.start.saturating_add(1));
    let traps = |id: &str| matches!(id, "shadowtag" | "arenatrap" | "magnetpull");
    let by_ability = match foe.filter(|_| !gastro(&b.side(Side::Own).active)).map(|f| b.mon(f).ability.map(|x| x.id())) {
        Some(Some("shadowtag")) => m.ability.map(|x| x.id() != "shadowtag"),
        Some(Some("arenatrap")) => known.then(|| grounded(&Fighter::of(b, w, false), &FieldView::of(b))),
        Some(Some("magnetpull")) => Some(b.types(w).map_or(false, |t| t.contains(&Type::Steel))),
        // ours is not known after a Transform into one never shown: none, unless that form could have one
        Some(None) => match b.side(Side::Own).active.transformed {
            Some(sp) if !sp.data().abilities.iter().any(|a| traps(a.id())) => Some(false),
            _ => None,
        },
        _ => Some(false),
    };
    let trap = if a.vols.iter().flatten().any(holds) || fairy { Some(true) } else { by_ability };
    match trap {
        Some(true) if known => {
            let ignored = b.field.rooms[R_MAGICROOM].is_some() || m.ability.map(|x| x.id()) == Some("klutz");
            let shed = matches!(m.item, ItemState::Held(i) if i.id() == "shedshell") && !ignored;
            let run = m.ability.map(|x| x.id()) == Some("runaway") && !gastro(a);
            Some(!shed && !run)
        }
        Some(true) => None,
        x => x,
    }
}

/// Turns left of a timed field effect begun on `start` by `by`, over 8: its end-of-turn passes left with this
/// turn's (none left once this turn's end has passed), from `d`, or 8 when the setter held `ext` as it began
/// (`item`: its item then; one lost before held none). -1 while that item is not known; with no setter
/// recorded, `d`. One begun before turn 1 counts from turn 1.
fn turns_left(b: &Battle, start: u16, by: Option<Who>, item: ItemState, ext: Option<&str>, d: u16) -> f32 {
    let holds = match (ext, by) {
        (Some(x), Some(_)) => match item {
            ItemState::Held(i) => Some(i.id() == x),
            ItemState::Gone(_) => Some(false),
            ItemState::Unknown => None,
        },
        _ => Some(false),
    };
    let Some(holds) = holds else { return -1.0 };
    let d = if holds { 8 } else { d };
    let now = b.turn + (b.ctx.residual || b.ctx.post_residual) as u16;
    clip(d.saturating_sub(now.saturating_sub(start.max(1))) as f32 / 8.0, 0.0, 1.0)
}

/// A side can still Mega Evolve (G1-8.x): it has not, and an alive brought Pokémon of it holds the stone of
/// its species. Theirs: None while one of them (seen, or a preview member not yet seen while fewer than three
/// were) could hold one that is not shown.
fn can_mega(b: &Battle, s: Side) -> Option<bool> {
    let sd = b.side(s);
    if sd.mega_used || sd.team.iter().any(|m| m.mega) {
        return Some(false);
    }
    let stone = |it: ItemId, f: SpeciesId| battle::items::mega_form(it, f).is_some();
    if s == Side::Own {
        let n = (b.n_own as usize).min(6);
        return Some(b.picks.iter().flatten().map(|&p| p as usize).filter(|&p| p < n).any(|p| {
            let m = &sd.team[p];
            !m.fainted && matches!(m.item, ItemState::Held(it) if stone(it, m.form.unwrap_or(b.sets[p].species)))
        }));
    }
    let mut unsure = false;
    for m in sd.team.iter().filter(|m| m.seen && !m.fainted) {
        let Some(f) = m.form.or(m.species).or(m.preview) else {
            unsure = true;
            continue;
        };
        match m.item {
            ItemState::Held(it) if stone(it, f) => return Some(true),
            ItemState::Unknown if has_mega(f) => unsure = true,
            _ => {}
        }
    }
    if sd.team.iter().filter(|m| m.seen).count() < 3 {
        unsure |= sd.team.iter().filter(|m| !m.seen).any(|m| m.preview.or(m.species).map_or(true, has_mega));
    }
    if unsure {
        None
    } else {
        Some(false)
    }
}

// ------------------------------------------------------------------ rows

/// The Pokémon in each row, the player's view (`row_order_with` without the truth).
pub fn row_order(b: &Battle) -> [Option<Who>; N_ROWS] {
    row_order_with(b, None)
}

/// The Pokémon in each row. Ours (0..3): the picks in pick order (lead = row 0), so switch action 8 + p is
/// row p; no picks yet (preview): empty. Theirs (3..6): row 3 their active (or the one that just left),
/// then the seen ones, then with the truth the brought ones not seen yet, each in preview order (`seen` as
/// `b` shows it). `None`: an empty row (without the truth, a brought one of theirs not seen yet).
pub fn row_order_with(b: &Battle, t: Option<&Truth>) -> [Option<Who>; N_ROWS] {
    let mut out = [None; N_ROWS];
    let n = (b.n_own as usize).min(6);
    for (k, p) in b.picks.iter().enumerate() {
        if let Some(p) = p.filter(|&p| (p as usize) < n) {
            out[k] = Some(Who { side: Side::Own, slot: p });
        }
    }
    let team = &b.side(Side::Opp).team;
    let first = b.side(Side::Opp).active.slot.map(|x| x as usize).filter(|&x| x < 6);
    let mut k = THEIR_FIRST_ROW;
    let mut put = |i: usize, out: &mut [Option<Who>; N_ROWS]| {
        if k < N_ROWS && !out[THEIR_FIRST_ROW..k].contains(&Some(Who { side: Side::Opp, slot: i as u8 })) {
            out[k] = Some(Who { side: Side::Opp, slot: i as u8 });
            k += 1;
        }
    };
    if let Some(a) = first {
        put(a, &mut out);
    }
    for i in 0..6 {
        if team[i].seen {
            put(i, &mut out);
        }
    }
    if let Some(t) = t {
        for i in 0..6 {
            if t.brought[i] && !team[i].seen {
                put(i, &mut out);
            }
        }
    }
    out
}

/// Fills a [SPECIES_VOCAB, MOVE_VOCAB] u8 table (M2-1): 1 where the species can learn the move.
pub fn learnset_table(out: &mut [u8]) {
    assert_eq!(out.len(), vocab::SPECIES_VOCAB * vocab::MOVE_VOCAB);
    out.fill(0);
    for (s, bits) in learnsets::LEARNSET.iter().enumerate() {
        let row = &mut out[(s + 1) * vocab::MOVE_VOCAB..(s + 2) * vocab::MOVE_VOCAB];
        for (m, x) in row.iter_mut().enumerate() {
            *x = ((bits[m / 64] >> (m % 64)) & 1) as u8;
        }
    }
}

/// Whether species `s` can learn move `m` (the generated learnset table).
pub fn can_learn(s: SpeciesId, m: MoveId) -> bool {
    let bits = &learnsets::LEARNSET[s.0 as usize];
    (bits[m.0 as usize / 64] >> (m.0 % 64)) & 1 == 1
}

// ------------------------------------------------------------------ move classes

/// Whether `mv` switches its user out (U-turn, Volt Switch, Parting Shot, Baton Pass, ...).
pub fn is_pivot(mv: MoveId) -> bool {
    mv.data().self_switch != SelfSwitch::No
}

/// Whether `mv` heals its user or drains HP (the heal flag, a drain fraction or a heal fraction).
pub fn is_heal_or_drain(mv: MoveId) -> bool {
    let d = mv.data();
    d.has_flag(flag::HEAL) || d.drain.0 > 0 || d.heal.0 > 0
}

/// Expected hits for the doubles power column: 2-5 hits count 3.1, other ranges their middle, Triple Axel
/// and Triple Kick the sum of their power steps, Population Bomb all ten. (Singles: `estimate::dex_power`.)
pub fn dex_hits(mv: MoveId) -> f32 {
    let d = mv.data();
    let (lo, hi) = d.multihit;
    if hi == 0 {
        return 1.0;
    }
    if matches!(d.id, "tripleaxel" | "triplekick") {
        return (1..=hi as u32).sum::<u32>() as f32;
    }
    if d.multiaccuracy || lo == hi {
        return hi as f32;
    }
    if (lo, hi) == (2, 5) {
        return 3.1;
    }
    (lo as f32 + hi as f32) / 2.0
}

/// Type-chart multiplier of a move type against a pair of types (0 when immune); doubles.
pub fn type_multiplier(ty: Type, types: [Type; 2]) -> f32 {
    let mut m = 1.0;
    for t in types {
        if !t.is_real() || !ty.is_real() {
            continue;
        }
        if !type_affects(ty, t) {
            return 0.0;
        }
        m *= match effectiveness(ty, t) {
            1 => 2.0,
            -1 => 0.5,
            _ => 1.0,
        };
    }
    m
}

// ------------------------------------------------------------------ helpers

#[inline]
fn clip(x: f32, lo: f32, hi: f32) -> f32 {
    if x.is_finite() {
        x.clamp(lo, hi)
    } else {
        0.0
    }
}

#[inline]
fn b01(x: bool) -> f32 {
    x as u8 as f32
}

/// The value of a feature that can be missing: -1 when unknown.
#[inline]
fn or_missing(known: bool, x: impl FnOnce() -> f32) -> f32 {
    if known {
        x()
    } else {
        -1.0
    }
}

fn boost_scalar(s: i8, acc_eva: bool) -> f32 {
    let s = s.clamp(-6, 6) as f32;
    let d = if acc_eva { 3.0 } else { 2.0 };
    let m = if s >= 0.0 { (d + s) / d } else { d / (d - s) };
    clip(m.log2() / 2.0, -1.0, 1.0)
}

/// Timed volatiles (F9-1.3 onward): condition, column, the turns its elapsed count is divided by.
const TIMERS: [(Cond, usize, f32); 9] = [
    (conds::CONFUSION, F9_1_3, 4.0),
    (conds::DISABLE, F9_1_4, 4.0),
    (conds::PARTIALLYTRAPPED, F9_1_5, 5.0),
    (conds::YAWN, F9_1_6, 2.0),
    (conds::MAGNETRISE, F9_1_7, 5.0),
    // only Psychic Noise sets it in Reg M-D (2 turns)
    (conds::HEALBLOCK, F9_1_8, 2.0),
    (conds::THROATCHOP, F9_1_9, 2.0),
    (conds::SYRUPBOMB, F9_1_10, 4.0),
    (conds::UPROAR, F9_1_11, 3.0),
];

fn vol(a: &Active, c: Cond) -> Option<&Vol> {
    a.vols.iter().flatten().find(|v| v.cond == c)
}

/// A move slot's columns that depend on the move alone (category, power, pivot, setup, heal), one entry
/// per MoveId; the other columns 0.
fn move_template(mv: MoveId) -> &'static [f32; MOVE_STRIDE] {
    static T: std::sync::OnceLock<Vec<[f32; MOVE_STRIDE]>> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| {
        (0..MOVES.len())
            .map(|i| {
                let mv = MoveId(i as u16);
                let d = mv.data();
                let mut s = [0.0; MOVE_STRIDE];
                if i == 0 {
                    return s;
                }
                s[F7_2 + d.category as usize] = 1.0;
                let (lo, hi) = dex_power(mv);
                s[F7_15_1] = clip(lo / 150.0, 0.0, 2.0);
                s[F7_15_2] = clip(hi / 150.0, 0.0, 2.0);
                s[F7_6_1] = b01(is_pivot(mv));
                s[F7_6_2] = b01(is_setup(mv));
                s[F7_6_3] = b01(is_heal_or_drain(mv));
                s
            })
            .collect()
    });
    &t[mv.0 as usize]
}

/// Index of a Pokémon in the per-Pokémon arrays (own 0..6, opponent 6..12).
#[inline]
fn key(w: Who) -> usize {
    w.side.idx() * 6 + w.slot as usize % 6
}

/// Damage estimates for one call: each row's moves against the opposing active, and (with the truth) the
/// opposing active's least and most damaging hit into each row.
#[derive(Clone, Copy, Default)]
struct Damage {
    /// By row: per move slot.
    out: [[Option<Hit>; 4]; N_ROWS],
    /// By row: (best min_frac, best max_frac) of the opposing active's moves into it, when computed.
    incoming: [Option<(f32, f32)>; N_ROWS],
}

struct Ctx<'a> {
    /// The Battle the features read (revealed with the truth).
    b: &'a Battle,
    /// The Battle as the player has it (preview, seen).
    orig: &'a Battle,
    legal: Legal,
    dec: Decision,
    field: FieldView,
    rows: [Option<Who>; N_ROWS],
    act: [Option<Who>; 2],
    /// By `key`.
    fighters: [Option<Fighter>; 12],
    /// By `key`: the Mega form it would take by Mega Evolving now (filled with the truth only).
    megas: [Option<Fighter>; 12],
    /// The opponent's truth is known: every stat, ability, item and move of theirs.
    exact: bool,
}

impl<'a> Ctx<'a> {
    fn new(b: &'a Battle, orig: &'a Battle, rows: [Option<Who>; N_ROWS], legal: Legal, dec: Decision, truth: Option<&Truth>) -> Ctx<'a> {
        let mut fighters = [None; 12];
        let mut megas = [None; 12];
        for w in rows.iter().flatten() {
            if known_form(b, *w).is_some() {
                let mut f = Fighter::of(b, *w, false);
                match truth {
                    Some(t) => {
                        true_fighter_stats(b, t, *w, &mut f);
                        // an item never shown lost was never lost: the truth's "no item" is not Unburden's
                        if w.side == Side::Opp && orig.mon(*w).item == ItemState::Unknown {
                            f.vols &= !(vf::UNBURDEN | vf::UNBURDEN_MAYBE);
                        }
                    }
                    // their active transformed into ours battles with our stats (its HP stays unknown)
                    None => {
                        if let Some(st) = copied_own_stats(b, *w) {
                            f.stats[1..].copy_from_slice(&st[1..]);
                        }
                    }
                }
                fighters[key(*w)] = Some(f);
            }
        }
        if let Some(t) = truth {
            for w in rows.iter().flatten() {
                let Some(f) = fighters[key(*w)] else { continue };
                megas[key(*w)] = match w.side {
                    Side::Own => Fighter::mega_now(b, *w, None, None),
                    Side::Opp => match (t.set(*w), b.mon(*w).item) {
                        (Some(spec), ItemState::Held(stone)) if mega_form_now(b, *w, None).is_some() => mega_fighter(&f, stone, Some((spec.nature, spec.evs))),
                        _ => None,
                    },
                };
            }
        }
        Ctx { b, orig, legal, dec, field: FieldView::of(b), rows, act: [b.active(Side::Own), b.active(Side::Opp)], fighters, megas, exact: truth.is_some() }
    }

    fn fighter(&self, w: Who) -> Option<&Fighter> {
        self.fighters[key(w)].as_ref()
    }

    /// The Pokémon on the field facing a side's Pokémon.
    fn foe(&self, s: Side) -> Option<Who> {
        self.act[s.other().idx()].filter(|w| !self.b.mon(*w).fainted)
    }

    /// Its ability is known (ours unless transformed into an unknown ability; theirs once shown).
    fn ability_known(&self, w: Who) -> bool {
        self.exact || self.fighter(w).map_or(false, |f| f.ability.is_some())
    }

    /// Its ability and item are known.
    fn known(&self, w: Who) -> bool {
        self.ability_known(w) && (self.exact || w.side == Side::Own || self.b.mon(w).item != ItemState::Unknown)
    }

    /// Its stats are known: ours, theirs with the truth. (The damage, matchup and turn-order columns read
    /// it; a transformed active's own stats row and speed: `stats_row`, `speed_known`.)
    fn stats_known(&self, w: Who) -> bool {
        self.exact || w.side == Side::Own
    }

    /// Our active transformed into theirs: it battles with their stats (but HP).
    fn own_transformed(&self, w: Who) -> bool {
        w.side == Side::Own && self.act[0] == Some(w) && self.b.side(Side::Own).active.transformed.is_some()
    }

    /// The stats a row shows (F2-4), each None where unknown. Ours: exact, but while transformed the copied
    /// five are theirs (known with the truth only). Theirs: with the truth; while transformed into ours the
    /// copied five are ours, known without it.
    fn stats_row(&self, w: Who, me: &Fighter) -> [Option<u16>; 6] {
        let b = self.b;
        if self.exact {
            return me.stats.map(Some);
        }
        let mut out = [None; 6];
        if w.side == Side::Own {
            let slot = w.slot as usize;
            let own = own_form_stats(b, slot, b.mon(w).form.unwrap_or(b.sets[slot].species));
            out[0] = Some(own[0]);
            if !self.own_transformed(w) {
                out = own.map(Some);
            }
        } else if let Some(st) = copied_own_stats(b, w) {
            for i in 1..6 {
                out[i] = Some(st[i]);
            }
        }
        out
    }

    /// Its effective speed (F5-4) is worked out from known things only: ours (not transformed into theirs:
    /// their speed); theirs transformed into ours with its item and (copied) ability known (our speed, a
    /// Choice Scarf or Iron Ball of theirs); everything with the truth.
    fn speed_known(&self, w: Who) -> bool {
        let m = self.b.mon(w);
        self.exact
            || match w.side {
                Side::Own => !self.own_transformed(w),
                Side::Opp => copied_own_stats(self.b, w).is_some() && m.item != ItemState::Unknown && m.ability.is_some(),
            }
    }

    fn damage(&self, parts: Parts) -> Damage {
        let b = self.b;
        let mut d = Damage::default();
        for (r, row) in self.rows.iter().enumerate() {
            let Some(w) = *row else { continue };
            let Some(foe) = self.foe(w.side) else { continue };
            let active = self.act[w.side.idx()] == Some(w);
            if b.mon(w).fainted || !(if active { parts.active } else { parts.bench }) {
                continue;
            }
            let (Some(a), Some(t)) = (self.fighter(w), self.fighter(foe)) else { continue };
            for (j, mv) in row_moves(b, w).iter().enumerate() {
                if let Some(mv) = mv {
                    d.out[r][j] = Some(estimate(&self.field, a, *mv, t, Some(b)));
                }
            }
        }
        if !self.exact {
            return d;
        }
        for (r, row) in self.rows.iter().enumerate() {
            let Some(w) = *row else { continue };
            let Some(foe) = self.foe(w.side) else { continue };
            if b.mon(w).fainted {
                continue;
            }
            let (Some(a), Some(t)) = (self.fighter(foe), self.fighter(w)) else { continue };
            // the foe's own row already holds its hits on the Pokémon facing it
            let active = self.act[w.side.idx()] == Some(w);
            let fr = self.rows.iter().position(|x| *x == Some(foe));
            if (active && !parts.active) || (!active && !parts.incoming_bench) {
                continue;
            }
            let mut best = (0.0f32, 0.0f32);
            for (j, mv) in row_moves(b, foe).iter().enumerate() {
                let Some(mv) = mv else { continue };
                let h = match (active, fr) {
                    (true, Some(fr)) => d.out[fr][j].unwrap_or_default(),
                    _ => estimate(&self.field, a, *mv, t, Some(b)),
                };
                best.0 = best.0.max(h.min_frac());
                best.1 = best.1.max(h.max_frac());
            }
            d.incoming[r] = Some((clip(best.0, 0.0, 2.0), clip(best.1, 0.0, 2.0)));
        }
        d
    }

    fn row(&self, r: usize, f: &mut [f32], ids: &mut [i32], dmg: &Damage) {
        let b = self.b;
        let Some(w) = self.rows[r] else { return };
        let m = b.mon(w);
        let own = w.side == Side::Own;
        let side = b.side(w.side);
        let a = &side.active;
        let active = self.act[w.side.idx()] == Some(w);
        f[F2_5] = b01(own);
        f[F3_1] = clip(m.hp / 100.0, 0.0, 1.0);
        let Some(form) = known_form(b, w) else { return };
        let Some(me) = self.fighter(w) else { return };

        // identity
        let types = if active { b.types(w).unwrap_or(form.data().types) } else { form.data().types };
        for t in types {
            if t.is_real() {
                f[F1_1 + t as usize] = 1.0;
            }
        }
        let base = form.data().base_stats;
        for i in 0..6 {
            f[F1_2_1 + i] = clip(base[i] as f32 / 255.0, 0.0, 1.0);
        }
        ids[F1_3] = vocab::species(m.form.or(m.species).or(m.preview));

        // build: the stats it battles with (a transformed active's copied ones), each where known
        f[F2_2] = b01(matches!(m.item, ItemState::Gone(_)));
        for (i, st) in self.stats_row(w, me).into_iter().enumerate() {
            f[F2_4_1 + i] = st.map_or(-1.0, |st| clip(st as f32 / 400.0, 0.0, 2.0));
        }
        ids[F2_6] = vocab::item(m.item);
        ids[F2_7] = vocab::ability(m.ability);

        // condition
        let st = match m.status {
            Status::Brn => Some(0),
            Status::Frz => Some(1),
            Status::Par => Some(2),
            Status::Psn => Some(3),
            Status::Slp => Some(4),
            Status::Tox => Some(5),
            Status::None => None,
        };
        if let Some(i) = st {
            f[F3_2 + i] = 1.0;
        }
        f[F3_3] = match m.status {
            Status::Slp => clip(m.status_count as f32 / 5.0, 0.0, 1.0),
            Status::Tox if active => clip(b.turn.saturating_sub(m.status_start.max(a.entered)) as f32 / 5.0, 0.0, 1.0),
            _ => 0.0,
        };
        if active {
            for i in 0..N_BOOSTS {
                f[F3_4_1 + i] = boost_scalar(a.boosts[i], i >= 5);
            }
            // from the Battle as shown: the same in both fills (Slow Start's bit needs its ability shown, as
            // its entry row does)
            vols::write(self.orig, w, a, &mut f[F3_5..F3_5 + vols::N_VOLS]);
            f[F3_6_1] = b01(a.move_actions == 0);
            f[F3_6_2] = b01(matches!(a.lock, Lock::Charging { .. }));
            f[F3_6_3] = b01(matches!(a.lock, Lock::Recharge { .. }));
            f[F3_7] = clip(b.track.sides[w.side.idx()].stall_streak as f32 / 3.0, 0.0, 1.0);
            f[F3_8] = clip(b.turn.saturating_sub(a.entered) as f32 / 10.0, 0.0, 1.0);
            if let Some(v) = vol(a, conds::ENCORE) {
                f[F9_1_1] = clip(b.elapsed(v.start) as f32 / 3.0, 0.0, 1.0);
            }
            if let Some(v) = vol(a, conds::TAUNT) {
                f[F9_1_2] = clip(b.elapsed(v.start) as f32 / 3.0, 0.0, 1.0);
            }
            // the other timed volatiles legal in Reg M-D, each over its duration
            for (c, at, d) in TIMERS {
                if let Some(v) = vol(a, c) {
                    f[at] = clip(b.elapsed(v.start) as f32 / d, 0.0, 1.0);
                }
            }
            // a change of ability and the last move are shown by rows: the same in both fills
            let om = self.orig.mon(w);
            f[F3_12] = b01(om.ability != om.base_ability);
            ids[F3_14] = vocab::mv(a.last_move);
        }
        f[F3_9] = b01(active);
        f[F3_11] = b01(m.mega);

        // grounded: on the field now; on the bench as it would enter (its own ability, no volatiles)
        if !m.fainted {
            let gf = if active {
                let suppressed = vol(a, conds::GASTROACID).is_some();
                Fighter { ability: if suppressed { None } else { me.ability }, ..*me }
            } else {
                Fighter { types: me.form.data().types, vols: 0, ability: m.base_ability.or(me.ability), ..*me }
            };
            f[F3_13] = or_missing(self.known(w), || b01(grounded(&gf, &self.field)));
        }

        // knowledge, evidence
        f[F4_4] = b01(m.was_lead);
        f[F4_5] = b01(m.hp_estimated);
        f[F4_6] = b01(m.pp_uncertain);
        f[F6_3] = clip(m.entries as f32 / 4.0, 0.0, 1.0);
        let t = &b.track.sides[w.side.idx()];
        f[F6_1] = clip(m.biggest_hit / 100.0, 0.0, 1.0);
        f[F6_2_1] = clip(t.moved[w.slot as usize % 6][0] as f32 / 5.0, 0.0, 1.0);
        f[F6_2_2] = clip(t.moved[w.slot as usize % 6][1] as f32 / 5.0, 0.0, 1.0);

        // matchup. Effective speed: players::view::speed (Unburden counted while it never left the field
        // since its first entry: the Battle does not date the loss of an item)
        let alive = !m.fainted;
        let foe = self.foe(w.side).filter(|_| alive);
        let my_speed = speed(me, &self.field) as f32;
        f[F5_4] = or_missing(self.speed_known(w), || clip(my_speed / 400.0, 0.0, 4.0));
        if let Some(x) = foe {
            let known = self.stats_known(w) && self.stats_known(x);
            // sure only over the whole range an undated Unburden leaves (as players::order)
            let (mlo, mhi) = speed_range(me, &self.field);
            let (tlo, thi) = self.fighter(x).map_or((0, 0), |t| speed_range(t, &self.field));
            let (faster, slower) = (mlo > thi, mhi < tlo);
            let (fs, sl) = if self.field.trick_room { (slower, faster) } else { (faster, slower) };
            f[F5_1_1] = or_missing(known, || b01(fs));
            f[F5_1_2] = or_missing(known, || b01(sl));
            let inc = dmg.incoming[r];
            f[F5_5_1] = or_missing(known, || inc.map_or(0.0, |x| x.0));
            f[F5_5_2] = or_missing(known, || inc.map_or(0.0, |x| x.1));
        }

        // switch-in cost: theirs depends on their max HP, known only with the truth. It enters again as
        // itself: its own form (a transformed active; HP was never copied) and the ability it re-enters
        // with (Skill Swap, Role Play, Trace, Mummy... end on switching out)
        if alive {
            let known = self.stats_known(w);
            let own_form = if own { Some(m.form.unwrap_or(b.sets[w.slot as usize].species)) } else { m.form.or(m.species).or(m.preview) };
            let form = match (active && a.transformed.is_some(), own_form) {
                (true, Some(form)) => form,
                _ => me.form,
            };
            let entering = Fighter { form, ability: m.base_ability.or(me.ability), ..*me };
            let loss = hazard_loss(b, &entering, &self.field);
            f[F10_1] = or_missing(known, || clip(loss, 0.0, 1.0));
            f[F10_2] = or_missing(known, || b01(loss >= m.hp / 100.0));
        }

        // moves
        let moves = row_moves(b, w);
        let pp = b.pp_left(w);
        let transformed = active && a.transformed.is_some();
        let foe_f = foe.and_then(|x| self.fighter(x));
        let foe_hp = foe.map_or(0.0, |x| b.mon(x).hp / 100.0);
        let foe_moves: [MoveId; 4] = foe.map_or([MoveId::NONE; 4], |x| row_moves(b, x).map(|m| m.unwrap_or(MoveId::NONE)));
        let me_mega = self.megas[key(w)];
        let foe_mega = foe.and_then(|x| self.megas[key(x)]);
        let ab_known = self.ability_known(w);
        let vs_known = foe.map_or(false, |x| self.known(x));
        let dmg_known = foe.map_or(false, |x| self.stats_known(w) && self.stats_known(x));
        for (j, mv) in moves.iter().enumerate() {
            let Some(mv) = *mv else { continue };
            let d = mv.data();
            let status = d.category == Category::Status;
            let s = &mut f[MOVE_BASE + MOVE_STRIDE * j..MOVE_BASE + MOVE_STRIDE * (j + 1)];
            s.copy_from_slice(move_template(mv));
            let h = dmg.out[r][j];
            // real type and priority: the user's ability
            let (ty, prio) = match h {
                Some(h) => (h.move_type, h.priority),
                None => (estimate::move_type(me, mv, &self.field).0, estimate::priority(me, mv, &self.field)),
            };
            if !ab_known {
                s[F7_14..F7_14 + F7_14_LEN].fill(-1.0);
            } else if ty.is_real() {
                s[F7_14 + ty as usize] = 1.0;
            }
            s[F7_17] = or_missing(ab_known, || clip((prio as f32 + 7.0) / 14.0, 0.0, 1.0));
            let max = if transformed { 5 } else { d.max_pp };
            s[F7_7] = match pp[j] {
                Some(left) if max > 0 => clip(left as f32 / max as f32, 0.0, 1.0),
                _ => 0.0,
            };
            if active {
                s[F7_8_1] = b01(vol(a, conds::DISABLE).map_or(false, |v| v.detail == VolDetail::Move(mv)));
                s[F7_8_2] = b01(locked_into(b, w, mv));
            }
            ids[F7_13 + j] = vocab::mv(Some(mv));
            let (Some(foe_f), Some(h)) = (foe_f, h) else { continue };
            // against the opposing active: accuracy and effectiveness read both sides' abilities and items
            s[F7_16] = or_missing(self.known(w) && vs_known, || clip(h.accuracy, 0.0, 1.0));
            s[F7_18] = if status { 0.0 } else { or_missing(ab_known && vs_known, || clip(h.effectiveness / 4.0, 0.0, 1.0)) };
            if !status {
                let (lo, hi) = (h.min_frac(), h.max_frac());
                let ko = |x: f32| b01(foe_hp > 0.0 && x >= foe_hp);
                s[F7_19_1] = or_missing(dmg_known, || clip(lo, 0.0, 2.0));
                s[F7_19_2] = or_missing(dmg_known, || clip(hi, 0.0, 2.0));
                s[F7_20_1] = or_missing(dmg_known, || ko(lo));
                s[F7_20_2] = or_missing(dmg_known, || ko(hi));
                s[F7_20_3] = or_missing(dmg_known, || ko(2.0 * lo));
                s[F7_20_4] = or_missing(dmg_known, || ko(2.0 * hi));
            }
            if dmg_known {
                let (fi, la) = turn_order(&self.field, me, None, mv, foe_f, foe_mega.as_ref(), &foe_moves);
                let (mf, ml) = match me_mega.as_ref() {
                    Some(mm) => turn_order(&self.field, me, Some(mm), mv, foe_f, foe_mega.as_ref(), &foe_moves),
                    None => (fi, la),
                };
                s[F7_21_1] = b01(fi);
                s[F7_21_2] = b01(la);
                s[F7_21_3] = b01(mf);
                s[F7_21_4] = b01(ml);
            } else {
                s[F7_21_1..=F7_21_4].fill(-1.0);
            }
        }
    }

    fn field(&self, f: &mut [f32]) {
        let b = self.b;
        f[G10_1 + self.dec.kind as usize] = 1.0;
        f[G10_2_1] = b01(self.dec.opp_yet_to_act);
        f[G10_2_2] = b01(self.dec.opp_replacing_too);
        f[G10_2_3] = b01(self.dec.passes_on);
        f[G1_1] = clip(b.turn as f32 / 30.0, 0.0, 1.0);
        f[G1_2_2] = b01(self.legal.trapped);
        let fainted = |s: usize| b.sides[s].team.iter().filter(|t| t.fainted).count() as f32;
        f[G1_4_1] = clip((3.0 - fainted(0)) / 3.0, 0.0, 1.0);
        f[G1_4_2] = clip((3.0 - fainted(1)) / 3.0, 0.0, 1.0);
        if let Some(w) = b.field.weather {
            let k = match w.cond.id() {
                "sunnyday" | "desolateland" => Some(0),
                "raindance" | "primordialsea" => Some(1),
                "sandstorm" => Some(2),
                "snowscape" | "hail" => Some(3),
                _ => None,
            };
            if let Some(k) = k {
                f[G2_1 + k] = 1.0;
            }
            f[G2_2] = b01(matches!(w.cond.id(), "desolateland" | "primordialsea" | "deltastream"));
            f[G9_1] = clip(b.elapsed(w.start) as f32 / 8.0, 0.0, 1.0);
        }
        if let Some(t) = b.field.terrain {
            let k = match t.cond.id() {
                "electricterrain" => Some(0),
                "grassyterrain" => Some(1),
                "mistyterrain" => Some(2),
                "psychicterrain" => Some(3),
                _ => None,
            };
            if let Some(k) = k {
                f[G2_4 + k] = 1.0;
            }
            f[G2_5] = clip(b.elapsed(t.start) as f32 / 8.0, 0.0, 1.0);
        }
        // ROOMS order: trickroom, magicroom, wonderroom, gravity, fairylock
        let rooms = &b.field.rooms;
        f[G2_6_1] = b01(rooms[0].is_some());
        f[G2_6_2] = b01(rooms[R_GRAVITY].is_some());
        f[G2_6_3] = b01(rooms[R_MAGICROOM].is_some());
        f[G2_6_4] = b01(rooms[2].is_some());
        for (r, at) in [(0, G2_7), (R_GRAVITY, G2_8_1), (R_MAGICROOM, G2_8_2), (2, G2_8_3)] {
            if let Some(t) = rooms[r] {
                f[at] = clip(b.elapsed(t.start) as f32 / 5.0, 0.0, 1.0);
            }
        }
        // turns left: 5, or 8 when the setter holds the item that extends it; strong weathers never end
        if let Some(w) = b.field.weather {
            let rock = match w.cond.id() {
                "sunnyday" => Some("heatrock"),
                "raindance" => Some("damprock"),
                "sandstorm" => Some("smoothrock"),
                "snowscape" | "hail" => Some("icyrock"),
                _ => None,
            };
            f[G9_4] = if f[G2_2] == 1.0 { 1.0 } else { turns_left(b, w.start, w.by, w.item, rock, 5) };
        }
        if let Some(t) = b.field.terrain {
            f[G2_9] = turns_left(b, t.start, t.by, t.item, Some("terrainextender"), 5);
        }
        for (s, at) in [(0, G3_5_1), (1, G3_6_1)] {
            let c = &b.sides[s].conds;
            for (i, (clay, d)) in [(true, 5), (true, 5), (true, 5), (false, 4), (false, 5)].into_iter().enumerate() {
                if let Some(x) = c[i] {
                    f[at + i] = turns_left(b, x.start, x.by, x.item, clay.then_some("lightclay"), d);
                }
            }
        }
        if let Some(w) = b.active(Side::Opp) {
            f[G1_2_3] = opp_trap(b, w).map_or(-1.0, b01);
        }
        f[G1_8_1] = can_mega(b, Side::Own).map_or(-1.0, b01);
        f[G1_8_2] = can_mega(b, Side::Opp).map_or(-1.0, b01);
        // SIDE_CONDS order: reflect, lightscreen, auroraveil, tailwind, safeguard, spikes, toxicspikes,
        // stealthrock, stickyweb, quickguard (Mist is not in Champions)
        let sides = [(G3_1_1, G3_1_7, G3_1_8, G3_1_9, G3_1_10, G3_2_1), (G3_3_1, G3_3_7, G3_3_8, G3_3_9, G3_3_10, G3_4_1)];
        for (s, (flags, rock, spikes, tspikes, web, timed)) in sides.into_iter().enumerate() {
            let c = &b.sides[s].conds;
            for i in 0..5 {
                f[flags + i] = b01(c[i].is_some());
            }
            f[rock] = b01(c[7].is_some());
            f[spikes] = c[5].map_or(0.0, |x| clip(x.layers as f32 / 3.0, 0.0, 1.0));
            f[tspikes] = c[6].map_or(0.0, |x| clip(x.layers as f32 / 2.0, 0.0, 1.0));
            f[web] = b01(c[8].is_some());
            for (i, d) in [8.0, 8.0, 8.0, 4.0, 5.0].into_iter().enumerate() {
                if let Some(x) = c[i] {
                    f[timed + i] = clip(b.elapsed(x.start) as f32 / d, 0.0, 1.0);
                }
            }
        }
        for (s, at) in [(0, G6_1_1), (1, G6_2_1)] {
            let t = &b.track.sides[s];
            let n = t.turns.max(1) as f32;
            f[at] = clip(t.switches as f32 / n, 0.0, 1.0);
            f[at + 1] = clip(t.protects as f32 / n, 0.0, 1.0);
            f[at + 2] = clip(t.setups as f32 / n, 0.0, 1.0);
            f[at + 3] = clip(t.attacks as f32 / n, 0.0, 1.0);
        }
        // pending on a side: its own Wish; the other side's Future Sight
        for (s, (wish, fs)) in [(0, (G9_2_1, G9_2_2)), (1, (G9_3_1, G9_3_2))] {
            let t = &b.track.sides[s];
            f[wish] = b01(t.wish_turn.map_or(false, |x| x.saturating_add(1) == b.turn));
            if let Some(x) = b.track.sides[1 - s].future_turn {
                let lands = x.saturating_add(2);
                if lands >= b.turn {
                    f[fs] = clip((lands - b.turn + 1) as f32 / 2.0, 0.0, 1.0);
                }
            }
        }
    }

    fn last(&self, f: &mut [f32], ids: &mut [i32]) {
        let b = self.b;
        for (s, (act, first, taken)) in [(0, (L1_1, L1_2_2, L1_3_1)), (1, (L1_4, L1_5_2, L1_6_1))] {
            let r = &b.sides[s].last;
            let o = &b.sides[1 - s].last;
            let k = match r.act {
                Act::Move | Act::Pivot => 0,
                Act::Switch => 1,
                Act::None | Act::Cant => 2,
            };
            f[act + k] = 1.0;
            let moving = |x: &TurnRecord| matches!(x.act, Act::Move | Act::Pivot) && x.order > 0;
            f[first] = b01(moving(r) && moving(o) && r.order < o.order);
            f[taken] = clip(o.damage / 100.0, 0.0, 2.0);
            let t = &b.track.sides[s];
            f[taken + 1] = clip(t.faints_last as f32 / 3.0, 0.0, 1.0);
            f[taken + 2] = b01(t.item_last);
            f[taken + 3] = b01(t.ability_last);
            let mv = if matches!(r.act, Act::Move | Act::Pivot) { r.mv } else { None };
            let (mi, si) = if s == 0 { (L2_1_1, L2_2_1) } else { (L2_1_2, L2_2_2) };
            ids[mi] = vocab::mv(mv);
            if let Some(to) = r.to {
                let side = if s == 0 { Side::Own } else { Side::Opp };
                let t = b.mon(Who { side, slot: to });
                ids[si] = vocab::species(t.form.or(t.species));
            }
            // how its action went (L4-x.1..14)
            let at = if s == 0 { L4_1_1 } else { L4_2_1 };
            f[at] = b01(r.missed);
            f[at + 1] = b01(r.failed);
            f[at + 2] = b01(r.protected);
            f[at + 3] = clip(r.hits as f32 / 5.0, 0.0, 1.0);
            match r.eff {
                Some(Eff::Super | Eff::Extreme) => f[at + 4] = 1.0,
                Some(Eff::Resisted | Eff::MostlyIneffective) => f[at + 5] = 1.0,
                Some(Eff::Immune) => f[at + 6] = 1.0,
                _ => {}
            }
            let cant = match r.cant {
                None => None,
                Some(CantReason::Status(Status::Slp)) => Some(7),
                Some(CantReason::Status(Status::Frz)) => Some(8),
                Some(CantReason::Status(Status::Par)) => Some(9),
                Some(CantReason::Cond(c)) if c == conds::FLINCH => Some(10),
                Some(_) => Some(11),
            };
            if let Some(k) = cant {
                f[at + k] = 1.0;
            }
            f[at + 12] = b01(r.confusion_hit);
            f[at + 13] = b01(r.dragged);
        }
        f[L3_2] = b01(b.turn <= 1);
    }
}

/// Current form for the row's facts: the species it transformed into while active, else its form, else
/// its species, else the preview species.
fn known_form(b: &Battle, w: Who) -> Option<SpeciesId> {
    let m = b.mon(w);
    let a = &b.side(w.side).active;
    if a.slot == Some(w.slot) && !a.out {
        if let Some(t) = a.transformed {
            return Some(t);
        }
    }
    if w.side == Side::Own && w.slot >= b.n_own {
        return None;
    }
    m.form.or(m.species).or(m.preview)
}

/// Move slots of a Pokémon: its copied moves while transformed on the field, else its own (the
/// opponent's: those revealed, in order of first use).
fn row_moves(b: &Battle, w: Who) -> [Option<MoveId>; 4] {
    let a = &b.side(w.side).active;
    if a.slot == Some(w.slot) && !a.out && a.transformed.is_some() {
        a.t_moves
    } else {
        b.mon(w).moves
    }
}

/// The active Pokémon must use `mv` (Encore, a locked or charging move, or a choice lock shown by a
/// known Choice item or Gorilla Tactics).
fn locked_into(b: &Battle, w: Who, mv: MoveId) -> bool {
    let a = &b.side(w.side).active;
    if a.slot != Some(w.slot) || a.out {
        return false;
    }
    if vol(a, conds::ENCORE).map_or(false, |v| v.detail == VolDetail::Move(mv)) {
        return true;
    }
    match a.lock {
        Lock::Locked { mv: m, .. } if m == mv => return true,
        Lock::Charging { mv: Some(m), .. } if m == mv => return true,
        _ => {}
    }
    if a.choice_lock == Some(mv) {
        let m = b.mon(w);
        let suppressed = b.field.rooms[R_MAGICROOM].is_some() || m.ability.map(|x| x.id()) == Some("klutz");
        let choice = matches!(m.item, ItemState::Held(i) if i.data().is_choice) && !suppressed;
        let gorilla = m.ability.map(|x| x.id()) == Some("gorillatactics");
        return choice || gorilla;
    }
    false
}
