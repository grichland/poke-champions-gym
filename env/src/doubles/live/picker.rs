//! The session's preview pickers: `random` (a seeded draw of four) and the environment's built-in
//! doubles players (`tower`, `max_damage`), asked on the preview view CG builds from `battle_start`
//! (our six sets, their six species with neutral stats). Whatever a picker gives, the session
//! answers the leads in roster order, then the other two in roster order.

use super::message::{Gender, Set};
use crate::teams::mix;
use cg_engine::sim::data::{abilities, nature_from_id, AbilityId, ItemId, MoveId, SpeciesId};
use cg_engine::sim::MonSpec;
use players::doubles::layout::{preview_picks, DKind, N_ACTIONS, N_PREVIEW};
use players::doubles::view::{DView, ROSTER};
use players::doubles::{by_name, Decision};
use players::Rng;

/// The picker names the session answers itself; any other name is the caller's (`Step::AskPicks`).
pub const PICKERS: [&str; 3] = ["random", "tower", "max_damage"];

/// A picker the session answers itself.
pub fn is_builtin(name: &str) -> bool {
    PICKERS.contains(&name)
}

/// Four distinct roster indices drawn from `seed`, in the order drawn.
pub fn random_picks(seed: u64) -> [u8; 4] {
    let mut rng = Rng::new(seed);
    let mut r: [u8; 6] = [0, 1, 2, 3, 4, 5];
    for k in 0..4 {
        let j = k + rng.below(6 - k);
        r.swap(k, j);
    }
    [r[0], r[1], r[2], r[3]]
}

/// A contract set as the engine reads it: stat points as the engine's points, a nature absent as
/// neutral, a gender absent as male where the species can be either (preview pickers do not read
/// it).
pub fn spec_of(s: &Set) -> Result<MonSpec, String> {
    let species = SpeciesId::from_id(&s.species).ok_or("species")?;
    let item = match s.item.as_deref() {
        None | Some("") => ItemId::NONE,
        Some(i) => ItemId::from_id(i).ok_or("item")?,
    };
    let ability = AbilityId::from_id(&s.ability).ok_or("ability")?;
    let mut moves = [MoveId::NONE; 4];
    let mut n = 0;
    for m in s.moves.iter().take(4) {
        moves[n] = MoveId::from_id(m).ok_or("moves")?;
        n += 1;
    }
    let nature = nature_from_id(s.nature.as_deref().unwrap_or("serious")).ok_or("nature")?;
    let mut evs = [0u8; 6];
    for (e, p) in evs.iter_mut().zip(s.points.unwrap_or([0; 6])) {
        *e = p.clamp(0, 255) as u8;
    }
    let gender = match (species.data().gender, s.gender) {
        ("M", _) => 1,
        ("F", _) => 2,
        ("N", _) => 0,
        (_, Some(Gender::F)) => 2,
        _ => 1,
    };
    Ok(MonSpec { species, ability, item, moves, nmoves: n as u8, nature, evs, gender })
}

/// The preview view of `seat`: our six from their sets, their six species as shown.
pub fn preview_view(seat: u8, own: &[Set], opp: &[Option<String>]) -> Result<DView, String> {
    if own.len() != ROSTER || opp.len() != ROSTER {
        return Err("six a side".into());
    }
    let mut o = [MonSpec::default(); ROSTER];
    let mut t = [MonSpec::default(); ROSTER];
    for k in 0..ROSTER {
        o[k] = spec_of(&own[k])?;
        let sp = opp[k].as_deref().and_then(SpeciesId::from_id).ok_or("opp_preview")?;
        t[k] = MonSpec { species: sp, ability: abilities::NOABILITY, ..MonSpec::default() };
    }
    Ok(DView::preview(seat.min(1), &o, &t))
}

/// The four a built-in doubles player picks for `seat` on its preview view, its source seeded as
/// the environment seeds a seat's picker (`mix(episode_seed, 2 + seat)`, as `seat_picks`). None for
/// a name that is not a built-in doubles player.
pub fn builtin_picks(name: &str, view: &DView, episode_seed: u64) -> Option<[u8; 4]> {
    let mut p = by_name(name)?;
    let all = [true; N_ACTIONS];
    let mut rng = Rng::new(mix(episode_seed, 2 + view.seat as u64));
    let d = Decision { kind: DKind::Preview, pos: 0, mask: &all, partner: None, forced: false };
    let a = p.choose(view, &d, &mut rng);
    let a = if (a as usize) < N_PREVIEW { a } else { 0 };
    preview_picks(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_picks_are_four_distinct() {
        for s in 0..200 {
            let p = random_picks(s);
            assert!(p.iter().all(|&x| x < 6));
            assert!((0..4).all(|i| !p[..i].contains(&p[i])), "{:?}", p);
        }
    }

    #[test]
    fn only_the_three_names_are_built_in() {
        assert!(is_builtin("tower") && is_builtin("max_damage") && is_builtin("random"));
        assert!(!is_builtin("mypkg:Picker") && !is_builtin(""));
    }
}
