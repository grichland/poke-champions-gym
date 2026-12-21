//! The doubles `max_damage` player over the shared estimate (`estimate_mode` with the doubles screens
//! and the 0.75 spread modifier):
//! - turn: per position, the legal move and target with the highest expected damage on the foes: a
//!   single target scores the foe at that location (the other foe when that position is empty); a move
//!   hitting all foes scores their sum, less what it does to the ally when it hits the ally too; a move at
//!   a random foe scores the mean. A damaging move is never aimed at the ally or itself. With Mega offered
//!   only the Mega variants are candidates (scored as the Mega form). Ties go to the lowest action. With
//!   nothing damaging, the lowest legal move action not aimed at the ally; switches only when no move is legal.
//! - replace: the bench member whose best attack on the foes on the field is the strongest; pass when only
//!   pass is legal.
//! - preview: each Pokémon scored by its best attack summed over the opponent's six; the four highest
//!   (ties to the lower roster index), the two best leading.

use super::layout::{decode, preview_action, DKind, TurnAction, MEGA0, N_TURN, PASS, SWITCH0};
use super::view::{DMon, DView, ItemSeen};
use super::{Decision, DoublesPlayer};
use crate::estimate::{estimate_mode, Mode};
use crate::view::{neutral_stats, vf, Fighter, FieldView};
use crate::Rng;
use battle::Side;
use cg_engine::sim::calc::stat_from_points;
use cg_engine::sim::data::*;

/// The doubles `max_damage` player (see the module header).
#[derive(Default, Clone, Copy, Debug)]
pub struct MaxDamageDoubles;

/// The estimate's volatile bits (`view::vf`) of a view Pokémon.
fn vol_flags(m: &DMon) -> u16 {
    let mut f = 0;
    for &c in m.vols() {
        f |= match c {
            c if c == conds::MAGNETRISE => vf::MAGNETRISE,
            c if c == conds::SMACKDOWN => vf::SMACKDOWN,
            c if c == conds::INGRAIN => vf::INGRAIN,
            c if c == conds::FLASHFIRE => vf::FLASHFIRE,
            c if c == conds::CHARGE => vf::CHARGE,
            c if c == conds::SUBSTITUTE => vf::SUBSTITUTE,
            c if c == conds::CONFUSION => vf::CONFUSION,
            c if c == conds::YAWN => vf::YAWN,
            c if c == conds::TAUNT => vf::TAUNT,
            _ => 0,
        };
    }
    f
}

/// A Pokémon of the view as the estimate reads it (`rel` 0 own, 1 opponent); `mega`: own, as its Mega
/// form after Mega Evolving this turn. In an open view both sides' stats are the true ones and the Mega
/// form's are exact.
pub fn fighter(v: &DView, rel: usize, r: usize, mega: bool) -> Fighter {
    let m = &v.sides[rel].mons[r];
    let mut form = m.form;
    let mut types = m.types;
    let mut stats = m.stats;
    let mut ability = m.ability;
    if mega {
        // an open view: the form the game itself would give (its flag, also after the stone is lost)
        let to = match m.item {
            _ if v.open => m.can_mega,
            ItemSeen::Held(it) => battle::items::mega_form(it, m.form),
            _ => None,
        };
        if let Some(f) = to {
            let (b0, b1) = (m.form.data().base_stats, f.data().base_stats);
            if v.open {
                // exact from the set's nature and stat points (HP stays)
                for (i, st) in [(1, Stat::Atk), (2, Stat::Def), (3, Stat::Spa), (4, Stat::Spd), (5, Stat::Spe)] {
                    stats[i] = stat_from_points(b1[i], m.evs[i], st, m.nature);
                }
            } else {
                // own stats in the new form: the change in base stats (exact for a neutral nature)
                for i in 1..6 {
                    stats[i] = (stats[i] as i32 + b1[i] as i32 - b0[i] as i32).max(1) as u16;
                }
            }
            form = f;
            types = f.data().types;
            let ab = f.data().abilities[0];
            if ab.0 != 0 {
                ability = Some(ab);
            }
        }
    }
    // an open view holds the true stats
    if rel == 1 && !v.open {
        stats = neutral_stats(form);
    }
    let magic_room = v.has_room(conds::MAGICROOM);
    let (item, no_item) = match m.item {
        ItemSeen::Held(i) => (if magic_room || ability.map(|a| a.id()) == Some("klutz") { None } else { Some(i) }, false),
        ItemSeen::Gone => (None, true),
        ItemSeen::Unknown => (None, false),
    };
    Fighter {
        side: if rel == 0 { Side::Own } else { Side::Opp },
        who: None,
        form,
        types,
        stats,
        boosts: m.boosts,
        ability,
        item,
        no_item,
        status: m.status,
        hp: m.hp_pct,
        vols: vol_flags(m),
        active: m.active(),
    }
}

/// The field as the estimate reads it, screens by side as the view has them (0 own, 1 opponent).
pub fn field_view(v: &DView) -> FieldView {
    let mut f = FieldView::default();
    let suppressed = (0..2).any(|rel| v.sides[rel].mons.iter().any(|m| m.active() && !m.fainted && m.ability.map_or(false, |a| a.data().suppress_weather)));
    if !suppressed && !v.weather.c.is_none() {
        f.weather = Some(v.weather.c);
    }
    if !v.terrain.c.is_none() {
        f.terrain = Some(v.terrain.c);
    }
    f.trick_room = v.has_room(conds::TRICKROOM);
    f.wonder_room = v.has_room(conds::WONDERROOM);
    f.gravity = v.has_room(conds::GRAVITY);
    for rel in 0..2 {
        let s = &v.sides[rel];
        for (k, c) in [conds::REFLECT, conds::LIGHTSCREEN, conds::AURORAVEIL, conds::TAILWIND, conds::SAFEGUARD].iter().enumerate() {
            f.screens[rel][k] = s.has_cond(*c);
        }
    }
    f
}

/// Alive Pokémon on the field of a side (roster indices).
fn on_field(v: &DView, rel: usize) -> Vec<usize> {
    (0..6).filter(|&r| {
        let m = &v.sides[rel].mons[r];
        m.active() && !m.fainted
    })
    .collect()
}

/// Expected damage fraction with the doubles modifiers (`spread`: the 0.75 spread modifier).
fn exp(field: &FieldView, atk: &Fighter, mv: MoveId, def: &Fighter, spread: bool) -> f32 {
    estimate_mode(field, atk, mv, def, None, Mode { doubles: true, spread }).expected()
}

/// Best expected fraction of a move list against one defender, single target.
fn best_attack(field: &FieldView, atk: &Fighter, moves: &[MoveId], def: &Fighter) -> f32 {
    moves.iter().filter(|m| !m.is_none()).map(|&mv| exp(field, atk, mv, def, false)).fold(0.0, f32::max)
}

/// The score of own Pokémon `me` (roster) at position `pos` using move `mv` at location `loc`; None for a
/// damaging move aimed at its own side.
fn score(v: &DView, field: &FieldView, me: usize, pos: usize, mv: MoveId, loc: i8, mega: bool) -> Option<f32> {
    let d = mv.data();
    let damaging = d.category != Category::Status && !mv.is_none();
    if loc < 0 {
        return if damaging { None } else { Some(0.0) };
    }
    if !damaging {
        return Some(0.0);
    }
    let atk = fighter(v, 0, me, mega);
    let foes = on_field(v, 1);
    if foes.is_empty() {
        return Some(0.0);
    }
    let def = |r: usize| fighter(v, 1, r, false);
    if loc > 0 {
        let at = v.opp_at((loc - 1) as usize).filter(|r| foes.contains(r));
        let s = match at {
            Some(r) => exp(field, &atk, mv, &def(r), false),
            // the position is empty: the move goes to the other foe
            None => foes.iter().map(|&r| exp(field, &atk, mv, &def(r), false)).fold(0.0, f32::max),
        };
        return Some(s);
    }
    match d.target {
        Target::AllAdjacentFoes | Target::AllAdjacent => {
            let ally: Vec<usize> = if d.target == Target::AllAdjacent { on_field(v, 0).into_iter().filter(|&r| r != me).collect() } else { Vec::new() };
            let spread = foes.len() + ally.len() > 1;
            let mut s: f32 = foes.iter().map(|&r| exp(field, &atk, mv, &def(r), spread)).sum();
            for &r in &ally {
                s -= exp(field, &atk, mv, &fighter(v, 0, r, false), spread);
            }
            let _ = pos;
            Some(s)
        }
        _ => Some(foes.iter().map(|&r| exp(field, &atk, mv, &def(r), false)).sum::<f32>() / foes.len() as f32),
    }
}

/// The turn rule (see the module header).
fn choose_turn(v: &DView, d: &Decision) -> u16 {
    let pos = d.pos as usize;
    let legal: Vec<u16> = (0..N_TURN as u16).filter(|&a| d.mask[a as usize]).collect();
    if legal.len() <= 1 {
        return legal.first().copied().unwrap_or(PASS);
    }
    let Some(me) = v.own_at(pos) else { return legal[0] };
    let field = field_view(v);
    let mega = legal.iter().any(|&a| (MEGA0..SWITCH0).contains(&a));
    let moves = v.sides[0].mons[me].moves;
    let mut best: Option<(f32, u16)> = None;
    let mut fallback: Option<u16> = None;
    for &a in &legal {
        let Some(TurnAction::Move { slot, loc, mega: m }) = decode(a) else { continue };
        if m != mega {
            continue;
        }
        // Struggle or a forced move (action 2 alone among the moves) is taken whatever its score
        let mv = moves[slot as usize];
        let Some(s) = score(v, &field, me, pos, mv, loc, m) else { continue };
        fallback.get_or_insert(a);
        if best.map_or(true, |(b, _)| s > b) {
            best = Some((s, a));
        }
    }
    match best {
        Some((s, a)) if s > 0.0 => a,
        _ => fallback.or_else(|| legal.iter().copied().find(|&a| a < SWITCH0)).unwrap_or(legal[0]),
    }
}

/// The replace rule (see the module header).
fn choose_replace(v: &DView, d: &Decision) -> u16 {
    let field = field_view(v);
    let foes = on_field(v, 1);
    let mut best: Option<(f32, u16)> = None;
    for s in 0..4u16 {
        let a = SWITCH0 + s;
        if !d.mask[a as usize] {
            continue;
        }
        let Some(r) = v.sides[0].mons.iter().position(|m| m.slot == s as i8) else { continue };
        let atk = fighter(v, 0, r, false);
        let moves = v.sides[0].mons[r].moves;
        let sc = foes.iter().map(|&f| best_attack(&field, &atk, &moves, &fighter(v, 1, f, false))).fold(0.0, f32::max);
        if best.map_or(true, |(b, _)| sc > b) {
            best = Some((sc, a));
        }
    }
    best.map(|x| x.1).or_else(|| d.first_legal()).unwrap_or(PASS)
}

/// The four picks (two leads first) by summed best attack over the opponent's six species.
pub fn preview_picks(v: &DView) -> [u8; 4] {
    let field = FieldView::default();
    let foes: Vec<Fighter> = (0..6).map(|r| fighter(v, 1, r, false)).collect();
    let mut scored: Vec<(f32, usize)> = (0..6)
        .map(|i| {
            let me = fighter(v, 0, i, false);
            let moves = v.sides[0].mons[i].moves;
            (foes.iter().map(|f| best_attack(&field, &me, &moves, f)).sum(), i)
        })
        .collect();
    scored.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal).then(x.1.cmp(&y.1)));
    [scored[0].1 as u8, scored[1].1 as u8, scored[2].1 as u8, scored[3].1 as u8]
}

impl DoublesPlayer for MaxDamageDoubles {
    fn name(&self) -> &'static str {
        "max_damage"
    }
    fn choose(&mut self, v: &DView, d: &Decision, _rng: &mut Rng) -> u16 {
        match d.kind {
            DKind::Preview => preview_action(preview_picks(v)).unwrap_or(0),
            DKind::Turn => choose_turn(v, d),
            DKind::Replace => choose_replace(v, d),
        }
    }
}
