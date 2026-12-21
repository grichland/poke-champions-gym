//! What the doubles live contract (`contracts/LIVE-DOUBLES.md`) holds, as data: the contract
//! version, the message types, the error codes, the fields of every message and reply and the shape
//! each field holds, and a hash of all of it. The parser and the reply validator read their fields
//! from here, and the check tool compares the contract file with it.

use battle::json::Json;

/// The contract version CG speaks.
pub const CONTRACT: &str = "0.1";

/// Message types from the controller.
pub const TYPES: [&str; 6] = ["battle_start", "preview_request", "lines", "decision_request", "battle_end", "status"];

/// Types the contract names but does not take yet (answered `unsupported`).
pub const UNSUPPORTED: [&str; 2] = ["events", "screen_messages"];

/// Error codes, in the order of the contract's table.
pub const ERRORS: [&str; 9] = ["bad_json", "bad_type", "bad_version", "no_battle", "bad_field", "bad_picks", "bad_lines", "unsupported", "ruleset"];

/// The forms of a `fallback`: one object of three forms, or a list of them.
pub const FALLBACK_FORMS: [&str; 4] = ["orders", "no orders", "picks", "list"];

/// The forms of an ORDER.
pub const ORDER_FORMS: [&str; 6] = ["move with target", "move without target", "switch", "forced without move", "forced with move", "pass"];

/// The kinds of CG's replies.
pub const REPLY_KINDS: [&str; 8] = ["picks", "orders", "replayed", "last_resort", "cut", "stale", "status", "error"];

/// What a reply in a cut battle never holds; its `notes.last_resort` is never true either.
pub const CUT_WITHOUT: [&str; 4] = ["orders", "picks", "replayed", "notes.pair"];

/// `battle_end.result`.
pub const RESULTS: [&str; 5] = ["win", "loss", "tie", "forfeit", "unknown"];

/// `status.cut.why`.
pub const CUT_WHY: [&str; 7] = ["unplaced", "unparsed", "refused:illusion", "refused:ally_switch", "showteam", "own_team_incomplete", "preview_incomplete"];

/// `status.reader.refused` when not null.
pub const REFUSED_WORDS: [&str; 3] = ["illusion", "ally_switch", "showteam"];

/// `status.reader.result`.
pub const READER_RESULTS: [&str; 4] = ["p1", "p2", "tie", "none"];

/// `status.anomalies[].source`.
pub const SOURCES: [&str; 5] = ["reader", "session", "versions", "python", "internal"];

/// Line kinds a `lines` message may carry that CG ignores and counts (the header is CG's).
pub const HEADER_KINDS: [&str; 25] = [
    "poke", "clearpoke", "teampreview", "teamsize", "start", "rule", "gametype", "gen", "tier", "player", "rated", "t:", "j", "l", "n", "c", "c:", "raw", "html", "uhtml", "badge", "inactive", "inactiveoff",
    "-hint", "-anim",
];

/// A line kind that cuts the battle.
pub const REFUSED_KIND: &str = "showteam";

/// The notes CG writes, serialised, stay under this many bytes (`model` not counted).
pub const NOTES_CAP: usize = 2048;
/// `notes.model` is cut at this many bytes.
pub const MODEL_CAP: usize = 16 * 1024;

/// No message or reply nests arrays and objects deeper than this.
pub const MAX_DEPTH: usize = 64;
/// The largest whole number a message may carry (2^53 - 1: exact in a double).
pub const INT_MAX: i64 = 9_007_199_254_740_991;
/// The largest value of a `points` or `stats` entry.
pub const STAT_MAX: i64 = 9999;
/// `own_team` holds this many sets.
pub const TEAM: usize = 6;
/// `picks` holds this many indices.
pub const PICKS: usize = 4;
/// A set holds at most this many moves.
pub const MOVES_MAX: usize = 4;

/// What a field holds: a value, an object of a shape, a list of such objects, or one object or a
/// list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kid {
    /// a plain value
    Leaf,
    /// an object of the named shape
    Obj(&'static str),
    /// a list of objects of the named shape
    List(&'static str),
    /// one object of the named shape or a list of them
    OneOrList(&'static str),
}

/// The fields of one object of the contract.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// the shape's name
    pub name: &'static str,
    /// each field's name and what it holds
    pub fields: &'static [(&'static str, Kid)],
}

use Kid::*;

/// Every object of the contract: the six message types first (named as the types), then what they
/// hold, then CG's replies and what they hold.
pub const SHAPES: &[Shape] = &[
    Shape {
        name: "battle_start",
        fields: &[("v", Leaf), ("battle", Leaf), ("type", Leaf), ("seat", Leaf), ("own_team", List("set")), ("opp_preview", Leaf), ("picks", Leaf)],
    },
    Shape { name: "preview_request", fields: &[("v", Leaf), ("battle", Leaf), ("type", Leaf), ("deadline_ms", Leaf), ("replay", Leaf), ("played", Obj("played"))] },
    Shape { name: "lines", fields: &[("v", Leaf), ("battle", Leaf), ("type", Leaf), ("lines", Leaf), ("fallback", OneOrList("fallback"))] },
    Shape {
        name: "decision_request",
        fields: &[
            ("v", Leaf),
            ("battle", Leaf),
            ("type", Leaf),
            ("seq", Leaf),
            ("kind", Leaf),
            ("when", Leaf),
            ("deadline_ms", Leaf),
            ("offer", Obj("offer")),
            ("refused", Obj("refused")),
            ("retry", Leaf),
            ("replay", Leaf),
            ("played", Obj("played")),
        ],
    },
    Shape { name: "battle_end", fields: &[("v", Leaf), ("battle", Leaf), ("type", Leaf), ("result", Leaf)] },
    Shape { name: "status", fields: &[("v", Leaf), ("battle", Leaf), ("type", Leaf)] },
    Shape {
        name: "set",
        fields: &[
            ("species", Leaf),
            ("item", Leaf),
            ("ability", Leaf),
            ("moves", Leaf),
            ("nature", Leaf),
            ("points", Obj("stat_points")),
            ("stats", Obj("stat_points")),
            ("gender", Leaf),
        ],
    },
    Shape { name: "stat_points", fields: &[("hp", Leaf), ("atk", Leaf), ("def", Leaf), ("spa", Leaf), ("spd", Leaf), ("spe", Leaf)] },
    Shape { name: "fallback", fields: &[("seq", Leaf), ("orders", List("order")), ("reason", Leaf), ("picks", Leaf)] },
    Shape { name: "order", fields: &[("kind", Leaf), ("move", Leaf), ("target", Obj("target")), ("mega", Leaf), ("mon", Leaf)] },
    Shape { name: "target", fields: &[("side", Leaf), ("pos", Leaf)] },
    Shape { name: "offer", fields: &[("positions", List("position"))] },
    Shape { name: "position", fields: &[("mon", Leaf), ("moves", Leaf), ("switches", Leaf), ("mega", Leaf), ("locked", Leaf), ("pass", Leaf)] },
    Shape { name: "refused", fields: &[("orders", List("order")), ("position", Leaf)] },
    Shape { name: "played", fields: &[("orders", List("order")), ("picks", Leaf)] },
    Shape { name: "reply_orders", fields: &[("seq", Leaf), ("orders", List("order")), ("replayed", Leaf), ("notes", Obj("notes"))] },
    Shape { name: "reply_picks", fields: &[("picks", Leaf), ("notes", Obj("notes"))] },
    Shape {
        name: "notes",
        fields: &[
            ("pair", Leaf),
            ("legal", Leaf),
            ("player", Leaf),
            ("kind", Leaf),
            ("turn", Leaf),
            ("mask_source", Leaf),
            ("repeated", Leaf),
            ("replayed", Leaf),
            ("replaced", Leaf),
            ("refusals", Leaf),
            ("last_resort", Leaf),
            ("given", Leaf),
            ("cut", Leaf),
            ("lock_corrections", Leaf),
            ("header_lines", Leaf),
            ("structure_missing", Leaf),
            ("single", Leaf),
            ("early_replace", Leaf),
            ("stale", Leaf),
            ("model", Leaf),
            ("model_cut", Leaf),
            ("anomalies", Leaf),
            ("corrections", Leaf),
        ],
    },
    Shape { name: "reply_status", fields: &[("status", Obj("status_body"))] },
    Shape {
        name: "status_body",
        fields: &[
            ("battle", Leaf),
            ("held", Leaf),
            ("ended", Leaf),
            ("restarts", Leaf),
            ("messages", Leaf),
            ("lines", Leaf),
            ("open_request", Obj("open_request")),
            ("cut", Obj("cut")),
            ("reader", Obj("reader")),
            ("anomalies", List("anomaly")),
            ("corrections", List("correction")),
            ("player", Leaf),
            ("player_status", Leaf),
            ("contract", Leaf),
            ("version", Leaf),
        ],
    },
    Shape { name: "open_request", fields: &[("seq", Leaf), ("kind", Leaf)] },
    Shape { name: "cut", fields: &[("turn", Leaf), ("why", Leaf)] },
    Shape {
        name: "reader",
        fields: &[("lines", Leaf), ("unplaced", Leaf), ("unparsed", Leaf), ("refused", Leaf), ("turn", Leaf), ("their_mirror", Leaf), ("result", Leaf)],
    },
    Shape { name: "anomaly", fields: &[("source", Leaf), ("at", Leaf), ("what", Leaf)] },
    Shape { name: "correction", fields: &[("at", Leaf), ("what", Leaf)] },
    Shape { name: "reply_error", fields: &[("error", Obj("error"))] },
    Shape { name: "error", fields: &[("code", Leaf), ("message", Leaf)] },
];

/// Fields whose value is one word of a fixed list, as (shape, field, words).
pub const VALUES: &[(&str, &str, &[&str])] = &[
    ("decision_request", "kind", &["turn", "replace"]),
    ("decision_request", "when", &["turn_start", "end_of_turn", "mid_turn"]),
    ("battle_end", "result", &RESULTS),
    ("order", "kind", &["move", "switch", "forced", "pass"]),
    ("target", "side", &["own", "opp"]),
];

/// The shape of a name.
pub fn shape(name: &str) -> Option<&'static Shape> {
    SHAPES.iter().find(|s| s.name == name)
}

/// What `field` of shape `name` holds (None: not a field of it).
pub fn kid(name: &str, field: &str) -> Option<Kid> {
    shape(name)?.fields.iter().find(|f| f.0 == field).map(|f| f.1)
}

/// The shape of a reply kind's object (None for `stale`, whose reply is `null`, and for `cut`,
/// whose shape is that of the request's answer: see `reply::shape_of`).
pub fn reply_shape(kind: &str) -> Option<&'static str> {
    match kind {
        "picks" => Some("reply_picks"),
        "orders" | "replayed" | "last_resort" => Some("reply_orders"),
        "status" => Some("reply_status"),
        "error" => Some("reply_error"),
        _ => None,
    }
}

/// Calls `f(shape, field, value)` for every field present in `j` read as shape `name`, and in what
/// it holds.
pub fn walk(j: &Json, name: &str, f: &mut dyn FnMut(&str, &str, &Json)) {
    let Some(sh) = shape(name) else { return };
    let Some(m) = j.as_obj() else { return };
    for (k, v) in m {
        let Some(&(_, kd)) = sh.fields.iter().find(|x| x.0 == k) else { continue };
        f(sh.name, k, v);
        match (kd, v) {
            (Obj(s), _) => walk(v, s, f),
            (List(s), Json::Arr(a)) | (OneOrList(s), Json::Arr(a)) => a.iter().for_each(|x| walk(x, s, f)),
            (OneOrList(s), _) => walk(v, s, f),
            _ => {}
        }
    }
}

/// The contract as the code knows it.
#[derive(Clone, Debug)]
pub struct LiveSpec {
    /// the contract version (`CONTRACT`)
    pub contract: &'static str,
    /// the message types (`TYPES`)
    pub types: &'static [&'static str],
    /// the types answered `unsupported` (`UNSUPPORTED`)
    pub unsupported: &'static [&'static str],
    /// the error codes (`ERRORS`)
    pub errors: &'static [&'static str],
    /// every object's fields (`SHAPES`)
    pub shapes: &'static [Shape],
}

/// The contract version, message types, error codes and shapes of the parser and validator.
pub fn live_spec() -> LiveSpec {
    LiveSpec { contract: CONTRACT, types: &TYPES, unsupported: &UNSUPPORTED, errors: &ERRORS, shapes: SHAPES }
}

impl LiveSpec {
    /// One text holding everything the hash covers, in a fixed order.
    pub fn canonical(&self) -> String {
        let mut s = format!("contract {}\ntypes {}\nunsupported {}\nerrors {}\n", self.contract, self.types.join(","), self.unsupported.join(","), self.errors.join(","));
        for sh in self.shapes {
            let fields: Vec<String> = sh
                .fields
                .iter()
                .map(|(f, k)| match k {
                    Leaf => f.to_string(),
                    Obj(x) => format!("{}:{}", f, x),
                    List(x) => format!("{}:[{}]", f, x),
                    OneOrList(x) => format!("{}:{}|[{}]", f, x, x),
                })
                .collect();
            s.push_str(&format!("shape {} {}\n", sh.name, fields.join(",")));
        }
        for (sh, f, w) in VALUES {
            s.push_str(&format!("values {}.{} {}\n", sh, f, w.join(",")));
        }
        for (name, list) in [("fallback_forms", &FALLBACK_FORMS[..]), ("order_forms", &ORDER_FORMS), ("replies", &REPLY_KINDS), ("cut_why", &CUT_WHY), ("refused", &REFUSED_WORDS), ("reader_results", &READER_RESULTS), ("sources", &SOURCES), ("header", &HEADER_KINDS), ("cut_without", &CUT_WITHOUT)] {
            s.push_str(&format!("{} {}\n", name, list.join(",")));
        }
        s.push_str(&format!(
            "limits depth {} int {} stat 0..{} pos 0..1 team {} picks {} moves 1..{} notes {} model {} refused_kind {}\n",
            MAX_DEPTH, INT_MAX, STAT_MAX, TEAM, PICKS, MOVES_MAX, NOTES_CAP, MODEL_CAP, REFUSED_KIND
        ));
        // a field the contract does not name is refused in a message and in a reply
        s.push_str("unknown_fields message refused reply refused\n");
        s.push_str("cut_reply last_resort never\n");
        s
    }

    /// FNV-1a (64 bits) of `canonical()`. The contract file states it after `HASH_SENTENCE`.
    pub fn hash(&self) -> u64 {
        fnv1a(self.canonical().as_bytes())
    }

    /// `{"contract", "types", "unsupported", "errors", "shapes": {name: [fields]}, "hash"}`; the
    /// hash as 16 hex digits.
    pub fn to_json(&self) -> Json {
        let words = |l: &[&str]| Json::Arr(l.iter().map(|x| Json::from(*x)).collect());
        let mut shapes = Json::obj();
        for sh in self.shapes {
            shapes.set(sh.name, Json::Arr(sh.fields.iter().map(|f| Json::from(f.0)).collect()));
        }
        let mut o = Json::obj();
        o.set("contract", self.contract);
        o.set("types", words(self.types));
        o.set("unsupported", words(self.unsupported));
        o.set("errors", words(self.errors));
        o.set("shapes", shapes);
        o.set("hash", format!("{:016x}", self.hash()));
        o
    }
}

/// The words of the contract file before the hash it states (16 hex digits and a closing backquote
/// follow).
pub const HASH_SENTENCE: &str = "The hash of this version is `";

/// FNV-1a, 64 bits.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}
