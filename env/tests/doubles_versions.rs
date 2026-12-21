//! Their four from six (`env::doubles::versions::fours`): the counts file reader, the product and pair rules
//! and the lead factor on hand-computed rosters, the pair clip at both ends, the 15 fours, narrowing to 6, 3 and
//! 1 candidates, ties, the errors, a species the file lacks, no counts file, even weights when the total is not
//! positive and finite; and agreement with the exact
//! fractions `tools/showdown/check_fours.py` writes (relative 1e-12), on a committed made-up fixture and, in an
//! ignored test, on any counts and reference file named by `FOURS_BRINGS` and `FOURS_REFERENCE`.
//!
//! The fixture is `tests/data/doubles_fours_brings.json` (made-up counts), `doubles_fours_teams.json` and
//! `doubles_fours_reference.jsonl`, written by `check_fours.py` from those two and a made-up set that
//! `tools/showdown/tests/test_check_fours.py` builds (that test fails when the reference is not current).

use cg_engine::sim::data::{to_id, SpeciesId};
use env::doubles::versions::fours::{Brings, Four, FourOpts, Fours, Rule, PAIR_CLIP};
use env::teams::Json;
use std::collections::BTreeMap;

const REL: f64 = 1e-12;

fn data(name: &str) -> String {
    let p = format!("{}/tests/data/{}", env!("CARGO_MANIFEST_DIR"), name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {}", p, e))
}

fn brings() -> Brings {
    Brings::from_json(&data("doubles_fours_brings.json")).expect("the made-up counts file")
}

fn sp(name: &str) -> SpeciesId {
    SpeciesId::from_id(&to_id(name)).unwrap_or_else(|| panic!("species {}", name))
}

fn roster(names: [&str; 6]) -> [SpeciesId; 6] {
    names.map(sp)
}

/// Rates 7/10, 3/10, 1/12, 1/2 (zero counts), 5/6, 1/2 (not in the file); shares 5/9, 2/5, 1 (capped), 1/2,
/// 12/17, 1/2.
fn first() -> [SpeciesId; 6] {
    roster(["Abomasnow", "Absol", "Aegislash", "Aerodactyl", "Altaria", "Annihilape"])
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= REL * b.abs()
}

fn assert_close(got: &[f64], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{:?} against {:?}", got, want);
    for (g, w) in got.iter().zip(want) {
        assert!(close(*g, *w), "{:?} against {:?}", got, want);
    }
}

fn opts(four: Rule, lead: bool) -> FourOpts {
    FourOpts { four, lead }
}

fn weights(v: &[(Four, f64)]) -> Vec<f64> {
    v.iter().map(|x| x.1).collect()
}

fn fours(v: &[(Four, f64)]) -> Vec<[u8; 4]> {
    v.iter().map(|x| x.0 .0).collect()
}

// ---------------------------------------------------------------------------------------------- by hand

#[test]
fn rates_shares_product_pair_and_lead_by_hand() {
    let b = brings();
    let f = Fours::new(&first(), Some(&b)).unwrap();
    assert_close(&f.rate, &[0.7, 0.3, 1.0 / 12.0, 0.5, 5.0 / 6.0, 0.5]);
    assert_close(&f.miss, &[0.3, 0.7, 11.0 / 12.0, 0.5, 1.0 / 6.0, 0.5]);
    assert_close(&f.share, &[5.0 / 9.0, 0.4, 1.0, 0.5, 12.0 / 17.0, 0.5]);
    let f0 = Four([0, 1, 2, 3]);
    // 7/10 * 3/10 * 1/12 * 1/2 * (1 - 5/6) * (1 - 1/2)
    assert_close(&[f.product(f0)], &[7.0 / 9600.0]);
    assert_eq!(f.weight(f0, Rule::Product), f.product(f0));
    // times 10/21 (Abomasnow and Absol) and 4 (Abomasnow and Aegislash, clipped)
    assert_close(&[f.weight(f0, Rule::Pair)], &[1.0 / 720.0]);
    // share pairs 2/9, 5/9, 5/18, 2/5, 1/5, 1/2: sum 97/45
    assert_close(&f.leads_of(f0), &[10.0 / 97.0, 25.0 / 97.0, 25.0 / 194.0, 18.0 / 97.0, 9.0 / 97.0, 45.0 / 194.0]);
    assert_eq!(f.lead(f0, 0, 1), f.leads_of(f0)[0]);
}

#[test]
fn the_pair_clip_at_both_ends() {
    let f = Fours::new(&first(), Some(&brings())).unwrap();
    // (1/10) / (21/100): inside the clip
    assert_close(&[f.pair[0][1].unwrap()], &[10.0 / 21.0]);
    // (7/10) / (7/120) = 12: the upper end
    assert_eq!(f.pair[0][2], Some(PAIR_CLIP.1));
    assert_eq!(f.pair[2][0], Some(4.0));
    // (1/100) / (7/12) = 12/700: the lower end
    assert_eq!(f.pair[0][4], Some(PAIR_CLIP.0));
    assert_eq!(PAIR_CLIP, (0.25, 4.0));
    // pairs the file lacks contribute nothing
    assert_eq!(f.pair[0][3], None);
    assert_eq!(f.pair[1][2], None);
    let only = Four([1, 2, 3, 5]);
    assert_eq!(f.weight(only, Rule::Pair), f.product(only));
}

#[test]
fn fifteen_fours() {
    let all = Four::all();
    assert_eq!(all.len(), 15);
    assert!(all.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(all[0], Four([0, 1, 2, 3]));
    assert_eq!(all[14], Four([2, 3, 4, 5]));
    assert!(all.iter().all(|f| f.mask().count_ones() == 4));
    assert_eq!(all[0].pairs(), [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]);
    let f = Fours::new(&first(), Some(&brings())).unwrap();
    let w: Vec<f64> = all.iter().map(|&x| f.product(x)).collect();
    let total: f64 = w.iter().sum();
    // the 15 products sum to 2207/9600, so the first four's share is 7/2207
    assert!(close(total, 2207.0 / 9600.0), "{}", total);
    assert!(close(w[0] / total, 7.0 / 2207.0));
    let n = Fours::new(&first(), None).unwrap();
    assert!(all.iter().all(|&x| n.product(x) == 1.0 / 64.0));
    // with nothing seen the call is refused: a game shows its two leads before any decision
    assert!(Fours::of(&first(), &[], &[], Some(&brings()), &FourOpts::default()).is_err());
}

#[test]
fn six_fours_from_the_two_leads() {
    let b = brings();
    let v = Fours::of(&first(), &[0, 1], &[0, 1], Some(&b), &opts(Rule::Product, false)).unwrap();
    assert_eq!(fours(&v), vec![[0, 1, 2, 3], [0, 1, 2, 4], [0, 1, 2, 5], [0, 1, 3, 4], [0, 1, 3, 5], [0, 1, 4, 5]]);
    // the other four's rate over miss: 1/11, 1, 5, 1
    assert_close(&weights(&v), &[1.0, 5.0, 1.0, 55.0, 11.0, 55.0].map(|x| x / 128.0));
    let lead = Fours::of(&first(), &[0, 1], &[0, 1], Some(&b), &FourOpts::default()).unwrap();
    assert_eq!(fours(&lead), fours(&v));
    let s: f64 = weights(&lead).iter().sum();
    assert!((s - 1.0).abs() <= 1e-12);
    // the leads are members seen whether or not they are listed as seen
    assert_eq!(Fours::of(&first(), &[], &[1, 0], Some(&b), &FourOpts::default()).unwrap(), lead);
}

#[test]
fn three_and_one_candidates() {
    let b = brings();
    let v = Fours::of(&first(), &[0, 1, 2], &[0, 1], Some(&b), &FourOpts::default()).unwrap();
    assert_eq!(fours(&v), vec![[0, 1, 2, 3], [0, 1, 2, 4], [0, 1, 2, 5]]);
    // product 1 : 5 : 1, lead factors (2/9) / Z with Z = 97/45, 1957/765, 97/45
    assert_close(&weights(&v), &[1957.0 / 12159.0, 8245.0 / 12159.0, 1957.0 / 12159.0]);
    let one = Fours::of(&first(), &[3, 2, 1, 0], &[0, 1], Some(&b), &opts(Rule::Pair, true)).unwrap();
    assert_eq!(one, vec![(Four([0, 1, 2, 3]), 1.0)]);
    let three = Fours::of(&first(), &[5], &[2, 4], Some(&b), &opts(Rule::Pair, false)).unwrap();
    assert_eq!(fours(&three), vec![[0, 2, 4, 5], [1, 2, 4, 5], [2, 3, 4, 5]]);
}

#[test]
fn ties_keep_the_lexicographic_order() {
    let b = brings();
    // Aerodactyl (zero counts) and Annihilape (not in the file) weigh the same
    let v = Fours::of(&first(), &[0, 1], &[0, 1], Some(&b), &FourOpts::default()).unwrap();
    assert_eq!(v[0].1.to_bits(), v[2].1.to_bits());
    let v = Fours::of(&first(), &[0, 1], &[0, 1], Some(&b), &opts(Rule::Product, false)).unwrap();
    assert_eq!(v[3].1.to_bits(), v[5].1.to_bits());
    // six species the file lacks: every four ties, in order
    let none = roster(["Blaziken", "Beedrill", "Camerupt", "Chandelure", "Cinderace", "Clefable"]);
    let v = Fours::of(&none, &[4, 5], &[5, 4], Some(&b), &FourOpts::default()).unwrap();
    assert_eq!(fours(&v), vec![[0, 1, 4, 5], [0, 2, 4, 5], [0, 3, 4, 5], [1, 2, 4, 5], [1, 3, 4, 5], [2, 3, 4, 5]]);
    assert!(v.iter().all(|x| x.1.to_bits() == v[0].1.to_bits()));
    assert_close(&[v[0].1], &[1.0 / 6.0]);
}

#[test]
fn the_errors() {
    let b = brings();
    let o = FourOpts::default();
    for leads in [&[][..], &[0], &[1, 1], &[0, 1, 2]] {
        let e = Fours::of(&first(), &[0, 1], leads, Some(&b), &o).unwrap_err();
        assert!(e.contains("two leads"), "{}", e);
    }
    let e = Fours::of(&first(), &[0, 1, 2, 3, 4], &[0, 1], Some(&b), &o).unwrap_err();
    assert!(e.contains("more than four"), "{}", e);
    let e = Fours::of(&first(), &[0, 2, 3], &[4, 5], Some(&b), &o).unwrap_err();
    assert!(e.contains("more than four"), "{}", e);
    assert!(Fours::of(&first(), &[6], &[0, 1], Some(&b), &o).is_err());
    let twice = roster(["Absol", "Azumarill", "Absol", "Altaria", "Blastoise", "Aegislash"]);
    for brings in [Some(&b), None] {
        let e = Fours::of(&twice, &[1, 3], &[1, 3], brings, &o).unwrap_err();
        assert!(e.contains("two members of one species"), "{}", e);
        assert!(Fours::new(&twice, brings).is_err());
    }
}

#[test]
fn a_species_the_file_lacks() {
    let f = Fours::new(&first(), Some(&brings())).unwrap();
    assert!(brings().species(sp("Annihilape")).is_none());
    assert_eq!((f.rate[5], f.miss[5], f.share[5]), (0.5, 0.5, 0.5));
    assert!((0..6).all(|i| f.pair[5][i].is_none()));
    // its lead weights within a four of absent species are equal
    let none = roster(["Blaziken", "Beedrill", "Camerupt", "Chandelure", "Cinderace", "Annihilape"]);
    let g = Fours::new(&none, Some(&brings())).unwrap();
    let l = g.leads_of(Four([1, 2, 4, 5]));
    assert!(l.iter().all(|x| x.to_bits() == l[0].to_bits()));
    assert_close(&[l[0]], &[1.0 / 6.0]);
}

#[test]
fn no_counts_file() {
    let f = Fours::new(&first(), None).unwrap();
    assert_eq!((f.rate, f.share), ([0.5; 6], [0.5; 6]));
    assert!(f.pair.iter().flatten().all(|x| x.is_none()));
    for o in [FourOpts::default(), opts(Rule::Pair, true), opts(Rule::Product, false)] {
        let v = Fours::of(&first(), &[2, 5], &[5, 2], None, &o).unwrap();
        assert_eq!(v.len(), 6);
        assert!(v.iter().all(|x| x.1.to_bits() == v[0].1.to_bits()));
        assert_close(&[v[0].1], &[1.0 / 6.0]);
    }
}

#[test]
fn the_options() {
    assert_eq!(FourOpts::default(), FourOpts { four: Rule::Product, lead: true });
    let b = brings();
    let p = Fours::of(&first(), &[0, 1], &[0, 1], Some(&b), &opts(Rule::Product, true)).unwrap();
    let q = Fours::of(&first(), &[0, 1], &[0, 1], Some(&b), &opts(Rule::Pair, true)).unwrap();
    assert_eq!(fours(&p), fours(&q));
    assert_ne!(weights(&p), weights(&q));
}

/// Every candidate weighs exactly 1/n, in order.
fn assert_even(v: &[(Four, f64)], n: usize) {
    assert_eq!(v.len(), n, "{:?}", v);
    assert!(v.iter().all(|x| x.1 == 1.0 / n as f64), "{:?}", v);
    assert!(v.windows(2).all(|p| p[0].0 < p[1].0), "{:?}", v);
}

#[test]
fn a_total_not_positive_and_finite_weighs_all_even() {
    // Counts of any size keep the total positive and finite, so these set the rates and shares by hand.
    let base = Fours::new(&first(), Some(&brings())).unwrap();
    let all = [FourOpts::default(), opts(Rule::Pair, true), opts(Rule::Product, false), opts(Rule::Pair, false)];
    let check = |f: &Fours, os: &[FourOpts]| {
        for o in os {
            assert_even(&f.candidates(&[0, 1], &[0, 1], o).unwrap(), 6);
            assert_even(&f.candidates(&[2], &[1, 0], o).unwrap(), 3);
            assert_even(&f.candidates(&[2, 3], &[0, 1], o).unwrap(), 1);
        }
    };
    // a total of zero
    let mut f = base.clone();
    f.rate = [0.0; 6];
    assert_eq!(f.weight(Four([0, 1, 2, 3]), Rule::Product), 0.0);
    check(&f, &all);
    // every weight positive in its factors but under the smallest f64
    let mut f = base.clone();
    (f.rate, f.miss) = ([1e-60; 6], [1e-60; 6]);
    assert_eq!(f.weight(Four([0, 1, 2, 3]), Rule::Product), 0.0);
    check(&f, &all);
    // an infinite total
    let mut f = base.clone();
    f.rate = [1e200; 6];
    assert_eq!(f.weight(Four([0, 1, 2, 3]), Rule::Product), f64::INFINITY);
    check(&f, &all);
    // a NaN total: no lead share, so the lead factor is 0/0
    let mut f = base.clone();
    f.share = [0.0; 6];
    assert!(f.lead(Four([0, 1, 2, 3]), 0, 1).is_nan());
    check(&f, &[FourOpts::default(), opts(Rule::Pair, true)]);
    // without the lead factor the same rates are normalised as usual
    let p = f.candidates(&[0, 1], &[0, 1], &opts(Rule::Product, false)).unwrap();
    assert_eq!(p, base.candidates(&[0, 1], &[0, 1], &opts(Rule::Product, false)).unwrap());
    // a positive total is normalised, even when some weights are zero or the total is tiny
    let mut f = base.clone();
    f.rate[4] = 0.0;
    let v = f.candidates(&[0, 1], &[0, 1], &FourOpts::default()).unwrap();
    let want = base.candidates(&[0, 1], &[0, 1], &FourOpts::default()).unwrap();
    assert_eq!(fours(&v), fours(&want));
    let kept: f64 = want.iter().filter(|x| !x.0.contains(4)).map(|x| x.1).sum();
    for (g, w) in v.iter().zip(&want) {
        assert_eq!(g.1 == 0.0, w.0.contains(4), "{:?}", v);
        if !w.0.contains(4) {
            assert!(close(g.1, w.1 / kept), "{:?} against {:?}", v, want);
        }
    }
    let mut f = base.clone();
    f.rate = base.rate.map(|x| x * 1e-45);
    f.miss = base.miss.map(|x| x * 1e-45);
    for o in &all {
        let v = f.candidates(&[0, 1], &[0, 1], o).unwrap();
        assert_close(&weights(&v), &weights(&base.candidates(&[0, 1], &[0, 1], o).unwrap()));
    }
}

#[test]
fn the_counts_file_reader() {
    let b = brings();
    let c = b.species(sp("Azumarill")).unwrap();
    assert_eq!((c.roster, c.brought, c.led_roster, c.led), (30, 11, 41, 9));
    // pair keys are unordered and read as ids
    let p = b.pair(sp("Blastoise"), sp("Azumarill")).unwrap();
    assert_eq!((p.roster, p.brought_both), (6, 3));
    assert_eq!(b.pair(sp("azumarill"), sp("blastoise")), Some(p));
    assert!(b.pair(sp("Absol"), sp("Aegislash")).is_none());
    let ok = |s: &str, p: &str| format!("{{\"format\": 1, \"per_species\": {{{}}}, \"per_pair\": {{{}}}, \"sides\": {{}}}}", s, p);
    let a = "\"Absol\": {\"roster\": 3, \"brought\": 1, \"led_roster\": 2, \"led\": 1}";
    let z = "\"Azumarill\": {\"roster\": 3, \"brought\": 1, \"led_roster\": 2, \"led\": 1}";
    assert!(Brings::from_json(&ok(a, "\"Absol|Azumarill\": {\"roster\": 5, \"brought_both\": 1}")).is_ok());
    let bad = [
        ok(a, "").replace("\"format\": 1", "\"format\": 2"),
        ok(a, "").replace(", \"per_pair\": {}", ""),
        ok("\"Not A Species\": {\"roster\": 3, \"brought\": 1, \"led_roster\": 2, \"led\": 1}", ""),
        ok("\"Absol\": {\"roster\": 3, \"brought\": 4, \"led_roster\": 2, \"led\": 1}", ""),
        ok("\"Absol\": {\"roster\": 3, \"brought\": 1, \"led_roster\": 2, \"led\": 3}", ""),
        ok("\"Absol\": {\"roster\": 3, \"brought\": 1.5, \"led_roster\": 2, \"led\": 1}", ""),
        ok("\"Absol\": {\"roster\": 3, \"brought\": -1, \"led_roster\": 2, \"led\": 1}", ""),
        ok("\"Absol\": {\"roster\": 3, \"led_roster\": 2, \"led\": 1}", ""),
        ok(&format!("{}, {}", a, a.replace("Absol", "absol")), ""),
        ok(&format!("{}, {}", a, z), "\"Absol|Azumarill\": {\"roster\": 5, \"brought_both\": 1}, \"Azumarill|Absol\": {\"roster\": 5, \"brought_both\": 1}"),
        ok(a, "\"Absol|Absol\": {\"roster\": 5, \"brought_both\": 1}"),
        ok(a, "\"Absol\": {\"roster\": 5, \"brought_both\": 1}"),
        ok(a, "\"Absol|Azumarill\": {\"roster\": 5, \"brought_both\": 6}"),
        "[]".to_string(),
    ];
    for t in &bad {
        assert!(Brings::from_json(t).is_err(), "{}", t);
    }
}

// ---------------------------------------------------------------------------------------------- agreement

/// A fraction `n/d` as f64; digits beyond f64's range are scaled.
fn frac(s: &str) -> f64 {
    let (n, d) = s.split_once('/').unwrap_or_else(|| panic!("not n/d: {}", s));
    if n.len() < 300 && d.len() < 300 {
        return n.parse::<f64>().unwrap() / d.parse::<f64>().unwrap();
    }
    let head = |x: &str| (x[..x.len().min(17)].parse::<f64>().unwrap(), x.len() as i32 - x.len().min(17) as i32);
    let ((a, ea), (b, eb)) = (head(n), head(d));
    a / b * 10f64.powi(ea - eb)
}

fn fracs(j: Option<&Json>) -> Vec<f64> {
    j.and_then(|x| x.as_arr()).expect("an array of fractions").iter().map(|x| frac(x.as_str().expect("n/d"))).collect()
}

fn idx(j: Option<&Json>) -> Vec<u8> {
    j.and_then(|x| x.as_arr()).expect("an array of indices").iter().map(|x| x.as_f64().unwrap() as u8).collect()
}

const VARIANTS: [(&str, Rule, bool); 4] =
    [("product", Rule::Product, true), ("pair", Rule::Pair, true), ("product_no_lead", Rule::Product, false), ("pair_no_lead", Rule::Pair, false)];

#[derive(Default)]
struct Tally {
    /// kind -> (units, disagreements)
    by: BTreeMap<&'static str, (usize, usize)>,
    rosters: usize,
    sides: usize,
    cases: usize,
    first: Vec<String>,
}

impl Tally {
    fn unit(&mut self, kind: &'static str, ok: bool, at: &str) {
        let e = self.by.entry(kind).or_default();
        e.0 += 1;
        if !ok {
            e.1 += 1;
            if self.first.len() < 20 {
                self.first.push(format!("{} at {}", kind, at));
            }
        }
    }
    fn bad(&self) -> usize {
        self.by.values().map(|x| x.1).sum()
    }
    fn print(&self) {
        println!("rosters {}, sides {}, cases {}", self.rosters, self.sides, self.cases);
        println!("{:<12} {:>10} {:>14}", "kind", "units", "disagreements");
        for k in ["product", "pair", "lead", "combined", "candidates", "sums", "range", "true four", "errors", "species"] {
            let (u, b) = self.by.get(k).copied().unwrap_or_default();
            println!("{:<12} {:>10} {:>14}", k, u, b);
        }
        for f in &self.first {
            println!("  {}", f);
        }
    }
}

fn binom(n: usize, k: usize) -> usize {
    (0..k).fold(1, |acc, i| acc * (n - i) / (i + 1))
}

/// One case (members seen, leads) against Rust under each variant it holds.
fn case(t: &mut Tally, f: &Fours, c: &Json, true_four: Option<Four>, at: &str) {
    t.cases += 1;
    let (seen, leads) = (idx(c.get("seen")), idx(c.get("leads")));
    if c.get("error").is_some() {
        let ok = VARIANTS.iter().all(|v| f.candidates(&seen, &leads, &opts(v.1, v.2)).is_err());
        t.unit("errors", ok, at);
        return;
    }
    let want: Vec<[u8; 4]> = c.get("candidates").and_then(|x| x.as_arr()).expect("candidates").iter().map(|x| {
        let v = idx(Some(x));
        [v[0], v[1], v[2], v[3]]
    }).collect();
    let e = seen.iter().chain(&leads).fold(0u8, |m, &i| m | 1 << i).count_ones() as usize;
    for (name, rule, lead) in VARIANTS {
        let Some(w) = c.get(name) else { continue };
        let w = fracs(Some(w));
        let got = match f.candidates(&seen, &leads, &opts(rule, lead)) {
            Ok(g) => g,
            Err(_) => {
                t.unit("errors", false, at);
                continue;
            }
        };
        t.unit("candidates", fours(&got) == want && got.len() == binom(6 - e, 4 - e), at);
        let s: f64 = weights(&got).iter().sum();
        t.unit("sums", (s - 1.0).abs() <= 1e-12, at);
        for x in &got {
            t.unit("range", x.1 > 0.0 && x.1 <= 1.0, at);
        }
        if got.len() == w.len() {
            for (g, w) in got.iter().zip(&w) {
                t.unit("combined", close(g.1, *w), at);
            }
        }
        if let Some(tf) = true_four {
            t.unit("true four", got.iter().any(|x| x.0 == tf), at);
        }
    }
}

/// Rust against a reference file of `check_fours.py` with the counts file it was written from.
fn compare(text: &str, brings: Option<&Brings>) -> Tally {
    let mut t = Tally::default();
    let mut lines = text.lines();
    let head = Json::parse(lines.next().expect("a header")).expect("header");
    assert_eq!(head.get("format").and_then(|x| x.as_f64()), Some(1.0));
    let all: Vec<[u8; 4]> = Four::all().iter().map(|f| f.0).collect();
    let listed: Vec<Vec<u8>> = head.get("fours").and_then(|x| x.as_arr()).unwrap().iter().map(|x| idx(Some(x))).collect();
    assert_eq!(listed, all.iter().map(|f| f.to_vec()).collect::<Vec<_>>());
    let pairs: Vec<Vec<u8>> = head.get("lead_pairs").and_then(|x| x.as_arr()).unwrap().iter().map(|x| idx(Some(x))).collect();
    assert_eq!(pairs, Four([0, 1, 2, 3]).pairs().map(|(a, b)| vec![a, b]).to_vec());
    let mut made: Vec<Option<Fours>> = Vec::new();
    for line in lines {
        let j = Json::parse(line).expect("a reference line");
        if let Some(s) = j.get("side") {
            t.sides += 1;
            let at = format!("side {}", s.as_f64().unwrap());
            let r = j.get("roster").and_then(|x| x.as_f64()).unwrap() as usize;
            match (&made[r], j.get("error")) {
                (None, Some(_)) => t.unit("errors", true, &at),
                (Some(_), Some(_)) | (None, None) => t.unit("errors", false, &at),
                (Some(f), None) => {
                    let tf = j.get("true_four").map(|x| {
                        let v = idx(Some(x));
                        Four([v[0], v[1], v[2], v[3]])
                    });
                    for c in j.get("cases").and_then(|x| x.as_arr()).unwrap() {
                        case(&mut t, f, c, tf, &at);
                    }
                }
            }
            continue;
        }
        t.rosters += 1;
        let k = j.get("roster").and_then(|x| x.as_f64()).unwrap() as usize;
        assert_eq!(k, made.len(), "roster lines in order");
        let at = format!("roster {}", k);
        let names: Vec<&str> = j.get("species").and_then(|x| x.as_arr()).unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        let ids: Option<Vec<SpeciesId>> = names.iter().map(|n| SpeciesId::from_id(&to_id(n))).collect();
        let Some(ids) = ids else {
            t.unit("species", false, &at);
            made.push(None);
            continue;
        };
        let built = <[SpeciesId; 6]>::try_from(ids).ok().map(|r| Fours::new(&r, brings));
        let f = match (built, j.get("error")) {
            (None, Some(_)) | (Some(Err(_)), Some(_)) => {
                t.unit("errors", true, &at);
                None
            }
            (Some(Ok(f)), None) => Some(f),
            _ => {
                t.unit("errors", false, &at);
                None
            }
        };
        if let Some(f) = &f {
            for (kind, rule) in [("product", Rule::Product), ("pair", Rule::Pair)] {
                let got: Vec<f64> = Four::all().iter().map(|&x| f.weight(x, rule)).collect();
                let total: f64 = got.iter().sum();
                for (g, w) in got.iter().zip(fracs(j.get(kind))) {
                    t.unit(kind, close(g / total, w), &at);
                }
            }
            let lead = j.get("lead").and_then(|x| x.as_arr()).unwrap();
            for (four, ws) in Four::all().into_iter().zip(lead) {
                for (g, w) in f.leads_of(four).iter().zip(fracs(Some(ws))) {
                    t.unit("lead", close(*g, w), &at);
                }
            }
            for c in j.get("cases").and_then(|x| x.as_arr()).unwrap() {
                case(&mut t, f, c, None, &at);
            }
        }
        made.push(f);
    }
    t
}

#[test]
fn the_fixture_agrees_with_its_reference() {
    let t = compare(&data("doubles_fours_reference.jsonl"), Some(&brings()));
    t.print();
    assert_eq!(t.bad(), 0);
    assert_eq!((t.rosters, t.sides), (6, 8));
    let u = |k: &str| t.by.get(k).map(|x| x.0).unwrap_or(0);
    // four rosters of six members of distinct species, two with one species twice
    assert_eq!((u("product"), u("pair"), u("lead")), (60, 60, 360));
    // two rosters and a side with one species twice, a case with five seen, a side whose leads are not clear
    assert_eq!(u("errors"), 5);
    assert!(u("combined") > 0 && u("true four") > 0);
    // a wrong counts file is caught
    let mut other = data("doubles_fours_brings.json").replace("\"brought\": 6", "\"brought\": 5");
    assert!(compare(&data("doubles_fours_reference.jsonl"), Some(&Brings::from_json(&other).unwrap())).bad() > 0);
    other = data("doubles_fours_brings.json").replace("\"led\": 4}", "\"led\": 3}");
    assert!(compare(&data("doubles_fours_reference.jsonl"), Some(&Brings::from_json(&other).unwrap())).bad() > 0);
}

/// The agreement on any counts file and its reference: `FOURS_BRINGS` and `FOURS_REFERENCE` name them.
#[test]
#[ignore]
fn fours_agree_with_a_reference_file() {
    let (Ok(b), Ok(r)) = (std::env::var("FOURS_BRINGS"), std::env::var("FOURS_REFERENCE")) else {
        panic!("set FOURS_BRINGS (the counts file) and FOURS_REFERENCE (check_fours.py's output)");
    };
    let b = Brings::from_json(&std::fs::read_to_string(&b).expect("the counts file")).expect("the counts file");
    let text = std::fs::read_to_string(&r).expect("the reference file");
    let t = compare(&text, Some(&b));
    t.print();
    assert_eq!(t.bad(), 0, "disagreements");
}

// ------------------------------------------------------------------------------------- legality by ruleset

mod legal_by_ruleset {
    use cg_engine::sim::data::*;
    use env::doubles::versions::legal::{item_legal_in, learnable, move_legal_in, Legal};
    use env::ruleset::{Bits, Ruleset, DEFAULT_DOUBLES, DEFAULT_SINGLES};

    fn both() -> (Ruleset, Ruleset) {
        (Ruleset::load(DEFAULT_SINGLES).expect("the singles ruleset"), Ruleset::load(DEFAULT_DOUBLES).expect("the doubles ruleset"))
    }

    /// Over the singles ruleset the calls answer as the singles fill's calls do, for every species, move and item.
    #[test]
    fn the_same_body_as_the_singles_calls() {
        let (s, _) = both();
        let mut checked = 0;
        for i in 0..SPECIES.len() {
            let sp = SpeciesId(i as u16);
            for m in 0..MOVES.len() {
                let mv = MoveId(m as u16);
                assert_eq!(move_legal_in(&s, sp, mv), env::complete::move_legal(sp, mv), "{} {}", sp.id(), mv.id());
                checked += 1;
            }
            for t in 0..ITEMS.len() {
                let it = ItemId(t as u16);
                // another species' Mega Stone follows the ruleset's team check, not the singles fill
                let foreign = !it.data().mega_stone.is_empty() && !it.data().mega_stone.iter().any(|(from, _)| *from == sp);
                if foreign {
                    assert_eq!(item_legal_in(&s, sp, it), s.items.has(t), "{} {}", sp.id(), it.id());
                } else {
                    assert_eq!(item_legal_in(&s, sp, it), env::complete::item_legal(sp, it), "{} {}", sp.id(), it.id());
                }
            }
            let l = learnable(&s, sp);
            assert!(l.iter().all(|&m| move_legal_in(&s, sp, m)));
        }
        assert!(checked > 0);
        let g = Legal::new(&s);
        let garchomp = SpeciesId::from_id("garchomp").unwrap();
        assert_eq!(g.moves_wanted(garchomp, &[]), 4);
        assert_eq!(g.moves_wanted(SpeciesId::from_id("ditto").unwrap(), &[]), env::complete::moves_wanted(SpeciesId::from_id("ditto").unwrap(), &[]));
    }

    fn differ(a: &Bits, b: &Bits, n: usize, name: &dyn Fn(usize) -> &'static str) -> (usize, usize, Vec<&'static str>) {
        let (mut only_a, mut only_b, mut ex) = (0, 0, Vec::new());
        for i in 0..n {
            match (a.has(i), b.has(i)) {
                (true, false) => only_a += 1,
                (false, true) => only_b += 1,
                _ => continue,
            }
            if ex.len() < 5 {
                ex.push(name(i));
            }
        }
        (only_a, only_b, ex)
    }

    /// The doubles ruleset's bits against the singles ruleset's: the differences are printed (the legality calls
    /// read whichever ruleset the caller names, so a difference is a fact, not a fault).
    #[test]
    fn the_doubles_bits_against_the_singles_bits() {
        let (s, d) = both();
        let rows: [(&str, &Bits, &Bits, usize, &dyn Fn(usize) -> &'static str); 5] = [
            ("species", &s.species, &d.species, SPECIES.len(), &|i| SpeciesId(i as u16).id()),
            ("team species", &s.team_species, &d.team_species, SPECIES.len(), &|i| SpeciesId(i as u16).id()),
            ("moves", &s.moves, &d.moves, MOVES.len(), &|i| MoveId(i as u16).id()),
            ("items", &s.items, &d.items, ITEMS.len(), &|i| ItemId(i as u16).id()),
            ("abilities", &s.abilities, &d.abilities, ABILITIES.len(), &|i| AbilityId(i as u16).id()),
        ];
        for (what, a, b, n, name) in rows {
            let (x, y, ex) = differ(a, b, n, name);
            println!("{:14} singles only {:4} doubles only {:4} first {:?}", what, x, y, ex);
        }
        let mut learn = (0, 0, 0);
        for i in 0..SPECIES.len() {
            match (s.learnsets.get(i).and_then(|l| l.as_ref()), d.learnsets.get(i).and_then(|l| l.as_ref())) {
                (Some(a), Some(b)) => {
                    let (x, y, _) = differ(a, b, MOVES.len(), &|m| MoveId(m as u16).id());
                    learn.0 += (x + y > 0) as usize;
                }
                (Some(_), None) => learn.1 += 1,
                (None, Some(_)) => learn.2 += 1,
                (None, None) => {}
            }
        }
        println!("learnsets: species differing {} singles only {} doubles only {}", learn.0, learn.1, learn.2);
        let req = |r: &Ruleset| r.required_item.iter().map(|x| x.0).collect::<Vec<_>>();
        println!("required items: singles {} species, doubles {} species, same species {}", s.required_item.len(), d.required_item.len(), req(&s) == req(&d));
        println!(
            "limits singles/doubles: item clause {}/{} species clause {}/{} duplicate moves {}/{} most moves {}/{} points per stat {:?}/{:?} in all {:?}/{:?}",
            s.item_clause, d.item_clause, s.species_clause, d.species_clause, s.duplicate_moves, d.duplicate_moves, s.max_moves, d.max_moves, s.stat_per_stat, d.stat_per_stat, s.stat_total, d.stat_total
        );
        // the doubles calls read the doubles ruleset's own bits
        for i in 0..ITEMS.len() {
            let it = ItemId(i as u16);
            let garchomp = SpeciesId::from_id("garchomp").unwrap();
            if !it.is_none() {
                assert_eq!(item_legal_in(&d, garchomp, it), d.items.has(i), "{}", it.id());
            }
        }
    }

    /// The item call answers as the ruleset's own team check: another species' Mega Stone included.
    #[test]
    fn items_follow_the_team_check() {
        let (_, d) = both();
        let garchomp = SpeciesId::from_id("garchomp").unwrap();
        let set = |item: &str| {
            let j = format!(
                r#"[{{"species":"garchomp","item":"{}","ability":"roughskin","moves":["earthquake","dragonclaw","rockslide","protect"],"nature":"jolly","evs":{{"hp":2,"atk":32,"def":0,"spa":0,"spd":0,"spe":32}}}}]"#,
                item
            );
            let team = env::teams::Json::parse(&j).expect("a team");
            d.check_team(&team).into_iter().filter(|p| !p.is_warning() && p.kind != "team size").map(|p| p.kind).collect::<Vec<_>>()
        };
        let mut stones = 0;
        for i in 1..ITEMS.len() {
            let it = ItemId(i as u16);
            if it.data().mega_stone.is_empty() || it.data().mega_stone.iter().any(|(from, _)| *from == garchomp) {
                continue;
            }
            let refused = set(it.id()).contains(&"item not legal");
            assert_eq!(item_legal_in(&d, garchomp, it), !refused, "{}", it.id());
            stones += d.items.has(i) as usize;
        }
        assert!(stones > 0, "no other species' Mega Stone in the ruleset");
        assert!(set("lifeorb").is_empty(), "{:?}", set("lifeorb"));
    }

    /// An item taken off the ruleset's list is refused by the item call and by the team check alike, another
    /// species' Mega Stone included; the items left on the list stay allowed by both.
    #[test]
    fn an_item_off_the_list_is_refused_by_both() {
        let (_, d) = both();
        let garchomp = SpeciesId::from_id("garchomp").unwrap();
        let plain = ItemId::from_id("lifeorb").unwrap();
        let stone = (1..ITEMS.len())
            .map(|i| ItemId(i as u16))
            .find(|it| !it.data().mega_stone.is_empty() && !it.data().mega_stone.iter().any(|(from, _)| *from == garchomp) && d.items.has(it.0 as usize))
            .expect("another species' Mega Stone in the ruleset");
        let kept = [ItemId::from_id("leftovers").unwrap(), ItemId::from_id("garchompite").unwrap()];
        let refused = |r: &Ruleset, it: ItemId| {
            let j = format!(
                r#"[{{"species":"garchomp","item":"{}","ability":"roughskin","moves":["earthquake","dragonclaw","rockslide","protect"],"nature":"jolly","evs":{{"hp":2,"atk":32,"def":0,"spa":0,"spd":0,"spe":32}}}}]"#,
                it.id()
            );
            let team = env::teams::Json::parse(&j).expect("a team");
            r.check_team(&team).iter().any(|p| p.kind == "item not legal")
        };
        for off in [plain, stone] {
            assert!(d.items.has(off.0 as usize), "{}", off.id());
            assert!(item_legal_in(&d, garchomp, off) && !refused(&d, off), "{}", off.id());
            let mut r = d.clone();
            r.items = Bits::new(ITEMS.len());
            for i in (0..ITEMS.len()).filter(|&i| d.items.has(i) && i != off.0 as usize) {
                r.items.set(i);
            }
            assert!(!item_legal_in(&r, garchomp, off), "{} off the list", off.id());
            assert!(refused(&r, off), "{} off the list", off.id());
            for it in kept {
                assert!(item_legal_in(&r, garchomp, it) && !refused(&r, it), "{}", it.id());
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ draws

mod draws {
    use cg_engine::sim::data::*;
    use cg_engine::sim::MonSpec;
    use env::complete::BuildKind;
    use env::doubles::versions::draw::{breaks_clause, clause_items, same_six, stability, version_hash, versions, Opts, Version, VersionsIn, CLAUSE};
    use env::doubles::versions::fours::Four;
    use env::doubles::versions::legal::Legal;
    use env::ruleset::{Ruleset, DEFAULT_DOUBLES};
    use env::sets::{BuildTable, Cand};
    use env::worlds::allocate;
    use ingest::follow::{ItemState, MonRecord};

    fn rs() -> Ruleset {
        Ruleset::load(DEFAULT_DOUBLES).expect("the doubles ruleset")
    }
    fn sp(x: &str) -> SpeciesId {
        SpeciesId::from_id(x).unwrap_or_else(|| panic!("species {}", x))
    }
    fn mv(x: &str) -> MoveId {
        MoveId::from_id(x).unwrap_or_else(|| panic!("move {}", x))
    }
    fn it(x: &str) -> ItemId {
        ItemId::from_id(x).unwrap_or_else(|| panic!("item {}", x))
    }
    fn empty_table() -> BuildTable {
        let mut t = BuildTable::default();
        t.by = vec![Vec::new(); SPECIES.len()];
        t
    }
    fn first_ability(s: SpeciesId) -> AbilityId {
        s.data().abilities[0]
    }
    fn build(s: &str, item: &str, moves: &[&str]) -> MonSpec {
        let mut m = [MoveId::NONE; 4];
        for (i, x) in moves.iter().enumerate() {
            m[i] = mv(x);
        }
        let s = sp(s);
        let item = if item.is_empty() { ItemId::NONE } else { it(item) };
        MonSpec { species: s, item, ability: first_ability(s), moves: m, nmoves: moves.len() as u8, nature: 0, evs: [2, 32, 0, 0, 0, 32], gender: 1 }
    }

    const ROSTER: [&str; 6] = ["garchomp", "incineroar", "venusaur", "rillaboom", "whimsicott", "kingambit"];

    fn roster() -> [SpeciesId; 6] {
        ROSTER.map(sp)
    }
    fn records() -> Vec<MonRecord> {
        roster().iter().map(|&s| MonRecord { species: s, form: s, ..Default::default() }).collect()
    }

    /// A made-up table: per species a few builds with different items and moves.
    fn table() -> BuildTable {
        let mut t = BuildTable::default();
        t.by = vec![Vec::new(); SPECIES.len()];
        let mut add = |b: MonSpec, count: u32| t.by[b.species.0 as usize].push(Cand { spec: b, count });
        add(build("garchomp", "lifeorb", &["earthquake", "dragonclaw", "rockslide", "protect"]), 30);
        add(build("garchomp", "focussash", &["earthquake", "dragonclaw", "swordsdance", "protect"]), 20);
        add(build("garchomp", "sitrusberry", &["earthquake", "outrage", "rockslide", "protect"]), 10);
        add(build("incineroar", "sitrusberry", &["fakeout", "flareblitz", "throatchop", "partingshot"]), 40);
        add(build("incineroar", "lumberry", &["fakeout", "flareblitz", "throatchop", "protect"]), 15);
        add(build("venusaur", "sitrusberry", &["sleeppowder", "gigadrain", "sludgebomb", "protect"]), 25);
        add(build("venusaur", "rockyhelmet", &["sleeppowder", "gigadrain", "earthpower", "protect"]), 25);
        add(build("rillaboom", "lifeorb", &["fakeout", "woodhammer", "grassyglide", "uturn"]), 20);
        add(build("rillaboom", "leftovers", &["fakeout", "woodhammer", "grassyglide", "protect"]), 5);
        add(build("whimsicott", "focussash", &["tailwind", "moonblast", "encore", "protect"]), 18);
        add(build("kingambit", "leftovers", &["kowtowcleave", "suckerpunch", "ironhead", "protect"]), 12);
        add(build("kingambit", "lifeorb", &["kowtowcleave", "suckerpunch", "ironhead", "swordsdance"]), 6);
        t
    }

    fn run(rs: &Ruleset, mons: &[MonRecord], seen: &[u8], t: &BuildTable, o: &Opts, free: bool, key: u64) -> Vec<Version> {
        let inp = VersionsIn { roster: roster(), mons, seen, leads: [0, 1], free, ruleset: rs };
        versions(&inp, t, None, o, key).expect("versions")
    }

    fn per_four(vs: &[Version]) -> Vec<(Four, usize)> {
        let mut out: Vec<(Four, usize)> = Vec::new();
        for v in vs {
            match out.iter_mut().find(|x| x.0 == v.four) {
                Some(x) => x.1 += 1,
                None => out.push((v.four, 1)),
            }
        }
        out
    }

    #[test]
    fn the_worked_examples_of_the_allocation() {
        let w = [0.40, 0.25, 0.15, 0.10, 0.06, 0.04];
        assert_eq!(allocate(&w, &[true; 6], 8), vec![2, 2, 1, 1, 1, 1]);
        assert_eq!(allocate(&w, &[true; 6], 32), vec![11, 7, 5, 4, 3, 2]);
        // 15 fours, V = 8: one each
        assert_eq!(allocate(&[1.0 / 15.0; 15], &[true; 15], 15), vec![1; 15]);
        // a four that is not open gets exactly one
        assert_eq!(allocate(&w, &[false; 6], 32), vec![1; 6]);
    }

    #[test]
    fn versions_follow_the_allocation() {
        let (r, t) = (rs(), table());
        let mons = records();
        for v in [1usize, 6, 8, 16, 32] {
            let vs = run(&r, &mons, &[0, 1], &t, &Opts { versions: v, ..Opts::default() }, false, 7);
            assert_eq!(vs.len(), v.max(6), "V = {}", v);
            let pf = per_four(&vs);
            assert_eq!(pf.len(), 6);
            // no counts file: the six fours weigh the same, the extra ones go to the lower indices
            let want = allocate(&[1.0 / 6.0; 6], &[true; 6], v.max(6));
            assert_eq!(pf.iter().map(|x| x.1).collect::<Vec<_>>(), want);
            let sum: f64 = vs.iter().map(|x| x.weight).sum();
            assert!((sum - 1.0).abs() < 1e-12 && vs.iter().all(|x| x.weight > 0.0));
            for (f, n) in pf {
                let d: Vec<u32> = vs.iter().filter(|x| x.four == f).map(|x| x.draw).collect();
                assert_eq!(d, (0..n as u32).collect::<Vec<_>>());
            }
        }
        // with no table no four is open: one version each
        let empty = empty_table();
        let vs = run(&r, &mons, &[0, 1], &empty, &Opts { versions: 32, ..Opts::default() }, false, 7);
        assert_eq!(vs.len(), 6);
        assert!(vs.iter().all(|v| v.kinds.iter().all(|k| *k == BuildKind::Generated)));
    }

    #[test]
    fn the_same_input_gives_the_same_versions() {
        let (r, t) = (rs(), table());
        let mut mons = records();
        mons[0].shown.moves = vec![mv("earthquake")];
        let o = Opts { versions: 16, ..Opts::default() };
        let a = run(&r, &mons, &[0, 1], &t, &o, false, 99);
        let b = run(&r, &mons.clone(), &[0, 1], &t, &o, false, 99);
        assert_eq!(a, b);
        assert_eq!(format!("{:?}", a), format!("{:?}", b));
        assert_eq!(a.iter().map(|v| v.weight.to_bits()).collect::<Vec<_>>(), b.iter().map(|v| v.weight.to_bits()).collect::<Vec<_>>());
        // another key draws otherwise somewhere
        let c = run(&r, &mons, &[0, 1], &t, &o, false, 100);
        assert_ne!(a.iter().map(|v| v.builds).collect::<Vec<_>>(), c.iter().map(|v| v.builds).collect::<Vec<_>>());
    }

    #[test]
    fn reveals_exclude_and_shares_follow_the_counts() {
        let (r, t) = (rs(), table());
        let mut mons = records();
        // Swords Dance shown: only the second Garchomp build holds it
        mons[0].shown.moves = vec![mv("swordsdance")];
        let vs = run(&r, &mons, &[0, 1], &t, &Opts { versions: 32, ..Opts::default() }, false, 3);
        assert!(vs.iter().all(|v| v.builds[0].item == it("focussash")));
        // Incineroar unseen: both builds drawn, the larger count more often
        let n40 = vs.iter().filter(|v| v.builds[1].item == it("sitrusberry")).count();
        assert!(n40 > vs.len() / 2 && n40 < vs.len(), "{}", n40);
        // the passed over builds are counted by kind
        assert!(vs.iter().any(|v| v.passed_over[0][0] > 0));
        assert!(vs.iter().all(|v| v.passed_over[0][1..].iter().all(|&x| x == 0)));
        // an item shown (items cannot have moved) fixes it; while free it does not
        let mut mons = records();
        mons[2].item = ItemState::Held(it("rockyhelmet"));
        let vs = run(&r, &mons, &[0, 1, 2], &t, &Opts { versions: 16, ..Opts::default() }, false, 3);
        assert!(vs.iter().all(|v| v.builds[2].item == it("rockyhelmet")));
        let vs = run(&r, &mons, &[0, 1, 2], &t, &Opts { versions: 16, ..Opts::default() }, true, 3);
        assert!(vs.iter().any(|v| v.builds[2].item == it("sitrusberry")));
    }

    #[test]
    fn item_clause() {
        let (r, t) = (rs(), table());
        assert_eq!(r.item_clause, 1);
        let mons = records();
        let o = Opts { versions: 32, ..Opts::default() };
        let vs = run(&r, &mons, &[0, 1], &t, &o, false, 5);
        let twice = |v: &Version| (0..6).any(|i| (0..i).any(|j| !v.builds[i].item.is_none() && v.builds[i].item == v.builds[j].item));
        assert!(vs.iter().all(|v| !twice(v)), "two holders of one item");
        assert!(vs.iter().any(|v| v.passed_over.iter().any(|p| p[CLAUSE] > 0)), "the clause passed nothing over");
        // the option off: some version holds an item twice
        let off = run(&r, &mons, &[0, 1], &t, &Opts { clause: false, ..o }, false, 5);
        assert!(off.iter().any(twice));
        // a shown item is taken from the others: Sitrus Berry shown on Venusaur
        let mut shown = records();
        shown[2].item = ItemState::Held(it("sitrusberry"));
        let vs = run(&r, &shown, &[0, 1, 2], &t, &o, false, 5);
        assert!(vs.iter().all(|v| v.builds[2].item == it("sitrusberry")));
        assert!(vs.iter().all(|v| v.builds[1].item != it("sitrusberry") && v.builds[0].item != it("sitrusberry")));
        // while free it is not counted against the others
        let vs = run(&r, &shown, &[0, 1, 2], &t, &o, true, 5);
        assert!(vs.iter().any(|v| v.builds[1].item == it("sitrusberry")));
        // every build left breaks the clause: drawn with its item replaced
        let mut one = empty_table();
        one.by[sp("garchomp").0 as usize].push(Cand { spec: build("garchomp", "leftovers", &["earthquake", "dragonclaw", "rockslide", "protect"]), count: 3 });
        one.by[sp("kingambit").0 as usize].push(Cand { spec: build("kingambit", "leftovers", &["kowtowcleave", "suckerpunch", "ironhead", "protect"]), count: 3 });
        let vs = run(&r, &mons, &[0, 1], &one, &o, false, 5);
        for v in &vs {
            assert_eq!(v.builds[0].item, it("leftovers"));
            assert_ne!(v.builds[5].item, it("leftovers"));
            assert_eq!(v.replaced[5], Some(it("leftovers")));
            assert!(!v.clause_broken);
        }
        assert!(breaks_clause(1, &mons, false, &[vs[0].builds[0]], 1, &MonSpec { item: it("leftovers"), ..vs[0].builds[1] }));
    }

    /// A Mega form shown counts its stone against the others, also while items may have changed hands.
    #[test]
    fn item_clause_counts_a_shown_mega_stone() {
        let r = rs();
        let mut mons = records();
        mons[0].form = sp("garchompmega");
        mons[0].seen = true;
        let stone = it("garchompite");
        assert_eq!(clause_items(&mons[0], true), vec![stone]);
        let mut t = empty_table();
        t.by[sp("garchomp").0 as usize].push(Cand { spec: build("garchomp", "garchompite", &["earthquake", "dragonclaw", "rockslide", "protect"]), count: 3 });
        t.by[sp("kingambit").0 as usize].push(Cand { spec: build("kingambit", "garchompite", &["kowtowcleave", "suckerpunch", "ironhead", "protect"]), count: 3 });
        for free in [false, true] {
            let vs = run(&r, &mons, &[0, 1], &t, &Opts { versions: 16, ..Opts::default() }, free, 5);
            for v in &vs {
                assert_eq!(v.builds[0].item, stone);
                assert_ne!(v.builds[5].item, stone, "free {}", free);
                assert!(!v.clause_broken);
            }
            assert!(breaks_clause(1, &mons, free, &[], 5, &MonSpec { item: stone, ..vs[0].builds[5] }));
        }
    }

    #[test]
    fn the_fill_and_the_completion() {
        let r = rs();
        let legal = Legal::new(&r);
        let t = table();
        let mut mons = records();
        // Whimsicott shows a move and an item no build of the table holds; Kingambit's species is not drawn by
        // function (no fix)
        mons[4].shown.moves = vec![mv("helpinghand")];
        mons[4].item = ItemState::Held(it("mentalherb"));
        mons[4].seen = true;
        let o = Opts { versions: 8, fix: false, ..Opts::default() };
        let vs = run(&r, &mons, &[0, 1, 4], &t, &o, false, 11);
        for v in &vs {
            let b = &v.builds[4];
            assert_eq!(v.kinds[4], BuildKind::Generated);
            assert!(b.moves[..b.nmoves as usize].contains(&mv("helpinghand")));
            assert_eq!(b.item, it("mentalherb"));
            assert_eq!(b.nmoves, 4);
            for i in 0..6 {
                assert!(legal.problems_shown(&mons[i], &v.builds[i], false).is_empty(), "{:?}", legal.problems_shown(&mons[i], &v.builds[i], false));
            }
        }
        // a species the table lacks: no Mega Stone given, no Choice item without four damaging moves
        let empty = empty_table();
        let vs = run(&r, &records(), &[0, 1], &empty, &o, false, 11);
        for v in &vs {
            for (i, b) in v.builds.iter().enumerate() {
                assert!(b.item.data().mega_stone.is_empty());
                let dmg = b.moves[..b.nmoves as usize].iter().all(|m| m.data().category != Category::Status) && b.nmoves == 4;
                assert!(dmg || !(b.item.data().is_choice || b.item == it("assaultvest")));
                assert!(legal.problems_shown(&records()[i], b, false).is_empty());
            }
        }
        // a table build short of moves and item is completed, all it holds kept
        let mut short = empty_table();
        short.by[sp("garchomp").0 as usize].push(Cand { spec: build("garchomp", "", &["earthquake", "dragonclaw"]), count: 3 });
        let vs = run(&r, &records(), &[0, 1], &short, &o, false, 11);
        for v in &vs {
            let b = &v.builds[0];
            assert!(v.topped[0] && v.kinds[0] == BuildKind::Exact);
            assert_eq!(&b.moves[..2], &[mv("earthquake"), mv("dragonclaw")]);
            assert_eq!(b.nmoves, 4);
            assert!(!b.item.is_none());
        }
        // the completion does not read the record: showing the item it chose changes nothing, showing another
        // leaves the completed build excluded
        let mut shown = records();
        shown[0].item = ItemState::Held(vs[0].builds[0].item);
        let again = run(&r, &shown, &[0, 1], &short, &o, false, 11);
        assert_eq!(vs[0].builds[0], again[0].builds[0]);
        let other = if vs[0].builds[0].item == it("sitrusberry") { it("leftovers") } else { it("sitrusberry") };
        shown[0].item = ItemState::Held(other);
        let again = run(&r, &shown, &[0, 1], &short, &o, false, 11);
        assert!(again.iter().all(|v| v.kinds[0] == BuildKind::Generated && v.builds[0].item == other));
        // the fill's moves do not change when a move it holds is shown
        let mut a = records();
        a[3].shown.moves = vec![mv("fakeout")];
        a[3].seen = true;
        let x = run(&r, &a, &[0, 1, 3], &empty, &o, false, 11);
        let held = x[0].builds[3].moves[..4].iter().copied().find(|m| *m != mv("fakeout")).unwrap();
        a[3].shown.moves.push(held);
        let y = run(&r, &a, &[0, 1, 3], &empty, &o, false, 11);
        assert_eq!(x[0].builds[3], y[0].builds[3]);
    }

    #[test]
    fn builds_agreeing_by_function() {
        let (r, t) = (rs(), table());
        let mut mons = records();
        // Earth Power: no Garchomp build holds it; it stands for a Ground attack
        mons[0].shown.moves = vec![mv("earthpower")];
        let vs = run(&r, &mons, &[0, 1], &t, &Opts { versions: 8, ..Opts::default() }, false, 2);
        for v in &vs {
            assert_eq!(v.kinds[0], BuildKind::Matched);
            assert!(v.builds[0].moves.contains(&mv("earthpower")));
            assert!(v.id().contains("-m"), "{}", v.id());
        }
        let off = run(&r, &mons, &[0, 1], &t, &Opts { versions: 8, fix: false, ..Opts::default() }, false, 2);
        assert!(off.iter().all(|v| v.kinds[0] == BuildKind::Generated));
    }

    #[test]
    fn ids() {
        let (r, t) = (rs(), table());
        let vs = run(&r, &records(), &[0, 1], &t, &Opts { versions: 8, ..Opts::default() }, false, 2);
        assert_eq!(vs[0].id(), format!("c0123-d0-r{}", vs[0].redraws()));
        assert_eq!(vs[1].id(), format!("c0123-d1-r{}", vs[1].redraws()));
        assert_eq!(version_hash(&vs[0].id()), version_hash(&vs[0].id()));
        assert_ne!(version_hash("c0123-d0-r0"), version_hash("c0123-d1-r0"));
    }

    #[test]
    fn the_errors() {
        let (r, t) = (rs(), table());
        let mons = records();
        let o = Opts::default();
        let call = |roster: [SpeciesId; 6], mons: &[MonRecord], seen: &[u8], leads: [u8; 2]| versions(&VersionsIn { roster, mons, seen, leads, free: false, ruleset: &r }, &t, None, &o, 1);
        assert!(call(roster(), &mons, &[0, 1], [0, 0]).is_err());
        assert!(call(roster(), &mons, &[0, 1, 2, 3, 4], [0, 1]).is_err());
        assert!(call(roster(), &mons[..5], &[0, 1], [0, 1]).is_err());
        let mut two = roster();
        two[5] = two[0];
        assert!(call(two, &mons, &[0, 1], [0, 1]).is_err());
        assert_eq!(call(roster(), &mons, &[0, 1, 2, 3], [0, 1]).unwrap().len(), 8);
    }

    /// The stability claim on made-up records: a reveal on one member changes only versions whose chain met
    /// a build it excludes, and only from that member on.
    #[test]
    fn stability_on_made_up_records() {
        let (r, t) = (rs(), table());
        let o = Opts { versions: 32, ..Opts::default() };
        let mut before = records();
        before[0].seen = true;
        before[1].seen = true;
        let a = run(&r, &before, &[0, 1], &t, &o, false, 42);
        let mut after = before.clone();
        after[2].shown.moves = vec![mv("earthpower")];
        let b = run(&r, &after, &[0, 1], &t, &o, false, 42);
        let (s, bad, _) = stability(&a, &b, &after, [false, false], r.item_clause);
        assert_eq!(s.broken, 0, "{:?} {:?}", s, bad);
        assert_eq!(s.pairs, 32);
        assert_eq!(s.layout_changed, 0);
        assert!(s.claimed > 0 && s.claimed < s.members, "{:?}", s);
        // the members below the reveal never change
        for (v, w) in a.iter().zip(&b) {
            assert_eq!(v.builds[..2], w.builds[..2]);
        }
        // a cascade: Garchomp's item changes, a later member may change with it and is not claimed
        let mut sd = before.clone();
        sd[0].shown.moves = vec![mv("outrage")];
        let c = run(&r, &sd, &[0, 1], &t, &o, false, 42);
        let (s, _, _) = stability(&a, &c, &sd, [false, false], r.item_clause);
        assert_eq!(s.broken, 0);
        // free turning on is counted apart, never as broken
        let mut fr = before.clone();
        fr[2].item = ItemState::Held(it("rockyhelmet"));
        let d = run(&r, &fr, &[0, 1], &t, &o, false, 42);
        let e = run(&r, &fr, &[0, 1], &t, &o, true, 42);
        let (s, _, _) = stability(&d, &e, &fr, [false, true], r.item_clause);
        assert_eq!(s.broken, 0);
        assert_eq!(s.claimed, 0);
        // the members seen changed: the share with the same six is reported
        let f = run(&r, &before, &[0, 1, 2], &t, &o, false, 42);
        let (pairs, same) = same_six(&a, &f);
        assert!(pairs > 0 && same <= pairs);
    }

    /// A version weighs its four's weight over the four's count of versions, on a roster with made-up counts
    /// (so the fours weigh differently and get different counts).
    #[test]
    fn a_version_weighs_its_four_over_the_fours_count() {
        use env::doubles::versions::fours::{FourOpts, Fours, Rule};
        let r = rs();
        let b = super::brings();
        let ros = super::first();
        let mons: Vec<MonRecord> = ros.iter().map(|&s| MonRecord { species: s, form: s, ..Default::default() }).collect();
        let mut t = empty_table();
        t.by[ros[0].0 as usize].push(Cand { spec: build("abomasnow", "leftovers", &["blizzard", "gigadrain", "iceshard", "protect"]), count: 4 });
        for rule in [Rule::Product, Rule::Pair] {
            for lead in [true, false] {
                let o = Opts { versions: 32, four: rule, lead, ..Opts::default() };
                let inp = VersionsIn { roster: ros, mons: &mons, seen: &[0, 1], leads: [0, 1], free: false, ruleset: &r };
                let vs = versions(&inp, &t, Some(&b), &o, 3).expect("versions");
                let fours = Fours::new(&ros, Some(&b)).unwrap().candidates(&[0, 1], &[0, 1], &FourOpts { four: rule, lead }).unwrap();
                let pf = per_four(&vs);
                assert!(pf.iter().any(|x| x.1 != pf[0].1), "the counts are all equal: {:?}", pf);
                for v in &vs {
                    let n = pf.iter().find(|x| x.0 == v.four).unwrap().1 as f64;
                    let w = fours.iter().find(|x| x.0 == v.four).unwrap().1;
                    assert!((v.weight * n - w).abs() <= 1e-12 * w, "{:?}: {} x {} against {}", v.four, v.weight, n, w);
                }
            }
        }
    }

    /// Every limit is the ruleset's: copies of one item, the most moves, a move twice, the point limits.
    #[test]
    fn every_limit_is_the_rulesets() {
        let t = table();
        let mons = records();
        let o = Opts { versions: 32, ..Opts::default() };
        let most = |v: &Version| (0..6).filter(|&i| !v.builds[i].item.is_none()).map(|i| v.builds.iter().filter(|b| b.item == v.builds[i].item).count()).max().unwrap_or(0);
        // two copies allowed: some version holds one item twice, none three times
        let mut two = rs();
        two.item_clause = 2;
        let vs = run(&two, &mons, &[0, 1], &t, &o, false, 5);
        assert!(vs.iter().all(|v| most(v) <= 2));
        assert!(vs.iter().any(|v| most(v) == 2));
        // no clause: nothing passed over for it
        let mut none = rs();
        none.item_clause = 0;
        let vs = run(&none, &mons, &[0, 1], &t, &o, false, 5);
        assert!(vs.iter().all(|v| v.passed_over.iter().all(|p| p[CLAUSE] == 0)));
        assert!(vs.iter().any(|v| most(v) >= 2));
        // two moves at most: the fill makes two-move builds with no fault
        let mut short = rs();
        short.max_moves = 2;
        let legal = Legal::new(&short);
        let vs = run(&short, &mons, &[0, 1], &empty_table(), &o, false, 5);
        for v in &vs {
            for i in 0..6 {
                assert_eq!(v.builds[i].nmoves, 2);
                assert!(legal.problems_shown(&mons[i], &v.builds[i], false).is_empty(), "{:?}", legal.problems_shown(&mons[i], &v.builds[i], false));
            }
        }
        // a move twice is a fault only where the ruleset forbids it
        let twice = build("garchomp", "lifeorb", &["earthquake", "earthquake", "dragonclaw", "protect"]);
        let mut dup = rs();
        for allowed in [false, true] {
            dup.duplicate_moves = allowed;
            let p = Legal::new(&dup).problems_shown(&mons[0], &twice, false);
            assert_eq!(p.iter().any(|x| x.contains("twice")), !allowed, "{:?}", p);
        }
        // small point limits: every build within them, from the fill and from the completion of table builds
        let mut small = rs();
        small.stat_total = Some(10.0);
        small.stat_per_stat = Some(6.0);
        let legal = Legal::new(&small);
        for tb in [empty_table(), table()] {
            let vs = run(&small, &mons, &[0, 1], &tb, &o, false, 5);
            for v in &vs {
                for i in 0..6 {
                    let p = legal.problems_shown(&mons[i], &v.builds[i], false);
                    assert!(p.is_empty(), "{:?}", p);
                }
            }
        }
        // limits off: points the shipped ruleset refuses are no fault
        let mut open = rs();
        open.stat_total = None;
        open.stat_per_stat = None;
        assert!(env::doubles::versions::legal::points_ok(&open, &[200, 200, 200, 200, 200, 200]));
        assert!(!env::doubles::versions::legal::points_ok(&rs(), &[200, 200, 200, 200, 200, 200]));
    }

    /// The fill gives no Choice item or Assault Vest unless all four moves deal damage, even when the table's
    /// prior holds one first.
    #[test]
    fn the_fill_gives_no_choice_item_with_a_status_move() {
        let r = rs();
        let roughskin = AbilityId::from_id("roughskin").unwrap();
        assert_ne!(first_ability(sp("garchomp")), roughskin);
        for (moves, choice) in [(["earthquake", "dragonclaw", "rockslide", "protect"], false), (["earthquake", "dragonclaw", "rockslide", "ironhead"], true)] {
            let mut t = empty_table();
            t.by[sp("garchomp").0 as usize].push(Cand { spec: build("garchomp", "choicescarf", &moves), count: 9 });
            t.by[sp("incineroar").0 as usize].push(Cand { spec: build("incineroar", "assaultvest", &["fakeout", "flareblitz", "knockoff", "partingshot"]), count: 9 });
            // the shown ability excludes every table build: the fill makes the build from the prior
            let mut mons = records();
            mons[0].seen = true;
            mons[0].shown.ability = Some(roughskin);
            mons[1].seen = true;
            mons[1].shown.ability = Some(AbilityId::from_id("intimidate").unwrap());
            assert_ne!(first_ability(sp("incineroar")), mons[1].shown.ability.unwrap());
            let vs = run(&r, &mons, &[0, 1], &t, &Opts { versions: 8, ..Opts::default() }, false, 4);
            for v in &vs {
                assert_eq!(v.kinds[0], BuildKind::Generated);
                assert_eq!(v.builds[0].ability, roughskin);
                assert_eq!(v.builds[0].item == it("choicescarf"), choice, "{:?}", v.builds[0]);
                let b = &v.builds[1];
                assert_eq!(v.kinds[1], BuildKind::Generated);
                assert!(!(b.item.data().is_choice || b.item == it("assaultvest")), "{:?}", b);
            }
        }
    }

    /// A reveal that fixes the item leaves Item Clause no replacement: the build keeps its item and the version
    /// is marked; no replacement contradicting the reveal is given.
    #[test]
    fn item_clause_kept_when_a_reveal_fixes_the_item() {
        let (r, t) = (rs(), table());
        let mut mons = records();
        for i in [0, 2] {
            mons[i].seen = true;
            mons[i].item = ItemState::Held(it("sitrusberry"));
        }
        let vs = run(&r, &mons, &[0, 1, 2], &t, &Opts { versions: 16, ..Opts::default() }, false, 6);
        for v in &vs {
            assert_eq!(v.builds[0].item, it("sitrusberry"));
            assert_eq!(v.builds[2].item, it("sitrusberry"));
            assert!(v.clause_broken);
            assert!(v.replaced.iter().all(|x| x.is_none()));
            assert!(v.builds[1].item != it("sitrusberry"));
        }
        // the clause holds again once one of the two shows another item
        mons[0].item = ItemState::Held(it("lifeorb"));
        let vs = run(&r, &mons, &[0, 1, 2], &t, &Opts { versions: 16, ..Opts::default() }, false, 6);
        assert!(vs.iter().all(|v| !v.clause_broken && v.builds[0].item == it("lifeorb")));
    }
}

/// Versions as games (`versions::slot`): the true builds replayed give the engine's own observation of our
/// seat at every decision, the numbering, the history, the given mask, the refusals, and the calls of the
/// versions object over engine games.
mod slots {
    use cg_engine::sim::data::{to_id, AbilityId};
    use cg_engine::sim::MonSpec;
    use env::complete::BuildKind;
    use env::doubles::open::DOpenBufs;
    use env::doubles::replays::trace_lines;
    use env::doubles::versions::draw::{Opts, Version};
    use env::doubles::versions::fours::Four;
    use env::doubles::versions::slot::call::{assemble, orders, parse_options, prepare, versions_for, DVersions, Prepared, VersionTables, VersionsCall};
    use env::doubles::versions::slot::compare::{differing_columns, exempt_rule};
    use env::doubles::versions::slot::{follow_steps, is_single_pair, replay, single_pair_error};
    use env::doubles::{layout, DConfig, DCounters, DCtx, DKind, DSlot, N_PAIRS};
    use env::ruleset::{Ruleset, DEFAULT_DOUBLES};
    use env::teams::{read_file, TeamPool};
    use ingest::line::parse;
    use ingest::write::HpMode;
    use obs::doubles::open::{check, DOpen, OpenEntries, ARRAYS, LENS};
    use players::Rng;
    use std::sync::Arc;

    fn repo(path: &str) -> String {
        format!("{}/../{}", env!("CARGO_MANIFEST_DIR"), path)
    }

    fn rs() -> Ruleset {
        Ruleset::load(DEFAULT_DOUBLES).expect("the doubles ruleset")
    }

    fn pool() -> Arc<TeamPool> {
        let text = read_file(&repo("python/champions_gym/data/teams_doubles.json")).expect("teams file");
        Arc::new(TeamPool::read_under(&text, Some(Arc::new(rs()))).expect("teams"))
    }

    /// Two leads and two in the back, each pair ascending (the read order is the engine's).
    fn draw_picks(rng: &mut Rng) -> [u8; 4] {
        let mut r: [u8; 6] = [0, 1, 2, 3, 4, 5];
        for k in 0..4 {
            let j = k + rng.below(6 - k);
            r.swap(k, j);
        }
        [r[0].min(r[1]), r[0].max(r[1]), r[2].min(r[3]), r[2].max(r[3])]
    }

    /// One asked decision of an engine game: the seat, the engine steps before it, its observation.
    pub struct Eng {
        pub seat: u8,
        pub steps: usize,
        pub obs: Box<DOpen>,
        pub entries: OpenEntries,
        pub kind: DKind,
    }

    pub struct Game {
        pub teams: [[MonSpec; 6]; 2],
        pub picks: [[u8; 4]; 2],
        pub lines: Vec<String>,
        pub decisions: Vec<Eng>,
    }

    /// An engine game with random legal pairs, written in `mode`.
    pub fn engine_game(pool: &TeamPool, seed: u64, mode: HpMode) -> Option<Game> {
        let cfg = DConfig { games: 1, seed, max_steps: 300, stop_on_unimplemented: true };
        let mut c = DCounters::default();
        let mut rng = Rng::new(seed);
        let (a, b) = (rng.below(pool.teams.len()), rng.below(pool.teams.len()));
        let picks = [draw_picks(&mut rng), draw_picks(&mut rng)];
        let mut cx = DCtx { cfg: &cfg, pool, c: &mut c };
        let mut s = DSlot::seat_with_recorder(&mut cx, 0, [pool.teams[a], pool.teams[b]], [a, b], picks, seed, ["random", "random"]).ok()?;
        s.keep_end = true;
        let mut decisions = Vec::new();
        let res = loop {
            let seat = s.pending.seat as usize;
            let m = layout::pair_mask(&s.truth[seat]);
            let legal: Vec<u16> = (0..N_PAIRS).filter(|&p| m[p]).map(|p| p as u16).collect();
            let pair = legal[rng.below(legal.len())];
            let mut o = Box::<DOpen>::default();
            let entries = s.observe_open(seat, &mut o);
            let steps = s.trace.0.as_ref().map_or(0, |t| t.steps.len());
            decisions.push(Eng { seat: seat as u8, steps, obs: o, entries, kind: s.pending.kind });
            if let Some(r) = s.act_pair(&mut cx, pair) {
                break r;
            }
        };
        if res.truncated {
            return None;
        }
        let trace = s.trace.0.take()?;
        let lines = trace_lines(&trace, [&pool.teams[a][..], &pool.teams[b][..]], picks, mode);
        let parsed: Vec<_> = lines.iter().map(|l| parse(l).unwrap()).collect();
        if ingest::picks::refusal(&parsed).is_some() {
            return None;
        }
        Some(Game { teams: [pool.teams[a], pool.teams[b]], picks, lines, decisions })
    }

    /// The reader's asked decisions of `seat` before step `step` (engine steps before it, plus one).
    pub fn asked_before(g: &Game, seat: usize, step: usize) -> usize {
        let lines: Vec<_> = g.lines.iter().map(|l| parse(l).unwrap()).collect();
        let steps = follow_steps(&lines, g.picks, [false; 2]).expect("the reader");
        (1..step.min(steps.len())).filter(|&j| steps[j].decision.as_ref().is_some_and(|d| d.asked[seat])).count()
    }

    /// The reader's numbers of the decisions the engine asked of `seat` (those with two legal pairs or more).
    pub fn numbers(g: &Game, seat: usize) -> Vec<u64> {
        g.decisions.iter().filter(|e| e.seat as usize == seat).map(|e| asked_before(g, seat, e.steps + 1) as u64).collect()
    }

    /// The reader's asked decisions of `seat` over the whole log.
    pub fn asked_all(g: &Game, seat: usize) -> usize {
        asked_before(g, seat, usize::MAX)
    }

    fn call<'a>(g: &'a Game, rs: &'a Ruleset, seat: usize, k: usize) -> VersionsCall<'a> {
        VersionsCall {
            lines: &g.lines,
            seat: seat as u8,
            ruleset: rs,
            own_team: &g.teams[seat],
            decision: Some(k),
            own_four: Some(g.picks[seat]),
            own_options: None,
            opts: Opts::default(),
            episode: 7,
            key: 99,
            threads: 1,
        }
    }

    /// The version of the true builds and the true four.
    fn true_version(g: &Game, other: usize) -> Version {
        let mut f = g.picks[other];
        f.sort_unstable();
        Version {
            four: Four(f),
            draw: 0,
            weight: 1.0,
            builds: g.teams[other],
            kinds: [BuildKind::Given; 6],
            passed_over: [[0; 5]; 6],
            matched: Vec::new(),
            replaced: [None; 6],
            topped: [false; 6],
            clause_broken: false,
            shared: [false; 6],
        }
    }

    fn observe(v: &DVersions, seat: Option<u8>) -> DOpenBufs {
        let mut b = DOpenBufs::new(v.len());
        v.observe_open(seat, b.batch(), None).expect("observe_open");
        b
    }

    /// The arrays of two observations that differ: (name, first column).
    pub fn differing(a: &DOpen, b: &DOpen) -> Vec<(&'static str, usize)> {
        let (x, y) = (a.view(), b.view());
        let f32s = |p: &[f32], q: &[f32]| p.iter().zip(q).position(|(u, v)| u.to_bits() != v.to_bits());
        let i32s = |p: &[i32], q: &[i32]| p.iter().zip(q).position(|(u, v)| u != v);
        let cols = [
            f32s(x.rows, y.rows),
            i32s(x.row_ids, y.row_ids),
            f32s(x.field, y.field),
            f32s(x.positions, y.positions),
            i32s(x.pos_rows, y.pos_rows),
            f32s(x.last, y.last),
            i32s(x.last_ids, y.last_ids),
            f32s(x.context, y.context),
            f32s(x.actions, y.actions),
            i32s(x.action_ids, y.action_ids),
            x.pair_mask.iter().zip(y.pair_mask).position(|(u, v)| u != v),
        ];
        let _ = LENS;
        cols.iter().enumerate().filter_map(|(k, c)| c.map(|i| (ARRAYS[k].name, i))).collect()
    }

    #[test]
    fn the_true_builds_give_the_engines_observation_at_every_decision() {
        let (pool, rs) = (pool(), rs());
        let (mut games, mut compared, mut seed) = (0, 0, 500u64);
        let (mut diffs, mut exempt): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        while games < 12 {
            seed += 1;
            let Some(g) = engine_game(&pool, seed, HpMode::Exact) else { continue };
            games += 1;
            for e in &g.decisions {
                let seat = e.seat as usize;
                let k = asked_before(&g, seat, e.steps + 1);
                let c = call(&g, &rs, seat, k);
                let p = prepare(&c).expect("prepare");
                let v = assemble(&c, &p, vec![true_version(&g, 1 - seat)], None, None, [0; 6]).expect("assemble");
                let mine = observe(&v, Some(seat as u8));
                let (o, en) = mine.get(0);
                assert_eq!(v.cells.slot(0).asked_in_game, v.cells.slot(0).decision + 1);
                assert_eq!((en.seat, en.kind, en.turn, en.pending, en.has_decision, en.episode), (e.entries.seat, e.entries.kind, e.entries.turn, e.entries.pending, e.entries.has_decision, 7), "seed {} decision of seat {}", seed, seat);
                assert_eq!(en.decision, k as i64);
                check(o.view(), &en).expect("the open check");
                // a column the builder's exempt table says a value set by a rule reaches is counted apart
                let fills = &v.replays[0].fills;
                for col in differing_columns(&o, &e.obs) {
                    match exempt_rule(fills, &col) {
                        Some(r) => exempt.push(format!("{} {}", r, col)),
                        None => diffs.push(format!("seed {} seat {} k {}: {}", seed, seat, k, col)),
                    }
                }
                compared += 1;
            }
        }
        assert!(compared > 100, "{} decisions compared", compared);
        assert!(diffs.is_empty(), "{} of {} decisions differ: {:?}", diffs.len(), compared, &diffs[..diffs.len().min(12)]);
        assert!(exempt.len() * 20 < compared, "{:?}", exempt);
    }

    #[test]
    fn numbering_history_and_the_other_seat() {
        let (pool, rs) = (pool(), rs());
        let g = (600..700).find_map(|s| engine_game(&pool, s, HpMode::Exact).filter(|g| g.decisions.len() > 12)).expect("a long game");
        let seat = g.decisions.last().unwrap().seat as usize;
        let k = asked_before(&g, seat, g.decisions.last().unwrap().steps + 1);
        let c = call(&g, &rs, seat, k);
        let p = prepare(&c).expect("prepare");
        let v = assemble(&c, &p, vec![true_version(&g, 1 - seat)], None, None, [0; 6]).expect("assemble");
        let s = v.cells.slot(0);
        assert_eq!((s.decision, s.asked_in_game, s.pending.seat as usize), (k as u64, k as u64 + 1, seat));
        let h = v.history(seat as u8, 0, 100, None).unwrap();
        // the earlier decisions the engine asked (a decision with one pair is left out), the latest fifteen
        let nums = numbers(&g, seat);
        let earlier = &nums[..nums.len() - 1];
        assert_eq!(h.iter().map(|e| e.decision).collect::<Vec<_>>(), earlier[earlier.len().saturating_sub(15)..].to_vec());
        // each earlier observation is the engine's own at that decision
        let mine: Vec<&Eng> = g.decisions.iter().filter(|e| e.seat as usize == seat).collect();
        for e in &h {
            let x = mine.iter().find(|x| asked_before(&g, seat, x.steps + 1) as u64 == e.decision).expect("an engine decision");
            assert!(differing(&e.obs, &x.obs).is_empty(), "history decision {}", e.decision);
        }
        assert_eq!(v.history(seat as u8, 0, 3, None).unwrap().len(), 3.min(earlier.len()));
        assert!(v.history(seat as u8, 0, 100, Some(2)).unwrap().iter().all(|e| e.decision < 2));
        assert!(v.history(1 - seat as u8, 0, 100, None).unwrap().is_empty());
        assert!(v.history(seat as u8, 5, 1, None).is_err());
    }

    /// A decision whose seat has one legal pair is refused by name, and the history leaves it out.
    #[test]
    fn a_decision_with_one_pair_is_refused() {
        let (pool, rs) = (pool(), rs());
        let (mut refused, mut later, mut asked) = (0, 0, 0);
        for s in 600..760u64 {
            let Some(g) = engine_game(&pool, s, HpMode::Exact) else { continue };
            for seat in 0..2 {
                let nums = numbers(&g, seat);
                for k in 0..asked_all(&g, seat) as u64 {
                    let c = call(&g, &rs, seat, k as usize);
                    let p = prepare(&c).expect("prepare");
                    let tv = true_version(&g, 1 - seat);
                    if nums.contains(&k) {
                        // asked by the engine: two pairs or more, not refused
                        let v = assemble(&c, &p, vec![tv], None, None, [0; 6]).unwrap_or_else(|e| panic!("seed {} seat {} decision {}: {}", s, seat, k, e));
                        assert!(v.masked[0].iter().filter(|x| **x).count() >= 2);
                        asked += 1;
                        continue;
                    }
                    // the reader asks it, the engine does not: refused, and the true sheets give one legal pair
                    assert_eq!(true_pairs(&g, &p, &tv, seat, &rs), 1, "seed {} seat {} decision {}", s, seat, k);
                    let err = assemble(&c, &p, vec![tv], None, None, [0; 6]).err().expect("refused");
                    assert!(is_single_pair(&err), "{}", err);
                    refused += 1;
                    // a later decision the engine asked: its history skips this one
                    if let Some(&j) = nums.iter().find(|&&j| j > k) {
                        let c = call(&g, &rs, seat, j as usize);
                        let p = prepare(&c).expect("prepare");
                        let v = assemble(&c, &p, vec![true_version(&g, 1 - seat)], None, None, [0; 6]).expect("assemble");
                        let ids: Vec<u64> = v.replays[0].history.iter().map(|e| e.decision).collect();
                        assert!(!ids.contains(&k), "seed {} seat {}: decision {} in the history", s, seat, k);
                        assert_eq!(ids, nums.iter().copied().filter(|&x| x < j).collect::<Vec<_>>());
                        later += 1;
                    }
                }
            }
            if refused >= 3 && later >= 1 {
                break;
            }
        }
        assert!(refused >= 3 && later >= 1 && asked >= 1, "{} refused, {} later, {} asked", refused, later, asked);
        // a given mask that leaves one pair is refused the same way
        let g = (600..700).find_map(|s| engine_game(&pool, s, HpMode::Exact)).expect("a game");
        let seat = g.decisions[0].seat as usize;
        let k = asked_before(&g, seat, g.decisions[0].steps + 1);
        let mut c = call(&g, &rs, seat, k);
        let p = prepare(&c).expect("prepare");
        let own = *assemble(&c, &p, vec![true_version(&g, 1 - seat)], None, None, [0; 6]).expect("assemble").masked[0];
        let first = (0..N_PAIRS).find(|&x| own[x]).unwrap();
        let mut one = [[0u8; 45]; 45];
        one[first / 45][first % 45] = 1;
        c.own_options = Some(one);
        let err = assemble(&c, &p, vec![true_version(&g, 1 - seat)], None, None, [0; 6]).err().expect("refused");
        assert!(is_single_pair(&err), "{}", err);
        // versions_for refuses it before the draw: the reason alone, no version named
        assert_eq!(versions_for(&c, &VersionTables::default()).err(), Some(single_pair_error()));
        // a given mask of two pairs where the version allows one: the version is dropped, not the call refused
        // as single_pair; with no version left the call is refused by its own name
        let other = (0..N_PAIRS).find(|&x| !own[x]).unwrap();
        one[other / 45][other % 45] = 1;
        c.own_options = Some(one);
        let err = assemble(&c, &p, vec![true_version(&g, 1 - seat), true_version(&g, 1 - seat)], None, None, [0; 6]).err().expect("refused");
        assert!(!is_single_pair(&err) && err.contains("no_version_left") && err.contains("2 dropped"), "{}", err);
        // a given mask the version keeps two pairs of: nothing dropped
        let second = (0..N_PAIRS).filter(|&x| own[x]).nth(1).unwrap();
        one[other / 45][other % 45] = 0;
        one[second / 45][second % 45] = 1;
        c.own_options = Some(one);
        let v = assemble(&c, &p, vec![true_version(&g, 1 - seat)], None, None, [0; 6]).expect("assemble");
        assert_eq!((v.len(), v.versions_dropped_single_pair), (1, 0));
    }

    /// Our seat's legal pairs at decision `p` under the true sheets of both sides.
    fn true_pairs(g: &Game, p: &Prepared, tv: &Version, seat: usize, rs: &Ruleset) -> usize {
        let o = orders(p, std::slice::from_ref(tv)).expect("orders");
        let steps = follow_steps(&p.lines, o[0].0, o[0].1).expect("the reader");
        let r = replay(&steps, o[0].0, [&g.teams[0], &g.teams[1]], seat, &rs.overrides).expect("replay");
        layout::pair_mask(&r.state.doubles_options()[seat]).iter().filter(|x| **x).count()
    }

    fn trap_team(base: &[MonSpec; 6]) -> [MonSpec; 6] {
        let mut t = *base;
        for m in t.iter_mut() {
            m.ability = AbilityId::from_id(&to_id("Shadow Tag")).expect("an ability");
        }
        t
    }

    #[test]
    fn a_given_mask_only_takes_pairs_away_and_act_is_refused_at_a_turn() {
        let (pool, rs) = (pool(), rs());
        // a made-up guess whose members all hold a trapping ability, with a mask that allows every pair: the
        // switches the guessed State refuses are not offered and are counted as lost
        let mut found = None;
        'outer: for s in 700..760u64 {
            let Some(g) = engine_game(&pool, s, HpMode::Exact) else { continue };
            for e in g.decisions.iter().filter(|e| e.kind == DKind::Turn) {
                let seat = e.seat as usize;
                let k = asked_before(&g, seat, e.steps + 1);
                let mut c = call(&g, &rs, seat, k);
                let p = prepare(&c).expect("prepare");
                let own = *assemble(&c, &p, vec![true_version(&g, 1 - seat)], None, None, [0; 6]).expect("assemble").masked[0];
                let mut trap = true_version(&g, 1 - seat);
                trap.builds = trap_team(&trap.builds);
                c.own_options = Some([[1u8; 45]; 45]);
                let v = match assemble(&c, &p, vec![trap], None, None, [0; 6]) {
                    Ok(v) => v,
                    // the guessed trap leaves one pair: refused by name
                    Err(e) if is_single_pair(&e) => continue,
                    Err(e) => panic!("assemble: {}", e),
                };
                let set = *v.masked[0];
                assert_eq!(v.lost[0], (0..N_PAIRS).filter(|&x| !set[x]).count() as u32);
                let obs = observe(&v, None);
                let (o, en) = obs.get(0);
                assert!(o.pair_mask.as_flattened().iter().zip(set.iter()).all(|(a, b)| (*a != 0) == *b));
                // a version that is made has two pairs or more, so a decision
                assert!(set.iter().filter(|x| **x).count() >= 2);
                assert_eq!(en.has_decision, 1);
                if (0..N_PAIRS).any(|x| own[x] && !set[x]) {
                    found = Some((g, seat, k));
                    break 'outer;
                }
            }
        }
        let (g, seat, k) = found.expect("a decision where the guessed trap takes a switch away");
        let c0 = call(&g, &rs, seat, k);
        let p = prepare(&c0).expect("prepare");
        let own = *assemble(&c0, &p, vec![true_version(&g, 1 - seat)], None, None, [0; 6]).expect("assemble").masked[0];
        let mut allow = [[1u8; 45]; 45];
        // a mask that takes one legal pair away: absent from pair_mask, refused by expand
        let first = (0..N_PAIRS).find(|&x| own[x]).unwrap();
        allow[first / 45][first % 45] = 0;
        let mut c2 = c0.clone();
        c2.own_options = Some(allow);
        let mut v2 = assemble(&c2, &p, vec![true_version(&g, 1 - seat)], None, None, [0; 6]).expect("assemble");
        assert!(!v2.masked[0][first]);
        let (o2, _) = observe(&v2, Some(seat as u8)).get(0);
        assert_eq!(o2.pair_mask[first / 45][first % 45], 0);
        let other = 1 - seat;
        let theirs = layout::pair_mask(&v2.cells.slot(0).truth[other]);
        let t1 = (0..N_PAIRS).find(|&x| theirs[x]).unwrap_or(0) as i32;
        let mut p0 = vec![first as i32];
        let mut p1 = vec![t1];
        if seat == 1 {
            std::mem::swap(&mut p0, &mut p1);
        }
        let err = v2.expand(&p0, &p1, 1, 1, 3).err().expect("refused");
        assert!(err.contains("not offered"), "{}", err);
        // act at a turn decision is refused
        let err = v2.act(&[first as i32]).err().expect("refused");
        assert!(err.contains("through expand"), "{}", err);
        // an empty masked set is an error at construction
        let mut c3 = c0.clone();
        c3.own_options = Some([[0u8; 45]; 45]);
        assert!(assemble(&c3, &p, vec![true_version(&g, 1 - seat)], None, None, [0; 6]).is_err());
    }

    #[test]
    fn versions_play_one_turn_and_replaces_without_problems() {
        let (pool, rs) = (pool(), rs());
        let tables = VersionTables::default();
        let (mut played, mut replaced) = (0, 0);
        for s in 800..815u64 {
            let Some(g) = engine_game(&pool, s, HpMode::Public) else { continue };
            for e in g.decisions.iter().step_by(3) {
                let seat = e.seat as usize;
                let k = asked_before(&g, seat, e.steps + 1);
                let mut c = call(&g, &rs, seat, k);
                c.opts = parse_options("versions=8", Some(8)).unwrap();
                let mut v = match versions_for(&c, &tables) {
                    Ok(v) => v,
                    Err(x) if x.contains("leads") => continue,
                    Err(x) => panic!("seed {}: {}", s, x),
                };
                let fours: std::collections::BTreeSet<[u8; 4]> = v.list.iter().map(|x| x.four.0).collect();
                assert_eq!(v.len(), fours.len(), "with no table every four gets one version");
                assert!((v.weights.iter().map(|&w| w as f64).sum::<f64>() - 1.0).abs() < 1e-5);
                let o = observe(&v, None);
                for r in 0..v.len() {
                    let (x, en) = o.get(r);
                    check(x.view(), &en).expect("the open check");
                }
                if e.kind == DKind::Turn {
                    let n = v.len();
                    let first = |m: [bool; N_PAIRS]| (0..N_PAIRS).find(|&x| m[x]).unwrap() as i32;
                    let p0: Vec<i32> = (0..n).map(|r| if seat == 0 { first(v.pair_set(r)) } else { first(layout::pair_mask(&v.cells.slot(r).truth[0])) }).collect();
                    let p1: Vec<i32> = (0..n).map(|r| if seat == 1 { first(v.pair_set(r)) } else { first(layout::pair_mask(&v.cells.slot(r).truth[1])) }).collect();
                    let child = v.expand(&p0, &p1, 1, 1, 5).expect("expand");
                    let cc = &child.counters().counters;
                    assert_eq!((cc.panics, cc.engine_errors), (0, 0), "seed {}", s);
                    played += 1;
                } else {
                    for _ in 0..6 {
                        let acts: Vec<i32> = (0..v.len())
                            .map(|r| {
                                if v.cells.done()[r] != 0 || v.cells.pending(r).1 != 2 {
                                    return -1;
                                }
                                let m = v.pair_set(r);
                                (0..N_PAIRS).find(|&x| m[x]).map_or(-1, |x| x as i32)
                            })
                            .collect();
                        if acts.iter().all(|&a| a < 0) {
                            break;
                        }
                        v.act(&acts).expect("act");
                    }
                    let cc = &v.cells.counters().counters;
                    assert_eq!((cc.panics, cc.engine_errors), (0, 0), "seed {}", s);
                    replaced += 1;
                }
            }
        }
        assert!(played > 10 && replaced > 0, "turns {} replaces {}", played, replaced);
    }

    #[test]
    fn the_options_and_the_errors() {
        assert_eq!(parse_options("", None).unwrap(), Opts::default());
        let o = parse_options("four=pair, lead=0 clause=0,fix=0,versions=16", None).unwrap();
        assert_eq!((o.versions, o.lead, o.clause, o.fix), (16, false, false, false));
        assert!(parse_options("versions=16", Some(8)).is_err());
        assert_eq!(parse_options("versions=16", Some(16)).unwrap().versions, 16);
        assert!(parse_options("four=three", None).is_err());
        assert!(parse_options("speed=1", None).is_err());
        let (pool, rs) = (pool(), rs());
        let g = (900..1000).find_map(|s| engine_game(&pool, s, HpMode::Public)).expect("a game");
        let mut c = call(&g, &rs, 0, 0);
        let mut bad = g.teams[0];
        bad[2].nmoves = 0;
        c.own_team = &bad;
        assert!(prepare(&c).err().unwrap().contains("full set"));
        let c = call(&g, &rs, 0, 10_000);
        assert!(prepare(&c).err().unwrap().contains("decision"));
        let short: Vec<String> = g.lines.iter().take_while(|l| !l.starts_with("|switch")).cloned().collect();
        let c = VersionsCall { lines: &short, decision: None, ..call(&g, &rs, 0, 0) };
        assert!(prepare(&c).is_err());
    }
}

/// Versions as games, further: the history's cap, the slot's own picks and end rule, a version played to its
/// end, and the kept replays (bounded by bytes, keyed by the ruleset's overrides too).
mod slots_bounds {
    use super::slots::{engine_game, numbers, Game};
    use cg_engine::sim::data::MoveId;
    use env::complete::BuildKind;
    use env::doubles::versions::draw::{Opts, Version};
    use env::doubles::versions::fours::Four;
    use env::doubles::versions::slot::call::{assemble, orders, prepare, versions_for, VersionTables, VersionsCall, HISTORY_MAX};
    use env::doubles::versions::slot::track::{kept_bytes, VersionCache, CACHE_BYTES};
    use env::doubles::versions::slot::{follow_steps, from_version, replay, VersionParts};
    use env::doubles::{layout, DConfig, DCounters, DCtx, DKind, N_PAIRS};
    use env::ruleset::{Ruleset, DEFAULT_DOUBLES};
    use env::teams::{read_file, TeamPool};
    use ingest::line::parse;
    use ingest::write::HpMode;
    use std::sync::{Arc, Mutex};

    fn rs() -> Ruleset {
        Ruleset::load(DEFAULT_DOUBLES).expect("the doubles ruleset")
    }

    fn pool() -> Arc<TeamPool> {
        let text = read_file(&format!("{}/../python/champions_gym/data/teams_doubles.json", env!("CARGO_MANIFEST_DIR"))).expect("teams file");
        Arc::new(TeamPool::read_under(&text, Some(Arc::new(rs()))).expect("teams"))
    }


    fn call<'a>(g: &'a Game, rs: &'a Ruleset, seat: usize, k: usize) -> VersionsCall<'a> {
        VersionsCall {
            lines: &g.lines,
            seat: seat as u8,
            ruleset: rs,
            own_team: &g.teams[seat],
            decision: Some(k),
            own_four: Some(g.picks[seat]),
            own_options: None,
            opts: Opts::default(),
            episode: 7,
            key: 99,
            threads: 1,
        }
    }

    fn true_version(g: &Game, other: usize) -> Version {
        let mut f = g.picks[other];
        f.sort_unstable();
        Version {
            four: Four(f),
            draw: 0,
            weight: 1.0,
            builds: g.teams[other],
            kinds: [BuildKind::Given; 6],
            passed_over: [[0; 5]; 6],
            matched: Vec::new(),
            replaced: [None; 6],
            topped: [false; 6],
            clause_broken: false,
            shared: [false; 6],
        }
    }

    /// A game and a seat the engine asked more than `n` times, with the reader's numbers of those decisions.
    fn long_game(pool: &TeamPool, n: usize) -> (Game, usize, Vec<u64>) {
        for s in 2000..2600u64 {
            let Some(g) = engine_game(pool, s, HpMode::Exact) else { continue };
            for seat in 0..2 {
                let nums = numbers(&g, seat);
                if nums.len() > n {
                    return (g, seat, nums);
                }
            }
        }
        panic!("no game asks a seat more than {} times", n);
    }

    #[test]
    fn history_gives_at_most_fifteen_earlier_decisions() {
        assert_eq!(HISTORY_MAX, 15);
        let (pool, rs) = (pool(), rs());
        let (g, seat, nums) = long_game(&pool, 18);
        // the seat's last decision the engine asked; the earlier ones (a decision with one pair left out) above
        // fifteen
        let k = *nums.last().unwrap();
        let earlier = &nums[..nums.len() - 1];
        let c = call(&g, &rs, seat, k as usize);
        let p = prepare(&c).expect("prepare");
        let v = assemble(&c, &p, vec![true_version(&g, 1 - seat)], None, None, [0; 6]).expect("assemble");
        let ids = |h: Vec<&env::doubles::versions::slot::HistEntry>| h.iter().map(|e| e.decision).collect::<Vec<u64>>();
        assert_eq!(ids(v.replays[0].history.iter().collect()), earlier.to_vec(), "the replay keeps every earlier decision");
        let last = |below: u64, n: usize| {
            let x: Vec<u64> = earlier.iter().copied().filter(|&d| d < below).collect();
            x[x.len().saturating_sub(n)..].to_vec()
        };
        assert_eq!(ids(v.history(seat as u8, 0, 100, None).unwrap()), last(k, 15));
        assert_eq!(ids(v.history(seat as u8, 0, 16, None).unwrap()).len(), 15);
        assert_eq!(ids(v.history(seat as u8, 0, 4, None).unwrap()), last(k, 4));
        assert_eq!(ids(v.history(seat as u8, 0, 0, None).unwrap()), Vec::<u64>::new());
        let below = k - 1;
        assert_eq!(ids(v.history(seat as u8, 0, 100, Some(below as i64)).unwrap()), last(below, 15));
        assert_eq!(ids(v.history(seat as u8, 0, 3, Some(2)).unwrap()), last(2, 3));
    }

    #[test]
    fn the_slot_holds_the_versions_picks_and_keeps_its_end() {
        let (pool, rs) = (pool(), rs());
        let g = (3000..3100).find_map(|s| engine_game(&pool, s, HpMode::Exact).filter(|g| g.decisions.len() > 6)).expect("a game");
        let seat = g.decisions[4].seat as usize;
        let k = 1;
        let c = call(&g, &rs, seat, k);
        let p = prepare(&c).expect("prepare");
        let list = vec![true_version(&g, 1 - seat)];
        let o = orders(&p, &list).expect("orders");
        assert_ne!(o[0].0[0], o[0].0[1], "the two sides' orders differ in this game");
        let steps = follow_steps(&p.lines, o[0].0, o[0].1).expect("the reader");
        let sheets = [g.teams[0], g.teams[1]];
        let r = replay(&steps, o[0].0, [&sheets[0], &sheets[1]], seat, &rs.overrides).expect("replay");
        let (cfg, tp) = (DConfig::default(), TeamPool::default());
        let mut counters = DCounters::default();
        let mut cx = DCtx { cfg: &cfg, pool: &tp, c: &mut counters };
        let parts = VersionParts {
            state: r.state,
            rosters: sheets,
            team_ids: [0, 1],
            picks: o[0].0,
            views: r.views,
            open_views: r.open_views,
            ours: seat as u8,
            kind: r.kind,
            ours_mask: None,
            rows: r.rows.clone(),
            episode: 7,
            episode_seed: 11,
            decision: r.decision,
            steps: r.steps,
        };
        let s = from_version(&mut cx, parts).expect("from_version");
        assert!(s.keep_end && !s.ended && !s.in_preview && !s.fresh);
        assert_eq!(s.picks, [Some(o[0].0[0]), Some(o[0].0[1])]);
        assert_eq!((s.decision, s.asked_in_game, s.pending.seat as usize), (k as u64, k as u64 + 1, seat));
        // every drawn version's slot holds its own picks, by seat
        let v = versions_for(&c, &VersionTables::default()).expect("versions");
        let o = orders(&p, &v.list).expect("orders");
        for r in 0..v.len() {
            assert_eq!(v.cells.slot(r).picks, [Some(o[r].0[0]), Some(o[r].0[1])], "version {}", r);
        }
    }

    #[test]
    fn a_version_plays_to_the_end_of_its_game() {
        let (pool, rs) = (pool(), rs());
        let tables = VersionTables::default();
        let mut ended = 0;
        for s in 3100..3110u64 {
            let Some(g) = engine_game(&pool, s, HpMode::Public) else { continue };
            let Some(e) = g.decisions.iter().skip(2).find(|e| e.kind == DKind::Turn) else { continue };
            let seat = e.seat as usize;
            let lines: Vec<_> = g.lines.iter().map(|l| parse(l).unwrap()).collect();
            let steps = follow_steps(&lines, g.picks, [false; 2]).expect("the reader");
            let k = (1..(e.steps + 1).min(steps.len())).filter(|&j| steps[j].decision.as_ref().is_some_and(|d| d.asked[seat])).count();
            let v = match versions_for(&call(&g, &rs, seat, k), &tables) {
                Ok(v) => v,
                Err(x) if x.contains("leads") => continue,
                Err(x) => panic!("seed {}: {}", s, x),
            };
            let n = v.len();
            let first = |m: [bool; N_PAIRS]| (0..N_PAIRS).find(|&x| m[x]).map_or(-1, |x| x as i32);
            let pairs = |w: usize| -> Vec<i32> { (0..n).map(|r| if w == seat { first(v.pair_set(r)) } else { first(layout::pair_mask(&v.cells.slot(r).truth[w])) }).collect() };
            let mut child = v.expand(&pairs(0), &pairs(1), 1, 1, 5).expect("expand");
            for _ in 0..2000 {
                if child.done().iter().all(|&d| d != 0) {
                    break;
                }
                let acts: Vec<i32> = (0..child.len())
                    .map(|c| {
                        if child.done()[c] != 0 {
                            return -1;
                        }
                        let x = child.slot(c);
                        first(layout::pair_mask(&x.truth[x.pending.seat as usize]))
                    })
                    .collect();
                child.act(&acts).expect("act");
            }
            let cc = &child.counters().counters;
            assert_eq!((cc.panics, cc.engine_errors), (0, 0), "seed {}", s);
            for c in 0..child.len() {
                let x = child.slot(c);
                assert_eq!(child.done()[c], 1, "seed {} cell {} not finished", s, c);
                assert!((-1..=1).contains(&child.winner()[c]));
                assert_eq!(child.pending(c).1, 255);
                // the game is kept, not restarted
                assert_eq!((x.episode, x.draw_episode), (7, 7), "seed {} cell {}", s, c);
                if child.winner()[c] >= 0 {
                    assert!(x.state.ended && x.ended, "seed {} cell {}", s, c);
                    ended += 1;
                }
            }
        }
        assert!(ended > 5, "{} versions played to a winner", ended);
    }

    #[test]
    fn the_kept_replays_are_bounded_by_bytes_and_drop_a_battles_older_line_counts() {
        let (pool, rs) = (pool(), rs());
        let g = (3200..3300).find_map(|s| engine_game(&pool, s, HpMode::Exact).filter(|g| g.decisions.len() > 6)).expect("a game");
        let seat = g.decisions[3].seat as usize;
        let c = call(&g, &rs, seat, 1);
        let p = prepare(&c).expect("prepare");
        let v = assemble(&c, &p, vec![true_version(&g, 1 - seat)], None, None, [0; 6]).expect("assemble");
        let r = v.replays[0].clone();
        let b = kept_bytes(&r);
        assert!(b >= std::mem::size_of::<obs::doubles::open::DOpen>() * r.history.len());
        assert_eq!(VersionCache::new().bytes(), 0);
        assert!(CACHE_BYTES >= 64 << 20);
        let mut k = VersionCache::with_cap(3 * b + b / 2);
        k.put((1, 0), 10, 100, r.clone());
        k.put((1, 0), 11, 100, r.clone());
        k.put((2, 0), 12, 50, r.clone());
        assert_eq!((k.len(), k.bytes()), (3, 3 * b));
        // over the cap: the oldest goes
        k.put((3, 0), 13, 50, r.clone());
        assert_eq!((k.len(), k.bytes()), (3, 3 * b));
        assert!(k.get((1, 0), 10, 100).is_none());
        assert!(k.get((1, 0), 11, 100).is_some());
        // more lines of battle 1: its replays at fewer lines go, the other battles' stay
        k.put((1, 0), 14, 120, r.clone());
        assert!(k.get((1, 0), 11, 100).is_none());
        assert!(k.get((2, 0), 12, 50).is_some() && k.get((3, 0), 13, 50).is_some() && k.get((1, 0), 14, 120).is_some());
        assert_eq!((k.len(), k.bytes()), (3, 3 * b));
        // the same key again replaces, it does not count twice
        k.put((1, 0), 14, 120, r.clone());
        assert_eq!((k.len(), k.bytes()), (3, 3 * b));
        for i in 0..50u64 {
            k.put((10 + i, 1), 100 + i, 40, r.clone());
            assert!(k.bytes() <= 3 * b + b / 2 && k.len() <= 3);
        }
    }

    #[test]
    fn a_ruleset_with_other_overrides_is_never_a_hit() {
        let (pool, rs) = (pool(), rs());
        let g = (3300..3400).find_map(|s| engine_game(&pool, s, HpMode::Exact).filter(|g| g.decisions.len() > 6)).expect("a game");
        let seat = g.decisions[3].seat as usize;
        let on_teams = |m: u16| g.teams.iter().flatten().any(|x| x.moves[..x.nmoves as usize].iter().any(|y| y.0 == m));
        let free = (1..2000u16).find(|&m| !on_teams(m) && rs.overrides.max_pp.iter().all(|x| x.0 .0 != m)).expect("a move on no team");
        let mut rs2 = rs.clone();
        rs2.overrides.max_pp.push((MoveId(free), 1));
        let cache = Mutex::new(VersionCache::new());
        let c = call(&g, &rs, seat, 1);
        let p = prepare(&c).expect("prepare");
        let tv = vec![true_version(&g, 1 - seat)];
        let a = assemble(&c, &p, tv.clone(), None, Some(&cache), [0; 6]).expect("assemble");
        assert_eq!(a.cache.hits, 0);
        let c2 = VersionsCall { ruleset: &rs2, ..c.clone() };
        let b = assemble(&c2, &p, tv.clone(), None, Some(&cache), [0; 6]).expect("assemble");
        assert_eq!((b.cache.hits, b.cache.misses), (0, 1), "another ruleset's overrides found kept");
        let again = assemble(&c, &p, tv, None, Some(&cache), [0; 6]).expect("assemble");
        assert_eq!(again.cache.hits, 1);
    }

    #[test]
    fn own_four_must_be_four_distinct_roster_indices() {
        let (pool, rs) = (pool(), rs());
        let g = (3400..3500).find_map(|s| engine_game(&pool, s, HpMode::Public)).expect("a game");
        let mut c = call(&g, &rs, 0, 0);
        c.own_four = Some([0, 0, 1, 2]);
        let e = prepare(&c).err().expect("refused");
        assert!(e.contains("own_four") && e.contains("repeats"), "{}", e);
        c.own_four = Some([0, 1, 2, 9]);
        let e = prepare(&c).err().expect("refused");
        assert!(e.contains("own_four") && e.contains("roster index"), "{}", e);
    }
}
