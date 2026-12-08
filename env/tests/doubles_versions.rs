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
