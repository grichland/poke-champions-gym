//! The builder for a game whose one side is guessed, and the record-level checks of a guess.
//!
//! A `Guess` is all six builds of a side, by roster index. `build_sheets` hands the builder the two sheets as
//! slices (the full sheet, or the guess's builds) and calls `build` unchanged; with a guess the builder holds no
//! sheet of that side but the guess. `check_guess` says where a guess contradicts what the record showed; it
//! never repairs or draws anything. Legality (moves a species learns, items it may hold, stat points) is not
//! checked here.

use crate::build::{build, Built};
use crate::follow::{self, species_named, DBattle, Decision};
use crate::reveal::{excluded, items_free, mega_stone_of, shown_item, Miss};
use crate::write::details_name;
use cg_engine::sim::data::Overrides;
use cg_engine::sim::MonSpec;

/// The guessed side's check on games whose true sheets are known.
pub mod check;

/// One guessed version of a side as the builder takes it: all six builds, by roster index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guess {
    pub builds: [MonSpec; 6],
}

/// A side's sheet: the full true sheet, or a guess.
#[derive(Clone, Copy, Debug)]
pub enum Sheet<'a> {
    Full(&'a [MonSpec; 6]),
    Guess(&'a Guess),
}

impl<'a> Sheet<'a> {
    /// The six builds the builder is given.
    pub fn builds(&self) -> &'a [MonSpec; 6] {
        match *self {
            Sheet::Full(s) => s,
            Sheet::Guess(g) => &g.builds,
        }
    }
}

/// A field of a guessed build that contradicts the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Species,
    Moves,
    Item,
    Ability,
    Gender,
    MegaStone,
}

impl Field {
    /// Every field, in report order.
    pub const ALL: [Field; 6] = [Field::Species, Field::Moves, Field::Item, Field::Ability, Field::Gender, Field::MegaStone];

    /// The field's name as printed.
    pub fn name(self) -> &'static str {
        match self {
            Field::Species => "species",
            Field::Moves => "moves",
            Field::Item => "item",
            Field::Ability => "ability",
            Field::Gender => "gender",
            Field::MegaStone => "mega stone",
        }
    }
}

/// One rejected field of one roster member of the guessed side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rejected {
    pub roster: u8,
    pub field: Field,
    pub reason: &'static str,
}

/// What `build_sheets` found of the guesses it was given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub rejected: Vec<Rejected>,
}

/// The record-level checks of the guess `g` for side `side`, every member and every field (no repair).
/// `free`: items may have changed hands, so a guessed item that differs from the item shown is not rejected.
pub fn check_guess(rec: &DBattle, side: usize, g: &Guess, free: bool) -> Vec<Rejected> {
    let mut out = Vec::new();
    let mons = rec.sides.get(side).map_or(&[][..], |s| &s.mons[..]);
    for (r, b) in g.builds.iter().enumerate() {
        let mut no = |field: Field, reason: &'static str| out.push(Rejected { roster: r as u8, field, reason });
        let Some(m) = mons.get(r) else {
            no(Field::Species, "no roster member at this index");
            continue;
        };
        // the preview line shows some forms as their base species
        if b.species != m.species && species_named(details_name(b.species)) != Some(m.species) {
            no(Field::Species, "not the roster's species");
        }
        if b.nmoves == 0 || b.nmoves > 4 {
            no(Field::Moves, "no moves or more than four");
        } else if excluded(m, b, true) == Some(Miss::Move) {
            no(Field::Moves, "a move shown is not among its moves");
        }
        let stone = mega_stone_of(m);
        if stone.map_or(false, |s| s != b.item) {
            no(Field::MegaStone, "not the stone of the Mega form shown");
        }
        // the stone of a Mega form is the item shown, whatever `free` says
        if stone.is_none() && !free && shown_item(m).map_or(false, |i| i != b.item) {
            no(Field::Item, "not the item shown");
        }
        if m.shown.ability.map_or(false, |a| a != b.ability) {
            no(Field::Ability, "not the base ability shown");
        }
        if m.shown.gender.map_or(false, |x| x != b.gender) {
            no(Field::Gender, "not the gender shown");
        }
    }
    out
}

/// Each guessed side's rejections, with the side: `free` is read from the record and the other side's sheet
/// and four, as the seat of the other side sees it.
fn rejections(rec: &DBattle, sheets: &[Sheet; 2], picks: &follow::Picks) -> Vec<(usize, Rejected)> {
    let mut out = Vec::new();
    for side in 0..2 {
        if let Sheet::Guess(g) = sheets[side] {
            let own = 1 - side;
            let free = items_free(rec, sheets[own].builds(), picks[own], own);
            out.extend(check_guess(rec, side, g, free).into_iter().map(|x| (side, x)));
        }
    }
    out
}

/// The builder for a game whose one side (or both) is guessed. `Sheet::Full` on both sides is `build`
/// unchanged. A guess that `check_guess` rejects gives `Err("guess: ...")` and no State: `build_sheets_listed`
/// builds anyway and returns the list in the `Report`.
pub fn build_sheets(rec: &DBattle, sheets: [Sheet; 2], picks: &follow::Picks, dec: &Decision, ov: &Overrides) -> Result<(Built, Report), String> {
    let found = rejections(rec, &sheets, picks);
    if let Some((side, x)) = found.first() {
        return Err(format!("guess: p{} member {} {}: {} ({} rejected in all)", side + 1, x.roster, x.field.name(), x.reason, found.len()));
    }
    let built = build(rec, [&sheets[0].builds()[..], &sheets[1].builds()[..]], picks, dec, ov)?;
    Ok((built, Report::default()))
}

/// `build_sheets` for a caller that asks for the list: the State is built whatever the guess, and every
/// rejected field is in the `Report`. Nothing is repaired, so with a non-empty list the State may contradict the
/// record: it holds the guess's base ability where another was shown, and the guess's item where the record
/// named one only by a cause tag. Such a State is for a check that reads the list, never for play.
pub fn build_sheets_listed(rec: &DBattle, sheets: [Sheet; 2], picks: &follow::Picks, dec: &Decision, ov: &Overrides) -> Result<(Built, Report), String> {
    let rejected = rejections(rec, &sheets, picks).into_iter().map(|x| x.1).collect();
    let built = build(rec, [&sheets[0].builds()[..], &sheets[1].builds()[..]], picks, dec, ov)?;
    Ok((built, Report { rejected }))
}
