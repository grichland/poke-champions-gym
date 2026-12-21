//! Every built-in Player by name: the scripted ones of `players` and the ones that search on a
//! State built from their Battle (`lookahead`) or use that search for the endgame (the style
//! pilots, `style`), which live here because they need the environment.

use players::Player;

/// Every built-in name, in this order (`players::NAMES` first). A lookahead or style-pilot name may
/// carry options: `lookahead@depth=3,width=3,discount=0.9,worlds=3` (see
/// `lookahead::Config::check`), `pilot_stall@p_style=1.0,endgame=0,seed=7` (see `style::Config`). A
/// live Session reads a `:` before the `@` as module:attr; one after it (a builds file path) is
/// fine.
pub const NAMES: [&str; 18] = [
    "random",
    "max_damage",
    "tower",
    "best_matchup_max_damage",
    "disciplined",
    "endgame",
    "pilot_encore",
    "pilot_weather",
    "pilot_hazard",
    "pilot_priority",
    "lookahead",
    "pilot_stall",
    "pilot_pivot",
    "pilot_sweeper",
    "pilot_substitute",
    "pilot_status",
    "pilot_screens",
    "pilot_trickroom",
];

/// The error for a name that is no built-in player: the names, and that options follow `@` (two
/// turns of `lookahead` are `lookahead@depth=2`); for a lookahead name, the option refused and why.
pub fn unknown_name(name: &str) -> String {
    if name.split('@').next() == Some("lookahead") {
        if let Err(e) = lookahead_config(name) {
            return format!("no built-in player {:?}: {}", name, e);
        }
    }
    format!("no built-in player {:?} ({}; options follow '@', e.g. lookahead@depth=2 for a two-turn lookahead)", name, NAMES.join(", "))
}

/// A lookahead name's options, `sets` and `oracle` included (pool sets, oracle), or why they are
/// refused. `sets=` given (pool or fixed) or `oracle=1` selects one world unless `worlds` is given
/// too.
pub fn lookahead_config(name: &str) -> Result<(crate::lookahead::Config, bool, bool), String> {
    let (base, sets, oracle) = crate::sets::split_options(name).ok_or("sets takes pool or fixed, oracle takes 0 or 1")?;
    let mut c = crate::lookahead::Config::check(&base)?;
    let worlds_given = base.split_once('@').map_or(false, |(_, o)| o.split(',').any(|kv| kv.split_once('=').map_or(false, |(k, _)| k.trim() == "worlds")));
    if (sets.is_some() || oracle == Some(true)) && !worlds_given {
        for (name, given) in [("builds", c.builds.is_some()), ("brings", c.brings.is_some()), ("leads", c.leads.is_some())] {
            if given {
                return Err(format!("lookahead option {}: needs worlds=2 or more (sets= and oracle=1 select one world unless worlds is given)", name));
            }
        }
        c.worlds = 1;
    }
    let sets = sets.unwrap_or(false);
    if sets && c.worlds >= 2 {
        return Err("lookahead: worlds=2 or more draws builds from the pool's table itself; leave out sets=pool".into());
    }
    Ok((c, sets, oracle.unwrap_or(false)))
}

/// A built-in Player by name. Every name also takes `sets=pool|fixed` and `oracle=0|1`
/// (`sets::Derived`; off by default, so a name without them gives the plain Player); the style
/// pilots read them themselves, with `sets=pool` their default.
pub fn by_name(name: &str) -> Option<Box<dyn Player>> {
    if let Some(p) = crate::style::StylePilot::by_name(name) {
        return Some(Box::new(p));
    }
    if name.split('@').next() == Some("lookahead") {
        let (c, sets, oracle) = lookahead_config(name).ok()?;
        let inner: Box<dyn Player> = Box::new(crate::lookahead::LookaheadPlayer::new(c));
        return Some(if sets || oracle { Box::new(crate::sets::Derived::new(inner, sets, oracle)) } else { inner });
    }
    let (base, sets, oracle) = crate::sets::split_options(name)?;
    let inner = players::by_name(&base)?;
    match (sets.unwrap_or(false), oracle.unwrap_or(false)) {
        (false, false) => Some(inner),
        (s, o) => Some(Box::new(crate::sets::Derived::new(inner, s, o))),
    }
}

/// The opponent's truth as a Player reads it.
pub fn opp_truth(t: &obs::Truth<'_>) -> players::OppTruth {
    players::OppTruth { sets: *t.sets, brought: t.brought }
}

/// The opponent's truth for `seat` of a batch game (None during team preview).
pub fn slot_truth(s: &crate::batch::Slot, seat: usize) -> Option<players::OppTruth> {
    let o = 1 - seat;
    if s.in_preview {
        return None;
    }
    s.picks[o].map(|p| opp_truth(&obs::Truth::of(&s.rosters[o], p)))
}

/// A turn or replace decision: with the opponent's truth when the caller has it and the Player
/// reads it (`wants_truth`), else `choose_move`.
pub fn choose(p: &mut dyn Player, b: &battle::Battle, truth: Option<players::OppTruth>, kind: battle::ReqKind, rng: &mut players::Rng) -> usize {
    match truth {
        Some(t) if p.wants_truth() => p.choose_move_truth(b, &t, kind, rng),
        _ => p.choose_move(b, kind, rng),
    }
}
