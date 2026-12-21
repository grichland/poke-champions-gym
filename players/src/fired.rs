//! How often each rule of a Player fired, for runners and tests. Counting never changes a choice.

/// The most rules one Player can count.
pub const MAX_RULES: usize = 40;

/// A Player's rule counters: `n[i]` counts firings of rule `names[i]`.
#[derive(Clone, Debug)]
pub struct Fired {
    /// Rule names, in the Player's rule order.
    pub names: &'static [&'static str],
    /// Firings per rule; entries past `names.len()` stay 0.
    pub n: [u64; MAX_RULES],
}

impl Fired {
    /// Zeroed counters for `names` (at most [`MAX_RULES`]; panics beyond).
    pub fn new(names: &'static [&'static str]) -> Fired {
        assert!(names.len() <= MAX_RULES);
        Fired { names, n: [0; MAX_RULES] }
    }
    /// Counts one firing of rule `i`.
    #[inline]
    pub fn hit(&mut self, i: usize) {
        self.n[i] += 1;
    }
    /// Firings of the rule called `name` (0 for an unknown name).
    pub fn get(&self, name: &str) -> u64 {
        self.names.iter().position(|x| *x == name).map_or(0, |i| self.n[i])
    }
    /// Every rule with its count, in rule order.
    pub fn list(&self) -> Vec<(&'static str, u64)> {
        self.names.iter().enumerate().map(|(i, s)| (*s, self.n[i])).collect()
    }
}
