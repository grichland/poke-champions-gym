//! Uniform over the mask (preview: over the 90 actions).

use super::view::DView;
use super::{Decision, DoublesPlayer};
use crate::Rng;

#[derive(Clone, Copy, Debug, Default)]
pub struct RandomDoubles;

impl DoublesPlayer for RandomDoubles {
    fn name(&self) -> &'static str {
        "random"
    }
    fn choose(&mut self, _v: &DView, d: &Decision, rng: &mut Rng) -> u16 {
        let n = d.legal().count();
        if n == 0 {
            return 0;
        }
        d.legal().nth(rng.below(n)).unwrap_or(0)
    }
}
