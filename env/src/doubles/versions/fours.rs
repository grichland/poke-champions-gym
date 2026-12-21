//! Their four from six: the weight of each four a side may have brought, from a counts file of
//! brings and leads (`Brings`), narrowed by the members seen and the two leads.
//!
//! For a roster species x: `rate(x) = (brought + 1) / (roster + 2)`, 0.5 when the file lacks x;
//! `share(x) = min(1, (led + 1) / (led_roster * rate(x) + 2))`. The product rule weighs a four F by
//! the rates of its members times one minus the rates of the two left out; the pair rule multiplies
//! that by, for each pair inside F that the file holds, `(brought_both + 1) / (roster + 2) /
//! (rate_i * rate_j)` clipped to `PAIR_CLIP`. The lead factor of the leads {a, b} given F is
//! `share_a * share_b` over the sum of that product over the six pairs of F. All in f64, in
//! roster-index order.

use crate::teams::Json;
use cg_engine::sim::data::{to_id, SpeciesId, SPECIES};
use std::collections::HashMap;

/// The range a pair entry's factor is clipped to.
pub const PAIR_CLIP: (f64, f64) = (0.25, 4.0);

/// Largest count read exactly.
const MAX_COUNT: f64 = 9_007_199_254_740_992.0;

/// One species' counts: sides whose six held it, of those the ones that brought it; the same for
/// leading.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpeciesCounts {
    /// sides whose six held the species
    pub roster: u64,
    /// of those, sides that brought it
    pub brought: u64,
    /// sides whose six held it, counted for leading
    pub led_roster: u64,
    /// of those, sides that led with it
    pub led: u64,
}

/// One pair's counts: sides whose six held both, of those the ones that brought both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PairCounts {
    /// sides whose six held both
    pub roster: u64,
    /// of those, sides that brought both
    pub brought_both: u64,
}

/// A counts file of brings and leads (`format` 1, `per_species`, `per_pair`; `sides` is not read).
#[derive(Clone, Debug, Default)]
pub struct Brings {
    by: Vec<Option<SpeciesCounts>>,
    pairs: HashMap<(SpeciesId, SpeciesId), PairCounts>,
}

fn species_of(name: &str) -> Result<SpeciesId, String> {
    SpeciesId::from_id(&to_id(name)).ok_or_else(|| format!("brings: unknown species {:?}", name))
}

fn count(j: &Json, field: &str, at: &str) -> Result<u64, String> {
    match j.get(field) {
        Some(Json::Num(x)) if *x >= 0.0 && x.fract() == 0.0 && *x <= MAX_COUNT => Ok(*x as u64),
        _ => Err(format!("brings: {}: need a count {:?}", at, field)),
    }
}

fn ordered(a: SpeciesId, b: SpeciesId) -> (SpeciesId, SpeciesId) {
    if a <= b { (a, b) } else { (b, a) }
}

impl Brings {
    /// Reads the counts file's text. Species and pair keys are read as ids (letters and digits,
    /// lower case); a pair key `A|B` is an unordered pair.
    pub fn from_json(text: &str) -> Result<Brings, String> {
        let j = Json::parse(text)?;
        match j.get("format") {
            Some(Json::Num(x)) if *x == 1.0 => {}
            _ => return Err("brings: need \"format\": 1".into()),
        }
        let Some(Json::Obj(species)) = j.get("per_species") else { return Err("brings: need an object \"per_species\"".into()) };
        let Some(Json::Obj(pairs)) = j.get("per_pair") else { return Err("brings: need an object \"per_pair\"".into()) };
        let mut out = Brings { by: vec![None; SPECIES.len()], pairs: HashMap::new() };
        for (name, v) in species {
            let sp = species_of(name)?;
            let c = SpeciesCounts {
                roster: count(v, "roster", name)?,
                brought: count(v, "brought", name)?,
                led_roster: count(v, "led_roster", name)?,
                led: count(v, "led", name)?,
            };
            if c.brought > c.roster || c.led > c.led_roster {
                return Err(format!("brings: {}: a count above its roster count", name));
            }
            let slot = &mut out.by[sp.0 as usize];
            if slot.is_some() {
                return Err(format!("brings: species {:?} twice", name));
            }
            *slot = Some(c);
        }
        for (key, v) in pairs {
            let (a, b) = key.split_once('|').ok_or_else(|| format!("brings: pair {:?}: need A|B", key))?;
            let (a, b) = (species_of(a)?, species_of(b)?);
            if a == b {
                return Err(format!("brings: pair {:?}: one species twice", key));
            }
            let c = PairCounts { roster: count(v, "roster", key)?, brought_both: count(v, "brought_both", key)? };
            if c.brought_both > c.roster {
                return Err(format!("brings: {}: a count above its roster count", key));
            }
            if out.pairs.insert(ordered(a, b), c).is_some() {
                return Err(format!("brings: pair {:?} twice", key));
            }
        }
        Ok(out)
    }

    /// The counts of a species, if the file holds it.
    pub fn species(&self, sp: SpeciesId) -> Option<SpeciesCounts> {
        self.by.get(sp.0 as usize).copied().flatten()
    }

    /// The counts of an unordered pair, if the file holds it.
    pub fn pair(&self, a: SpeciesId, b: SpeciesId) -> Option<PairCounts> {
        self.pairs.get(&ordered(a, b)).copied()
    }
}

/// Four roster indices, ascending.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Four(pub [u8; 4]);

impl Four {
    /// The 15 fours of six, in lexicographic order of their index lists.
    pub fn all() -> Vec<Four> {
        let mut out = Vec::with_capacity(15);
        for a in 0..6u8 {
            for b in a + 1..6 {
                for c in b + 1..6 {
                    for d in c + 1..6 {
                        out.push(Four([a, b, c, d]));
                    }
                }
            }
        }
        out
    }

    /// Whether roster index `i` is in the four.
    pub fn contains(&self, i: u8) -> bool {
        self.0.contains(&i)
    }

    /// Bit i set for roster index i.
    pub fn mask(&self) -> u8 {
        self.0.iter().fold(0, |m, &i| m | 1 << i)
    }

    /// The six pairs inside the four (roster indices), in lexicographic order.
    pub fn pairs(&self) -> [(u8, u8); 6] {
        let f = self.0;
        [(f[0], f[1]), (f[0], f[2]), (f[0], f[3]), (f[1], f[2]), (f[1], f[3]), (f[2], f[3])]
    }
}

/// How a four is weighed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rule {
    /// the members' rates alone (see the module documentation)
    #[default]
    Product,
    /// the product rule times the pair factors the file holds
    Pair,
}

/// The options of the four weights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FourOpts {
    /// how each four is weighed
    pub four: Rule,
    /// Weigh each four by how likely the two shown leads are given it.
    pub lead: bool,
}

impl Default for FourOpts {
    fn default() -> FourOpts {
        FourOpts { four: Rule::Product, lead: true }
    }
}

/// The per-member rates and shares of one roster of six, and the clipped pair factors the file
/// holds.
#[derive(Clone, Debug)]
pub struct Fours {
    /// The roster's species by roster index.
    pub species: [SpeciesId; 6],
    /// Each member's bring rate, `rate(x)` of the module documentation.
    pub rate: [f64; 6],
    /// One minus the rate, from the counts.
    pub miss: [f64; 6],
    /// Each member's lead share, `share(x)` of the module documentation.
    pub share: [f64; 6],
    /// The clipped factor of each pair the file holds (both orders).
    pub pair: [[Option<f64>; 6]; 6],
}

impl Fours {
    /// Errors when two members are of one species. With no counts file every rate is 0.5 and every
    /// share 0.5.
    pub fn new(roster: &[SpeciesId; 6], brings: Option<&Brings>) -> Result<Fours, String> {
        for i in 0..6 {
            if roster[i + 1..].contains(&roster[i]) {
                return Err(format!("two members of one species ({}) on the roster", roster[i].id()));
            }
        }
        let mut f = Fours { species: *roster, rate: [0.5; 6], miss: [0.5; 6], share: [0.5; 6], pair: [[None; 6]; 6] };
        let Some(b) = brings else { return Ok(f) };
        for i in 0..6 {
            let c = b.species(roster[i]).unwrap_or_default();
            if b.species(roster[i]).is_some() {
                let d = c.roster as f64 + 2.0;
                f.rate[i] = (c.brought as f64 + 1.0) / d;
                f.miss[i] = ((c.roster - c.brought) as f64 + 1.0) / d;
            }
            f.share[i] = ((c.led as f64 + 1.0) / (c.led_roster as f64 * f.rate[i] + 2.0)).min(1.0);
        }
        for i in 0..6 {
            for j in i + 1..6 {
                if let Some(p) = b.pair(roster[i], roster[j]) {
                    let x = (p.brought_both as f64 + 1.0) / (p.roster as f64 + 2.0) / (f.rate[i] * f.rate[j]);
                    let x = x.clamp(PAIR_CLIP.0, PAIR_CLIP.1);
                    f.pair[i][j] = Some(x);
                    f.pair[j][i] = Some(x);
                }
            }
        }
        Ok(f)
    }

    /// The product rule's weight of a four, not normalised.
    pub fn product(&self, f: Four) -> f64 {
        let mut w = 1.0;
        for i in 0..6u8 {
            w *= if f.contains(i) { self.rate[i as usize] } else { self.miss[i as usize] };
        }
        w
    }

    /// The weight of a four under a rule, not normalised.
    pub fn weight(&self, f: Four, rule: Rule) -> f64 {
        let mut w = self.product(f);
        if rule == Rule::Pair {
            for (i, j) in f.pairs() {
                if let Some(x) = self.pair[i as usize][j as usize] {
                    w *= x;
                }
            }
        }
        w
    }

    /// The lead factor of the leads {a, b} given the four: their share product over the sum of the
    /// six pairs'.
    pub fn lead(&self, f: Four, a: u8, b: u8) -> f64 {
        let s = &self.share;
        let mut z = 0.0;
        for (i, j) in f.pairs() {
            z += s[i as usize] * s[j as usize];
        }
        s[a as usize] * s[b as usize] / z
    }

    /// The lead factor of each of the four's six pairs (`Four::pairs` order).
    pub fn leads_of(&self, f: Four) -> [f64; 6] {
        f.pairs().map(|(a, b)| self.lead(f, a, b))
    }

    /// The candidate fours (those holding every member seen and both leads) with their weights,
    /// which sum to one, in lexicographic order. Errors with fewer than two distinct leads or more
    /// than four members seen.
    pub fn candidates(&self, seen: &[u8], leads: &[u8], opts: &FourOpts) -> Result<Vec<(Four, f64)>, String> {
        if let Some(&i) = seen.iter().chain(leads).find(|&&i| i >= 6) {
            return Err(format!("roster index {} out of range", i));
        }
        let (a, b) = match leads {
            [a, b] if a != b => (*a, *b),
            _ => return Err("the two leads are not shown".into()),
        };
        let e = seen.iter().chain(leads).fold(0u8, |m, &i| m | 1 << i);
        if e.count_ones() > 4 {
            return Err("more than four members seen".into());
        }
        let mut out: Vec<(Four, f64)> = Vec::new();
        for f in Four::all() {
            if f.mask() & e != e {
                continue;
            }
            let mut w = self.weight(f, opts.four);
            if opts.lead {
                w *= self.lead(f, a, b);
            }
            out.push((f, w));
        }
        let total: f64 = out.iter().map(|x| x.1).sum();
        let n = out.len() as f64;
        for x in &mut out {
            x.1 = if total > 0.0 && total.is_finite() { x.1 / total } else { 1.0 / n };
        }
        Ok(out)
    }

    /// `Fours::new` then `candidates`.
    pub fn of(roster: &[SpeciesId; 6], seen: &[u8], leads: &[u8], brings: Option<&Brings>, opts: &FourOpts) -> Result<Vec<(Four, f64)>, String> {
        Fours::new(roster, brings)?.candidates(seen, leads, opts)
    }
}
