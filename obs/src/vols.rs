//! The 63 volatile bits of feature F3-5 (`obs/features_proposed.csv`), each matched against what the
//! `Battle` holds for an active Pokémon. The list is a conventional 87-bit volatile list with the 24
//! bits removed that nothing legal in Regulation M-D can set; the remaining bits keep their relative
//! order.
//!
//! Removed bits (every move, ability and item that sets them is outside
//! `data/rulesets/regmd-singles.json`, or no legal species has the ability):
//! - moves not legal: nightmare, laserfocus, telekinesis, embargo, tarshot, clamp, defensecurl, silktrap,
//!   burningbulwark, obstruct, magiccoat
//! - abilities no legal species has (none can be copied in, the abilities cannot be traded or given):
//!   protosynthesis and its five stat bits (Booster Energy needs the ability), quarkdrive and its five stat
//!   bits, iceface (no legal species has Ice Face)
//!
//! `illusion` is set only on our own rows: the `Battle` knows our Illusion user is disguised
//! (`Active::illusion`); an opposing disguise is not known until it ends.

use battle::{Active, Battle, Lock, VolDetail, Who};
use cg_engine::sim::data::*;

/// How a bit is read from the Battle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// A volatile of this condition id.
    Cond(&'static str),
    /// A volatile of this condition id with this number as its detail (no detail counts as `default`).
    Count(&'static str, i16, i16),
    /// A partial trap by this move.
    Trap(&'static str),
    /// A locked move other than Uproar.
    Locked,
    /// Uproar, as a volatile or a lock
    Uproar,
    /// A `types` row changed its types.
    TypeChange,
    /// A `types` row added a third type (Forest's Curse, Trick-or-Treat).
    TypeAdd,
    /// Its current form is this species.
    Form(&'static str),
    /// Our own Illusion user is disguised (the opponent's is shown as the one it imitates until the
    /// `-end illusion` row, which ends the disguise).
    Illusion,
    /// Slow Start's halving is on: its ability is Slow Start and its five turns have not run out
    /// (`players::view::slow_start`; the Battle keeps no volatile for it)
    SlowStart,
}

/// Number of volatile bits.
pub const N_VOLS: usize = 63;

/// The bits in writing order: (name, how the bit is read).
pub static VOLS: [(&str, Rule); N_VOLS] = LIST;

const LIST: [(&str, Rule); N_VOLS] = [
    ("confusion", Rule::Cond("confusion")),
    ("encore", Rule::Cond("encore")),
    ("taunt", Rule::Cond("taunt")),
    ("torment", Rule::Cond("torment")),
    ("disable", Rule::Cond("disable")),
    ("substitute", Rule::Cond("substitute")),
    ("leechseed", Rule::Cond("leechseed")),
    ("yawn", Rule::Cond("yawn")),
    ("perish0", Rule::Count("perishsong", 0, 3)),
    ("perish1", Rule::Count("perishsong", 1, 3)),
    ("perish2", Rule::Count("perishsong", 2, 3)),
    ("perish3", Rule::Count("perishsong", 3, 3)),
    ("attract", Rule::Cond("attract")),
    ("curse", Rule::Cond("curse")),
    ("destinybond", Rule::Cond("destinybond")),
    ("protect", Rule::Cond("protect")),
    ("endure", Rule::Cond("endure")),
    ("flinch", Rule::Cond("flinch")),
    ("focusenergy", Rule::Cond("focusenergy")),
    ("charge", Rule::Cond("charge")),
    ("magnetrise", Rule::Cond("magnetrise")),
    ("smackdown", Rule::Cond("smackdown")),
    ("ingrain", Rule::Cond("ingrain")),
    ("aquaring", Rule::Cond("aquaring")),
    ("healblock", Rule::Cond("healblock")),
    ("gastroacid", Rule::Cond("gastroacid")),
    ("throatchop", Rule::Cond("throatchop")),
    ("saltcure", Rule::Cond("saltcure")),
    ("syrupbomb", Rule::Cond("syrupbomb")),
    ("octolock", Rule::Cond("octolock")),
    ("noretreat", Rule::Cond("noretreat")),
    ("trapped", Rule::Cond("trapped")),
    ("partiallytrapped", Rule::Cond("partiallytrapped")),
    ("bind", Rule::Trap("bind")),
    ("wrap", Rule::Trap("wrap")),
    ("firespin", Rule::Trap("firespin")),
    ("whirlpool", Rule::Trap("whirlpool")),
    ("sandtomb", Rule::Trap("sandtomb")),
    ("infestation", Rule::Trap("infestation")),
    ("magmastorm", Rule::Trap("magmastorm")),
    ("snaptrap", Rule::Trap("snaptrap")),
    ("thundercage", Rule::Trap("thundercage")),
    ("lockedmove", Rule::Locked),
    ("uproar", Rule::Uproar),
    ("stockpile1", Rule::Count("stockpile", 1, 1)),
    ("stockpile2", Rule::Count("stockpile", 2, 1)),
    ("stockpile3", Rule::Count("stockpile", 3, 1)),
    ("minimize", Rule::Cond("minimize")),
    ("roost", Rule::Cond("roost")),
    ("powertrick", Rule::Cond("powertrick")),
    ("typechange", Rule::TypeChange),
    ("typeadd", Rule::TypeAdd),
    ("disguise", Rule::Form("mimikyubusted")),
    ("flashfire", Rule::Cond("flashfire")),
    ("slowstart", Rule::SlowStart),
    ("illusion", Rule::Illusion),
    ("kingsshield", Rule::Cond("kingsshield")),
    ("spikyshield", Rule::Cond("spikyshield")),
    ("banefulbunker", Rule::Cond("banefulbunker")),
    ("glaiverush", Rule::Cond("glaiverush")),
    ("followme", Rule::Cond("followme")),
    ("ragepowder", Rule::Cond("ragepowder")),
    ("imprison", Rule::Cond("imprison")),
];

const fn bit_of(name: &str) -> usize {
    let mut i = 0;
    while i < N_VOLS {
        if str_eq(LIST[i].0, name) {
            return i;
        }
        i += 1;
    }
    panic!("no such volatile bit");
}

const fn str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

const PERISH0: usize = bit_of("perish0");
const STOCKPILE1: usize = bit_of("stockpile1");
const LOCKED: usize = bit_of("lockedmove");
const UPROAR: usize = bit_of("uproar");
const TYPECHANGE: usize = bit_of("typechange");
const TYPEADD: usize = bit_of("typeadd");
const DISGUISE: usize = bit_of("disguise");
const ILLUSION: usize = bit_of("illusion");
const SLOWSTART: usize = bit_of("slowstart");

/// Lookup tables built once from `VOLS`: `by_cond` maps a condition id of the engine's condition
/// table to its bit (`u8::MAX`: none) for the plain `Cond` rules.
struct Index {
    by_cond: [u8; CONDITIONS.len()],
    perish: Cond,
    stockpile: Cond,
    trap: Cond,
    /// (move, bit) for the partial-trap rules
    traps: [(MoveId, u8); 9],
    mimikyu: Option<SpeciesId>,
}

fn index() -> &'static Index {
    static I: std::sync::OnceLock<Index> = std::sync::OnceLock::new();
    I.get_or_init(|| {
        let mut x = Index {
            by_cond: [u8::MAX; CONDITIONS.len()],
            perish: Cond::from_id("perishsong").unwrap_or_default(),
            stockpile: Cond::from_id("stockpile").unwrap_or_default(),
            trap: Cond::from_id("partiallytrapped").unwrap_or_default(),
            traps: [(MoveId::NONE, 0); 9],
            mimikyu: SpeciesId::from_id("mimikyubusted"),
        };
        let mut t = 0;
        for (i, (_, r)) in VOLS.iter().enumerate() {
            match r {
                Rule::Cond(id) => {
                    if let Some(c) = Cond::from_id(id) {
                        x.by_cond[c.0 as usize] = i as u8;
                    }
                }
                Rule::Trap(id) => {
                    if let Some(m) = MoveId::from_id(id) {
                        x.traps[t] = (m, i as u8);
                        t += 1;
                    }
                }
                _ => {}
            }
        }
        x
    })
}

/// Sets the volatile bits of an active Pokémon into `out` (`N_VOLS` floats, already zero).
pub fn write(b: &Battle, w: Who, a: &Active, out: &mut [f32]) {
    let ix = index();
    for v in a.vols.iter().flatten() {
        let c = v.cond;
        let k = ix.by_cond[c.0 as usize];
        if k != u8::MAX {
            out[k as usize] = 1.0;
        }
        if c == ix.perish {
            let n = match v.detail {
                VolDetail::Num(n) => n.clamp(0, 3),
                _ => 3,
            };
            out[PERISH0 + n as usize] = 1.0;
        } else if c == ix.stockpile {
            let n = match v.detail {
                VolDetail::Num(n) => n.clamp(1, 3),
                _ => 1,
            };
            out[STOCKPILE1 + n as usize - 1] = 1.0;
        } else if c == ix.trap {
            if let VolDetail::Move(m) = v.detail {
                if let Some(&(_, k)) = ix.traps.iter().find(|(x, _)| *x == m && !x.is_none()) {
                    out[k as usize] = 1.0;
                }
            }
        } else if c.id() == "uproar" {
            out[UPROAR] = 1.0;
        } else if c.id() == "lockedmove" {
            out[LOCKED] = 1.0;
        }
    }
    if let Lock::Locked { mv, .. } = a.lock {
        out[if mv.id() == "uproar" { UPROAR } else { LOCKED }] = 1.0;
    }
    if a.types.is_some() {
        out[TYPECHANGE] = 1.0;
    }
    if a.added_type.is_some() {
        out[TYPEADD] = 1.0;
    }
    let form = b.mon(w).form;
    if form.is_some() && form == ix.mimikyu {
        out[DISGUISE] = 1.0;
    }
    if a.illusion && w.side == battle::Side::Own {
        out[ILLUSION] = 1.0;
    }
    if players::view::slow_start(b, w) {
        out[SLOWSTART] = 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_bits_match_names() {
        assert_eq!((PERISH0, LOCKED, UPROAR, STOCKPILE1), (8, 42, 43, 44));
        assert_eq!((TYPECHANGE, TYPEADD, DISGUISE, SLOWSTART, ILLUSION), (50, 51, 52, 54, 55));
        assert_eq!((bit_of("magmastorm"), bit_of("thundercage"), bit_of("imprison")), (39, 41, 62));
        let mut seen = std::collections::HashSet::new();
        assert!(VOLS.iter().all(|(n, _)| seen.insert(*n)));
    }

    #[test]
    fn every_named_condition_and_move_exists() {
        for (n, r) in VOLS.iter() {
            match r {
                Rule::Cond(id) | Rule::Count(id, ..) => assert!(Cond::from_id(id).is_some(), "{} {}", n, id),
                Rule::Trap(id) => assert!(MoveId::from_id(id).is_some(), "{} {}", n, id),
                Rule::Form(id) => assert!(SpeciesId::from_id(id).is_some(), "{} {}", n, id),
                _ => {}
            }
        }
    }
}
