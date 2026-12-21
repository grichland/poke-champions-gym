//! The shape of CG's replies (`contracts/LIVE-DOUBLES.md` section 6 and the error reply of section
//! 7): which kind a reply is, and whether every field it holds is one the contract names, with a
//! value of the right shape. As in a controller's message, a field the contract does not name is
//! refused. Nothing here knows a session: a reply is checked alone.

use super::message::{four_picks, int, read_json, Order};
use super::spec::{self, shape, CONTRACT, CUT_WHY, CUT_WITHOUT, ERRORS, MODEL_CAP, NOTES_CAP, READER_RESULTS, REFUSED_WORDS, SOURCES};
use crate::doubles::N_PAIRS;
use battle::json::Json;

/// The kind of a reply (one of `spec::REPLY_KINDS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyKind {
    /// the answer to `preview_request`
    Picks,
    /// two orders
    Orders,
    /// a replayed request with no orders known
    Replayed,
    /// no orders, `notes.last_resort`
    LastResort,
    /// a battle that is cut: no orders and no picks, `notes.cut`
    Cut,
    /// `null`
    Stale,
    /// the answer to `status`
    Status,
    /// an error reply
    Error,
}

impl ReplyKind {
    /// The kind's id as `spec::REPLY_KINDS` writes it.
    pub fn id(self) -> &'static str {
        let i = [ReplyKind::Picks, ReplyKind::Orders, ReplyKind::Replayed, ReplyKind::LastResort, ReplyKind::Cut, ReplyKind::Stale, ReplyKind::Status, ReplyKind::Error].iter().position(|k| *k == self).unwrap();
        spec::REPLY_KINDS[i]
    }
}

type R<T> = Result<T, String>;

/// A reply as JSON text.
pub fn check_reply_text(text: &str) -> R<ReplyKind> {
    check_reply(&read_json(text).map_err(|_| "not JSON".to_string())?)
}

/// A reply: its kind, or the path of the first field that is not as the contract says.
pub fn check_reply(j: &Json) -> R<ReplyKind> {
    let m = match j {
        Json::Null => return Ok(ReplyKind::Stale),
        Json::Obj(m) => m,
        _ => return Err("not an object or null".into()),
    };
    if m.contains_key("error") {
        keys(j, "reply_error", "")?;
        let e = j.get("error").unwrap();
        keys(e, "error", "error")?;
        word(e, "code", &ERRORS, "error")?;
        opt_str(e, "message", "error")?;
        return Ok(ReplyKind::Error);
    }
    if m.contains_key("status") {
        keys(j, "reply_status", "")?;
        status(j.get("status").unwrap())?;
        return Ok(ReplyKind::Status);
    }
    if j.get("notes").and_then(|n| n.get("cut")).and_then(|c| c.as_bool()) == Some(true) {
        return cut(j);
    }
    if m.contains_key("picks") {
        keys(j, "reply_picks", "")?;
        let p = four_picks(j.get("picks").unwrap()).ok_or("picks")?;
        let n = j.get("notes").ok_or("notes")?;
        notes(n)?;
        // CG's own picks: leads in roster order, then the other two in roster order
        if n.get("given").and_then(|g| g.as_bool()) != Some(true) && (p[0] > p[1] || p[2] > p[3]) {
            return Err("picks".into());
        }
        return Ok(ReplyKind::Picks);
    }
    if m.contains_key("seq") {
        keys(j, "reply_orders", "")?;
        j.get("seq").and_then(int).ok_or("seq")?;
        let n = j.get("notes").ok_or("notes")?;
        notes(n)?;
        let replayed = match j.get("replayed") {
            None => false,
            Some(Json::Bool(true)) => true,
            Some(_) => return Err("replayed".into()),
        };
        return match j.get("orders") {
            Some(o) if !replayed => {
                let a = o.as_arr().filter(|a| a.len() == 2).ok_or("orders")?;
                for (i, x) in a.iter().enumerate() {
                    check_order(x).map_err(|e| format!("orders[{}]: {}", i, e))?;
                }
                Ok(ReplyKind::Orders)
            }
            Some(_) => Err("orders".into()),
            None if replayed => Ok(ReplyKind::Replayed),
            None if n.get("last_resort").and_then(|x| x.as_bool()) == Some(true) => Ok(ReplyKind::LastResort),
            None => Err("orders".into()),
        };
    }
    Err("no reply kind".into())
}

/// A reply in a cut battle: `{"seq", "notes"}` to a decision request, `{"notes"}` to a preview
/// request. It holds nothing of `CUT_WITHOUT`, and `notes.last_resort` is not true.
fn cut(j: &Json) -> R<ReplyKind> {
    keys(j, if j.get("seq").is_some() { "reply_orders" } else { "reply_picks" }, "")?;
    let n = j.get("notes").unwrap();
    notes(n)?;
    for p in CUT_WITHOUT {
        let held = match p.strip_prefix("notes.") {
            Some(k) => n.get(k).is_some(),
            None => j.get(p).is_some(),
        };
        if held {
            return Err(p.to_string());
        }
    }
    if let Some(s) = j.get("seq") {
        int(s).ok_or("seq")?;
    }
    if n.get("last_resort").and_then(|x| x.as_bool()) == Some(true) {
        return Err("notes.last_resort".into());
    }
    Ok(ReplyKind::Cut)
}

/// The shape of a reply of kind `k` (None for `stale`): a cut reply has the shape of the answer it
/// stands for.
pub fn shape_of(j: &Json, k: ReplyKind) -> Option<&'static str> {
    match k {
        ReplyKind::Cut => Some(if j.get("seq").is_some() { "reply_orders" } else { "reply_picks" }),
        _ => spec::reply_shape(k.id()),
    }
}

/// An order as CG writes it: as a controller may write it, with no field the contract does not
/// name, and `mega` on every move. Err: the field path, starting `order`.
pub fn check_order(j: &Json) -> R<()> {
    if j.as_obj().is_some() {
        keys(j, "order", "order")?;
        if let Some(t) = j.get("target").filter(|t| t.as_obj().is_some()) {
            keys(t, "target", "order.target")?;
        }
    }
    let o = Order::read(j, "order").map_err(|e| e.message)?;
    if matches!(o, Order::Move { .. }) && j.get("mega").and_then(|m| m.as_bool()).is_none() {
        return Err("order.mega".into());
    }
    Ok(())
}

/// `notes`: the fields of the contract's table, their values, and the size caps.
pub fn notes(n: &Json) -> R<()> {
    keys(n, "notes", "notes")?;
    let m = n.as_obj().unwrap();
    for (k, v) in m {
        let ok = match k.as_str() {
            "pair" => int(v).is_some_and(|x| (0..N_PAIRS as i64).contains(&x)),
            "legal" => int(v).is_some_and(|x| (0..=N_PAIRS as i64).contains(&x)),
            "player" => v.as_str().is_some_and(|s| !s.is_empty()),
            "kind" => v.as_str().is_some_and(|s| ["preview", "turn", "replace"].contains(&s)),
            "mask_source" => v.as_str().is_some_and(|s| ["offer", "derived"].contains(&s)),
            "turn" | "refusals" | "lock_corrections" | "header_lines" | "structure_missing" | "stale" | "anomalies" | "corrections" => count(v),
            "model" => true,
            _ => v.as_bool().is_some(),
        };
        if !ok {
            return Err(format!("notes.{}", k));
        }
    }
    for k in ["anomalies", "corrections"] {
        if !m.contains_key(k) {
            return Err(format!("notes.{}", k));
        }
    }
    let mut own = n.clone();
    if let Json::Obj(o) = &mut own {
        o.remove("model");
    }
    if own.to_string().len() >= NOTES_CAP {
        return Err("notes".into());
    }
    if m.get("model").is_some_and(|x| x.to_string().len() > MODEL_CAP) {
        return Err("notes.model".into());
    }
    Ok(())
}

/// The body of a status reply.
pub fn status(s: &Json) -> R<()> {
    keys(s, "status_body", "status")?;
    let p = |k: &str| format!("status.{}", k);
    for (k, _) in shape("status_body").unwrap().fields {
        if s.get(k).is_none() {
            return Err(p(k));
        }
    }
    match s.get("battle").unwrap() {
        Json::Null | Json::Str(_) => {}
        _ => return Err(p("battle")),
    }
    for k in ["held", "ended"] {
        s.get(k).and_then(|x| x.as_bool()).ok_or_else(|| p(k))?;
    }
    for k in ["restarts", "messages", "lines"] {
        if !count(s.get(k).unwrap()) {
            return Err(p(k));
        }
    }
    let o = s.get("open_request").unwrap();
    if !o.is_null() {
        keys(o, "open_request", "status.open_request")?;
        o.get("seq").and_then(int).ok_or_else(|| p("open_request.seq"))?;
        word(o, "kind", &["turn", "replace"], "status.open_request")?;
    }
    let c = s.get("cut").unwrap();
    if !c.is_null() {
        keys(c, "cut", "status.cut")?;
        if !c.get("turn").is_some_and(count) {
            return Err(p("cut.turn"));
        }
        word(c, "why", &CUT_WHY, "status.cut")?;
    }
    let r = s.get("reader").unwrap();
    keys(r, "reader", "status.reader")?;
    for (k, _) in shape("reader").unwrap().fields {
        if r.get(k).is_none() {
            return Err(p(&format!("reader.{}", k)));
        }
    }
    for k in ["lines", "unplaced", "unparsed", "turn"] {
        if !count(r.get(k).unwrap()) {
            return Err(p(&format!("reader.{}", k)));
        }
    }
    if !r.get("refused").unwrap().is_null() {
        word(r, "refused", &REFUSED_WORDS, "status.reader")?;
    }
    if !matches!(r.get("their_mirror").unwrap(), Json::Null | Json::Bool(_)) {
        return Err(p("reader.their_mirror"));
    }
    word(r, "result", &READER_RESULTS, "status.reader")?;
    for (k, sh) in [("anomalies", "anomaly"), ("corrections", "correction")] {
        let a = s.get(k).and_then(|x| x.as_arr()).ok_or_else(|| p(k))?;
        for (i, x) in a.iter().enumerate() {
            let at = format!("status.{}[{}]", k, i);
            keys(x, sh, &at)?;
            if sh == "anomaly" {
                word(x, "source", &SOURCES, &at)?;
            }
            if !x.get("at").is_some_and(count) {
                return Err(format!("{}.at", at));
            }
            x.get("what").and_then(|w| w.as_str()).ok_or_else(|| format!("{}.what", at))?;
        }
    }
    s.get("player").and_then(|x| x.as_str()).ok_or_else(|| p("player"))?;
    if s.get("contract").and_then(|x| x.as_str()) != Some(CONTRACT) {
        return Err(p("contract"));
    }
    s.get("version").and_then(|x| x.as_str()).ok_or_else(|| p("version"))?;
    Ok(())
}

// ---------------------------------------------------------------- helpers

fn keys(j: &Json, name: &str, path: &str) -> R<()> {
    let m = j.as_obj().ok_or_else(|| if path.is_empty() { name.to_string() } else { path.to_string() })?;
    let sh = shape(name).expect("a shape of the contract");
    match m.keys().find(|k| !sh.fields.iter().any(|f| f.0 == k.as_str())) {
        Some(k) if path.is_empty() => Err(k.clone()),
        Some(k) => Err(format!("{}.{}", path, k)),
        None => Ok(()),
    }
}

fn count(v: &Json) -> bool {
    int(v).is_some_and(|x| x >= 0)
}

fn word(j: &Json, k: &str, words: &[&str], path: &str) -> R<()> {
    match j.get(k).and_then(|x| x.as_str()) {
        Some(w) if words.contains(&w) => Ok(()),
        _ => Err(format!("{}.{}", path, k)),
    }
}

fn opt_str(j: &Json, k: &str, path: &str) -> R<()> {
    match j.get(k) {
        None | Some(Json::Str(_)) => Ok(()),
        _ => Err(format!("{}.{}", path, k)),
    }
}
