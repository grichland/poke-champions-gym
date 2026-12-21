//! `lookahead`'s rule masks (`env::masks`) on one Battle, for tests and comparisons.

use crate::view::PyBattle;
use battle::ReqKind;
use pyo3::prelude::*;

/// The rule masks at a request of `battle`: (the open actions, 11 entries 0/1: the legal mask less the closed
/// ones; the closed actions as (action, rule name)). `kind`: 1 turn, 2 replace (None: the Battle's own
/// request). `options`: lookahead's options, e.g. "rules=1" or "maxsame=2,nonull=1".
#[pyfunction(name = "rule_mask")]
#[pyo3(signature = (battle, kind = None, options = "rules=1"))]
fn rule_mask(battle: &PyBattle, kind: Option<u8>, options: &str) -> PyResult<(Vec<i64>, Vec<(usize, String)>)> {
    let cfg = env::lookahead::Config::check(&format!("lookahead@{}", options)).map_err(super::err)?;
    let k = match kind.unwrap_or(battle.kind) {
        1 => ReqKind::Turn,
        2 => ReqKind::Replace,
        x => return Err(super::err(format!("rule_mask: kind {} is not 1 (turn) or 2 (replace)", x))),
    };
    let (open, closed) = env::masks::open_mask(&cfg.rules, &battle.b, k);
    Ok((open.iter().map(|&x| x as i64).collect(), closed.into_iter().map(|(a, r)| (a, r.name().to_string())).collect()))
}

/// Registers this module's functions on `_cg`.
pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(rule_mask, m)?)?;
    Ok(())
}
