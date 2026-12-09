//! The percent form of HP in a public log, the HP values a shown percent allows, and the fill rule.
//!
//! Showdown's Champions rule (`Pokemon.getHealth`): `0 fnt` at 0 HP; otherwise
//! `max(1, floor(100 * hp / maxhp))` as `N/100`, with a colour letter at exactly 20 (`y` when
//! `5 * hp > maxhp`, else `r`) and at exactly 50 (`g` when `2 * hp > maxhp`, else `y`). Showdown divides in
//! floating point and floors; the integer division here gives the same value for every HP and maximum a `u16`
//! holds (the error of one rounded division is far below the 1/maxhp gap to the next whole number; a test
//! checks every maximum at both sides of every step of the floor).

use crate::line::Hp;

/// The public form of `hp` out of `maxhp`.
pub fn public(hp: u16, maxhp: u16) -> Hp {
    if hp == 0 {
        return Hp::Fainted;
    }
    let (h, m) = (hp as u32, maxhp.max(1) as u32);
    let v = (100 * h / m).max(1);
    let color = match v {
        20 => Some(if h * 5 > m { 'y' } else { 'r' }),
        50 => Some(if h * 2 > m { 'g' } else { 'y' }),
        _ => None,
    };
    Hp::Value { hp: v as u16, max: 100, color }
}

/// The HP values in `1..=maxhp` that show percent `v` with colour `color`, as an inclusive range; `None` when
/// no value shows it (a `20r` with `maxhp` not divisible by 5, a `50y` with an odd `maxhp`, or a colour the
/// rule never prints). A 20 or 50 with no colour letter (a reader that cannot see it) allows the values of
/// both colours.
pub fn values(v: u16, color: Option<char>, maxhp: u16) -> Option<(u16, u16)> {
    let m = maxhp as u32;
    let v = v as u32;
    if m == 0 || v == 0 || v > 100 {
        return None;
    }
    let mut lo = if v == 1 { 1 } else { (v * m + 99) / 100 };
    let mut hi = ((v + 1) * m + 99) / 100 - 1;
    hi = hi.min(m);
    match (v, color) {
        (20, Some('y')) => lo = lo.max(m / 5 + 1),
        (20, Some('r')) => hi = hi.min(m / 5),
        (50, Some('g')) => lo = lo.max(m / 2 + 1),
        (50, Some('y')) => hi = hi.min(m / 2),
        (_, None) => {}
        _ => return None,
    }
    if lo > hi {
        return None;
    }
    Some((lo as u16, hi as u16))
}

/// The exact HP to put in for a shown percent: the lower middle of the values that show it; when none does
/// for this `maxhp` (the guessed build does not match), the nearest HP below the exact point of the colour
/// (`floor(maxhp / 5)` at 20, `floor(maxhp / 2)` at 50), and otherwise the nearest value the rule allows.
pub fn fill(v: u16, color: Option<char>, maxhp: u16) -> u16 {
    if let Some((lo, hi)) = values(v, color, maxhp) {
        return lo + (hi - lo) / 2;
    }
    let m = maxhp as u32;
    let x = match v {
        20 => m / 5,
        50 => m / 2,
        _ => (v as u32 * m / 100).clamp(1, m.max(1)),
    };
    x.max(1) as u16
}

/// The fill of `fill` was a fallback (no HP of this build shows the value): counted by the tools.
pub fn fill_is_empty(v: u16, color: Option<char>, maxhp: u16) -> bool {
    values(v, color, maxhp).is_none()
}

/// A protocol line with the colour letter of every HP field taken out (`20/100y` reads `20/100`), as a reader
/// that cannot see the colour sends it. Other fields are left as they are.
pub fn strip_colour(line: &str) -> String {
    let field = |f: &str| -> String {
        let (num, rest) = f.split_once(' ').map_or((f, None), |(a, b)| (a, Some(b)));
        let Some((hp, max)) = num.split_once('/') else { return f.to_string() };
        let mut cs = max.chars();
        let last = cs.next_back();
        let digits = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
        match last {
            Some('r' | 'y' | 'g') if digits(hp) && digits(cs.as_str()) => {
                let bare = format!("{}/{}", hp, cs.as_str());
                rest.map_or(bare.clone(), |r| format!("{} {}", bare, r))
            }
            _ => f.to_string(),
        }
    };
    line.split('|').map(field).collect::<Vec<_>>().join("|")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(hp: u16, m: u16) -> (u16, Option<char>) {
        match public(hp, m) {
            Hp::Value { hp, color, .. } => (hp, color),
            Hp::Fainted => (0, None),
        }
    }

    #[test]
    fn integer_division_matches_floating() {
        let float = |h: u32, m: u32| (100.0 * h as f64 / m as f64).floor() as u32;
        for m in 1u32..=1200 {
            for h in 1..=m {
                assert_eq!(float(h, m), 100 * h / m, "{} / {}", h, m);
            }
        }
        // every maximum a u16 holds: both floors are monotone in h, so agreeing on both sides of every step
        // of the integer floor means agreeing everywhere
        for m in 1u32..=u16::MAX as u32 {
            for v in 1..=100u32 {
                let first = (v * m + 99) / 100;
                for h in [first.saturating_sub(1), first] {
                    if (1..=m).contains(&h) {
                        assert_eq!(float(h, m), 100 * h / m, "{} / {}", h, m);
                    }
                }
            }
        }
    }

    #[test]
    fn faint_and_minimum() {
        assert_eq!(public(0, 200), Hp::Fainted);
        assert_eq!(shown(1, 400), (1, None));
        assert_eq!(shown(200, 200), (100, None));
        assert_eq!(shown(199, 200), (99, None));
    }

    #[test]
    fn colours() {
        assert_eq!(shown(40, 200), (20, Some('r')));
        assert_eq!(shown(41, 200), (20, Some('y')));
        assert_eq!(shown(100, 200), (50, Some('y')));
        assert_eq!(shown(101, 200), (50, Some('g')));
        assert_eq!(shown(33, 161), (20, Some('y')));
        assert_eq!(shown(80, 161), (49, None));
        assert_eq!(shown(81, 161), (50, Some('g')));
    }

    #[test]
    fn a_tenth_shows_90() {
        for m in 120..=360u16 {
            assert_eq!(shown(m - m / 10, m), (90, None), "{}", m);
        }
    }

    /// A sixth shows 83 for every maximum from 120 to 360 but 125: 125 - 20 = 105 is exactly 84%.
    #[test]
    fn a_sixth_shows_83() {
        for m in 120..=360u16 {
            let want = if m == 125 { 84 } else { 83 };
            assert_eq!(shown(m - m / 6, m), (want, None), "{}", m);
        }
    }

    #[test]
    fn a_sixteenth_shows_93_or_94() {
        for m in 120..=360u16 {
            let (v, c) = shown(m - m / 16, m);
            assert!(v == 93 || v == 94, "{}", m);
            assert_eq!(c, None);
        }
    }

    #[test]
    fn an_eighth_shows_87_or_88() {
        for m in 120..=360u16 {
            let (v, _) = shown(m - m / 8, m);
            assert!(v == 87 || v == 88, "{}", m);
        }
    }

    #[test]
    fn a_quarter_shows_75() {
        for m in 120..=360u16 {
            assert_eq!(shown(m - m / 4, m), (75, None), "{}", m);
        }
    }

    #[test]
    fn half_of_an_odd_max_rounded_up_shows_49() {
        for m in (121..=361u16).step_by(2) {
            assert_eq!(shown(m - (m + 1) / 2, m), (49, None), "{}", m);
        }
    }

    #[test]
    fn plain_20_and_50_never_print() {
        for m in 1..=1000u16 {
            for h in 1..=m {
                let (v, c) = shown(h, m);
                if v == 20 || v == 50 {
                    assert!(c.is_some(), "{} / {}", h, m);
                } else {
                    assert!(c.is_none());
                }
            }
        }
    }

    /// Every HP lies in the set of the value it shows, and the set is exactly the HPs that show it.
    #[test]
    fn sets_are_exact() {
        for m in 1..=700u16 {
            let mut by: std::collections::HashMap<(u16, Option<char>), Vec<u16>> = Default::default();
            for h in 1..=m {
                by.entry(shown(h, m)).or_default().push(h);
            }
            for ((v, c), hs) in &by {
                let (lo, hi) = values(*v, *c, m).expect("set");
                assert_eq!((lo, hi), (hs[0], *hs.last().unwrap()), "{}{:?} of {}", v, c, m);
                assert_eq!(hs.len() as u16, hi - lo + 1);
                let f = fill(*v, *c, m);
                assert_eq!(f, lo + (hi - lo) / 2);
                assert_eq!(shown(f, m), (*v, *c));
            }
        }
    }

    #[test]
    fn set_bounds() {
        // v = 1 starts at 1
        assert_eq!(values(1, None, 300), Some((1, 5)));
        // 20y and 50g start past the exact point; 20r and 50y are the exact point
        assert_eq!(values(20, Some('r'), 200), Some((40, 40)));
        assert_eq!(values(20, Some('y'), 200), Some((41, 41)));
        assert_eq!(values(50, Some('y'), 200), Some((100, 100)));
        assert_eq!(values(50, Some('g'), 200), Some((101, 101)));
        assert_eq!(values(100, None, 200), Some((200, 200)));
        // a colour letter the rule never prints at 20 or 50
        assert_eq!(values(20, Some('g'), 200), None);
        assert_eq!(values(50, Some('r'), 200), None);
    }

    #[test]
    fn no_colour_at_20_and_50_is_the_union_of_both() {
        for m in 100u16..=400 {
            for v in [20u16, 50] {
                let (a, b) = if v == 20 { ('r', 'y') } else { ('y', 'g') };
                let lo = values(v, Some(a), m).or(values(v, Some(b), m)).unwrap().0;
                let hi = values(v, Some(b), m).or(values(v, Some(a), m)).unwrap().1;
                assert_eq!(values(v, None, m), Some((lo, hi)), "{} {}", v, m);
                // every HP that shows the percent with either colour is allowed, and no other
                for h in 1..=m {
                    let Hp::Value { hp, color, .. } = public(h, m) else { continue };
                    let inside = (lo..=hi).contains(&h);
                    assert_eq!(hp == v && color.is_some(), inside, "{} {} {}", v, m, h);
                }
                // the fill is the middle of the union, never the top of the lower colour's values
                assert_eq!(fill(v, None, m), lo + (hi - lo) / 2);
                assert!(!fill_is_empty(v, None, m));
            }
        }
    }

    #[test]
    fn empty_sets_fill_below_the_exact_point() {
        // 20r with a maximum not divisible by 5
        assert!(fill_is_empty(20, Some('r'), 161));
        assert_eq!(fill(20, Some('r'), 161), 32);
        // 50y with an odd maximum
        assert!(fill_is_empty(50, Some('y'), 161));
        assert_eq!(fill(50, Some('y'), 161), 80);
        assert!(!fill_is_empty(50, Some('y'), 160));
    }

    #[test]
    fn strip_colour_takes_out_the_letter_of_hp_fields_only() {
        assert_eq!(strip_colour("|-damage|p2a: Pikachu|20/100y"), "|-damage|p2a: Pikachu|20/100");
        assert_eq!(strip_colour("|switch|p1a: Mew|Mew, L50|50/100g par"), "|switch|p1a: Mew|Mew, L50|50/100 par");
        assert_eq!(strip_colour("|-heal|p1a: Mew|50/100r|[from] item: Leftovers"), "|-heal|p1a: Mew|50/100|[from] item: Leftovers");
        for same in ["|-damage|p2a: Pikachu|21/100", "|-damage|p2a: Pikachu|0 fnt", "|move|p1a: Mew|Psychic|p2a: Ditto", "|", "|-damage|p1a: Mew|120/341"] {
            assert_eq!(strip_colour(same), same);
        }
    }
}
