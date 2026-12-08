//! The `contract` section of `doubles_session_check`: the doubles live contract file against the code.
//!
//! Every fenced example marked `example ok`, `example error <code> [<what>]` or `example reply` is read by the
//! message parser or the reply validator and the verdict compared with its mark (`<what>` with the field the
//! error names). Every key of an accepted example must be a field of its shape; a reply's `notes.pair` must
//! agree with its orders, and every move an order or an offer names must be a move of the sets given before.
//! The file's sections, its field, note, code, ORDER and form tables, the fields its text names and the hash it
//! states are compared with `live_spec()`; a field table lists every field of its shape. Every message type,
//! unsupported type, error code, fallback form, ORDER form, reply kind, field and listed value must have at
//! least one accepted example, and at least `MIN_UNKNOWN` error examples name a field the contract does not
//! name.

use battle::json::Json;
use env::doubles::live::message::{int, parse_text, Body, Known, Order, Target, TargetSide};
use env::doubles::live::reply::{check_order, check_reply_text, shape_of};
use env::doubles::live::spec::{kid, live_spec, shape, walk, Kid, CONTRACT, ERRORS, FALLBACK_FORMS, HASH_SENTENCE, ORDER_FORMS, REPLY_KINDS, SHAPES, TYPES, UNSUPPORTED, VALUES};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// The fewest examples the file must hold.
pub const MIN_EXAMPLES: usize = 30;

/// The fewest error examples whose field is one the contract does not name.
pub const MIN_UNKNOWN: usize = 3;

/// The unit of those examples.
const UNKNOWN_UNIT: &str = "error bad_field on a field the contract does not name";

/// Sections the file must have (titles without their number), besides one per message type.
const REQUIRED: [&str; 7] = ["Not in version 0.1", "Orders", "Picks", "Notes", "Status", "Errors", "Conformance"];

/// Fields every message type has, documented once for all of them.
const COMMON: [&str; 3] = ["v", "battle", "type"];

/// The section holding the message types.
const MESSAGES: &str = "Messages from the controller to CG";

#[derive(Clone, Debug, PartialEq)]
enum Mark {
    Ok,
    /// the code, and the field the error must name when given
    Error(String, Option<String>),
    Reply,
    Bad,
}

struct Example {
    /// 1-based line of the opening fence
    line: usize,
    mark: Mark,
    body: String,
}

struct Table {
    /// the section title it stands in
    section: String,
    header: Vec<String>,
    rows: Vec<Vec<String>>,
}

/// The file, read: examples, tables, and the identifiers named in code per section title.
struct Doc {
    examples: Vec<Example>,
    tables: Vec<Table>,
    /// section title -> identifiers inside code spans and unmarked fences (examples not counted)
    names: BTreeMap<String, BTreeSet<String>>,
    /// (level, title, parent level-2 title)
    sections: Vec<(usize, String, String)>,
    version: Option<String>,
}

fn title_of(heading: &str) -> (usize, String) {
    let level = heading.chars().take_while(|c| *c == '#').count();
    let t = heading[level..].trim();
    let mut parts = t.splitn(2, ' ');
    let first = parts.next().unwrap_or("");
    let numbered = !first.is_empty() && first.chars().all(|c| c.is_ascii_digit() || c == '.') && first.chars().next().unwrap().is_ascii_digit();
    let title = if numbered { parts.next().unwrap_or("").trim() } else { t };
    (level, title.to_string())
}

/// The contents of inline code spans in a line.
fn spans(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = line;
    while let Some(a) = rest.find('`') {
        let after = &rest[a + 1..];
        match after.find('`') {
            Some(b) => {
                out.push(after[..b].to_string());
                rest = &after[b + 1..];
            }
            None => break,
        }
    }
    out
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).map(str::to_string)
}

/// Table cells, split at `|` outside code spans.
fn cells(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut code = false;
    for c in line.trim().chars() {
        match c {
            '`' => {
                code = !code;
                cur.push(c);
            }
            '|' if !code => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    // a row starts and ends with `|`
    if out.first().is_some_and(|c| c.is_empty()) {
        out.remove(0);
    }
    if out.last().is_some_and(|c| c.is_empty()) {
        out.pop();
    }
    out
}

fn read_doc(text: &str) -> Doc {
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    let mut doc = Doc { examples: vec![], tables: vec![], names: BTreeMap::new(), sections: vec![], version: None };
    let mut section = String::new();
    let mut parent = String::new();
    // prose is read a paragraph at a time: a code span may cross a line break
    let mut para = String::new();
    let flush = |doc: &mut Doc, section: &str, para: &mut String| {
        let set = doc.names.entry(section.to_string()).or_default();
        for s in spans(para) {
            set.extend(words(&s));
        }
        para.clear();
    };
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        if l.trim().is_empty() || l.starts_with("```") || l.starts_with('#') || l.trim_start().starts_with('|') {
            flush(&mut doc, &section, &mut para);
        }
        if let Some(info) = l.strip_prefix("```") {
            let info = info.trim();
            let start = i;
            let mut body = vec![];
            i += 1;
            while i < lines.len() && lines[i].trim() != "```" {
                body.push(lines[i]);
                i += 1;
            }
            i += 1;
            let words_of: Vec<&str> = info.split_whitespace().collect();
            if words_of.first() == Some(&"example") {
                let mark = match words_of[1..] {
                    ["ok"] => Mark::Ok,
                    ["reply"] => Mark::Reply,
                    ["error", code] => Mark::Error(code.to_string(), None),
                    ["error", code, what] => Mark::Error(code.to_string(), Some(what.to_string())),
                    _ => Mark::Bad,
                };
                doc.examples.push(Example { line: start + 1, mark, body: body.join("\n") });
            } else {
                let set = doc.names.entry(section.clone()).or_default();
                for b in &body {
                    set.extend(words(b));
                }
            }
            continue;
        }
        if l.starts_with('#') {
            let (level, title) = title_of(l);
            if level == 2 {
                parent = title.clone();
            }
            doc.sections.push((level, title.clone(), parent.clone()));
            section = title;
            i += 1;
            continue;
        }
        if doc.version.is_none() {
            if let Some(v) = l.strip_prefix("Version ") {
                doc.version = v.split(|c: char| c == ',' || c.is_whitespace()).next().map(str::to_string);
            }
        }
        if l.trim_start().starts_with('|') {
            let mut rows = vec![];
            while i < lines.len() && lines[i].trim_start().starts_with('|') {
                rows.push(cells(lines[i]));
                let set = doc.names.entry(section.clone()).or_default();
                for s in spans(lines[i]) {
                    set.extend(words(&s));
                }
                i += 1;
            }
            let header = rows.remove(0);
            // the separator row
            if rows.first().is_some_and(|r| r.iter().all(|c| c.chars().all(|x| x == '-' || x == ':'))) {
                rows.remove(0);
            }
            doc.tables.push(Table { section: section.clone(), header, rows });
            continue;
        }
        para.push_str(l);
        para.push('\n');
        i += 1;
    }
    flush(&mut doc, &section, &mut para);
    doc
}

/// The sections whose text documents the fields of a shape (None: the tool knows no such shape).
fn homes(shape: &str) -> Option<Vec<String>> {
    if TYPES.contains(&shape) {
        return Some(vec![format!("`{}`", shape), MESSAGES.to_string()]);
    }
    let h: &[&str] = match shape {
        "set" | "stat_points" => &["`battle_start`"],
        "fallback" => &["`lines`"],
        "offer" | "position" | "refused" => &["`decision_request`"],
        "played" => &["`decision_request`", "`preview_request`", "Restart", "Orders"],
        "order" | "target" => &["Orders"],
        "reply_orders" => &["Orders", "Restart"],
        "reply_picks" => &["Picks"],
        "notes" => &["Notes"],
        "reply_status" | "status_body" | "open_request" | "cut" | "reader" | "anomaly" | "correction" => &["Status"],
        "reply_error" | "error" => &["Errors"],
        _ => return None,
    };
    Some(h.iter().map(|s| s.to_string()).collect())
}

/// The shape a field table of a section lists (None: a section with no field table known).
fn table_shape(section: &str, first: &str) -> Option<&'static str> {
    match first {
        "Note" => Some("notes"),
        "Field" => {
            if section == "Status" {
                return Some("status_body");
            }
            let t = section.strip_prefix('`')?.strip_suffix('`')?;
            TYPES.iter().copied().find(|x| *x == t)
        }
        _ => None,
    }
}

/// A field name of a table, `a` or `a.b`, resolved from a shape.
fn known_field(shape: &str, name: &str) -> bool {
    let mut cur = shape;
    let parts: Vec<&str> = name.split('.').collect();
    for (i, p) in parts.iter().enumerate() {
        match kid(cur, p) {
            Some(Kid::Leaf) if i + 1 == parts.len() => return true,
            Some(Kid::Obj(s) | Kid::List(s) | Kid::OneOrList(s)) => {
                if i + 1 == parts.len() {
                    return true;
                }
                cur = s;
            }
            _ => return false,
        }
    }
    false
}

pub struct Report {
    pub examples: usize,
    pub by_mark: [usize; 3],
    /// (name, count), each must be 0
    pub must_zero: Vec<(&'static str, usize)>,
    /// (unit, count, minimum)
    pub units: Vec<(String, usize, usize)>,
    /// what failed, one line each (line numbers and names; no example text)
    pub problems: Vec<String>,
    /// (examples done, next example index) when the time cap stopped the run
    pub stopped: Option<(usize, usize)>,
}

impl Report {
    pub fn failures(&self) -> Vec<String> {
        let mut f: Vec<String> = self.must_zero.iter().filter(|x| x.1 > 0).map(|(n, c)| format!("{} {}", n, c)).collect();
        f.extend(self.units.iter().filter(|u| u.1 < u.2).map(|(n, c, m)| format!("{} {} < {}", n, c, m)));
        f
    }
}

/// Runs the section on the file's text. `cap`: the time limit, checked between examples.
pub fn run(text: &str, known: &dyn Known, t0: Instant, cap_seconds: f64) -> Report {
    let doc = read_doc(text);
    let mut problems = vec![];
    let mut zero: BTreeMap<&'static str, usize> = BTreeMap::new();
    for k in [
        "verdict_differs",
        "marks_bad",
        "version_differs",
        "types_without_section",
        "sections_without_type",
        "sections_missing",
        "errors_without_row",
        "rows_without_error",
        "table_fields_unknown",
        "tables_unmapped",
        "spec_fields_unmentioned",
        "shapes_without_home",
        "order_table_bad",
        "form_table_bad",
        "table_fields_missing",
        "example_fields_unknown",
        "pair_differs",
        "hash_differs",
        "moves_not_in_sets",
    ] {
        zero.insert(k, 0);
    }

    // the examples
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_mark = [0usize; 3];
    let mut stopped = None;
    for (n, ex) in doc.examples.iter().enumerate() {
        if t0.elapsed().as_secs_f64() > cap_seconds {
            stopped = Some((n, n));
            break;
        }
        match &ex.mark {
            Mark::Bad => bump(&mut zero, "marks_bad", format!("line {}: a mark that is not ok, error <code> [<what>] or reply", ex.line), &mut problems),
            Mark::Ok => {
                by_mark[0] += 1;
                match parse_text(&ex.body, known) {
                    Ok(m) => {
                        hit(&mut seen, format!("type {}", m.type_name()));
                        if let Body::Lines { fallback, fallback_list, .. } = &m.body {
                            for f in fallback {
                                hit(&mut seen, format!("fallback {}", f.form()));
                            }
                            if *fallback_list {
                                hit(&mut seen, format!("fallback {}", FALLBACK_FORMS[3]));
                            }
                        }
                        cover(&ex.body, m.type_name(), &mut seen);
                        unknown_in(&ex.body, m.type_name(), ex.line, &mut zero, &mut problems);
                    }
                    Err(e) => bump(&mut zero, "verdict_differs", format!("line {}: marked ok, read as error {} ({})", ex.line, e.code.id(), e.message), &mut problems),
                }
            }
            Mark::Error(code, what) => {
                by_mark[1] += 1;
                if !ERRORS.contains(&code.as_str()) {
                    bump(&mut zero, "marks_bad", format!("line {}: error code {} is not in live_spec", ex.line, code), &mut problems);
                    continue;
                }
                match parse_text(&ex.body, known) {
                    Err(e) if e.code.id() == code && what.as_ref().is_some_and(|w| *w != e.message) => {
                        bump(&mut zero, "verdict_differs", format!("line {}: marked error {} {}, read as naming {}", ex.line, code, what.as_deref().unwrap_or(""), e.message), &mut problems)
                    }
                    Err(e) if e.code.id() == code => {
                        hit(&mut seen, format!("error {}", code));
                        if code == "bad_field" && names_unknown(&ex.body, &e.message) {
                            hit(&mut seen, UNKNOWN_UNIT.to_string());
                        }
                        if code == "unsupported" {
                            hit(&mut seen, format!("unsupported {}", e.message));
                        }
                    }
                    Err(e) => bump(&mut zero, "verdict_differs", format!("line {}: marked error {}, read as error {} ({})", ex.line, code, e.code.id(), e.message), &mut problems),
                    Ok(_) => bump(&mut zero, "verdict_differs", format!("line {}: marked error {}, read as ok", ex.line, code), &mut problems),
                }
            }
            Mark::Reply => {
                by_mark[2] += 1;
                match check_reply_text(&ex.body) {
                    Ok(k) => {
                        hit(&mut seen, format!("reply {}", k.id()));
                        if let Some(sh) = Json::parse(&ex.body).ok().and_then(|j| shape_of(&j, k)) {
                            cover(&ex.body, sh, &mut seen);
                            unknown_in(&ex.body, sh, ex.line, &mut zero, &mut problems);
                        }
                        if pair_agrees(&ex.body) == Some(false) {
                            bump(&mut zero, "pair_differs", format!("line {}: notes.pair does not agree with the orders", ex.line), &mut problems);
                        }
                    }
                    Err(e) => bump(&mut zero, "verdict_differs", format!("line {}: marked reply, not a reply of the contract ({})", ex.line, e), &mut problems),
                }
            }
        }
    }

    // the moves the examples name
    if stopped.is_none() {
        moves_in_sets(&doc, &mut zero, &mut problems);
    }

    // the version
    if doc.version.as_deref() != Some(CONTRACT) {
        bump(&mut zero, "version_differs", format!("the file says version {}, live_spec {}", doc.version.as_deref().unwrap_or("(none)"), CONTRACT), &mut problems);
    }

    // the hash the file states
    let stated = text.find(HASH_SENTENCE).map(|at| text[at + HASH_SENTENCE.len()..].chars().take(16).collect::<String>());
    let hash = format!("{:016x}", live_spec().hash());
    if stated.as_deref() != Some(hash.as_str()) {
        bump(&mut zero, "hash_differs", format!("the file states hash {}, live_spec {}", stated.as_deref().unwrap_or("(none)"), hash), &mut problems);
    }

    // sections against the spec
    let titles: BTreeSet<&str> = doc.sections.iter().map(|s| s.1.as_str()).collect();
    for t in TYPES {
        if !titles.contains(format!("`{}`", t).as_str()) {
            bump(&mut zero, "types_without_section", format!("message type {} has no section", t), &mut problems);
        }
    }
    let empty = BTreeSet::new();
    let not_in = doc.names.get(REQUIRED[0]).unwrap_or(&empty);
    for t in UNSUPPORTED {
        if !not_in.contains(t) {
            bump(&mut zero, "types_without_section", format!("unsupported type {} is not named in section {}", t, REQUIRED[0]), &mut problems);
        }
    }
    for (level, title, parent) in &doc.sections {
        if *level == 3 && parent == MESSAGES {
            if let Some(t) = title.strip_prefix('`').and_then(|t| t.strip_suffix('`')) {
                if !TYPES.contains(&t) {
                    bump(&mut zero, "sections_without_type", format!("section {} is not a message type of live_spec", title), &mut problems);
                }
            }
        }
    }
    for r in REQUIRED {
        if !titles.contains(r) {
            bump(&mut zero, "sections_missing", format!("missing section: {}", r), &mut problems);
        }
    }

    // tables
    let mut codes_seen = BTreeSet::new();
    let mut code_table = false;
    for t in &doc.tables {
        let first = t.header.first().map(String::as_str).unwrap_or("");
        match first {
            "Code" => {
                code_table = true;
                for r in &t.rows {
                    for c in r.first().map(|c| spans(c)).unwrap_or_default() {
                        if !ERRORS.contains(&c.as_str()) {
                            bump(&mut zero, "rows_without_error", format!("error code {} is not in live_spec", c), &mut problems);
                        }
                        codes_seen.insert(c);
                    }
                }
            }
            "ORDER" => {
                let mut forms = BTreeSet::new();
                for r in &t.rows {
                    for c in r.first().map(|c| spans(c)).unwrap_or_default() {
                        match Json::parse(&c).map_err(|_| "not JSON".to_string()).and_then(|j| check_order(&j).map(|_| j)) {
                            Ok(j) => {
                                if let Ok(o) = Order::read(&j, "order") {
                                    forms.insert(o.form());
                                }
                            }
                            Err(e) => bump(&mut zero, "order_table_bad", format!("ORDER table in {}: a row is not an order ({})", t.section, e), &mut problems),
                        }
                    }
                }
                for f in ORDER_FORMS {
                    if !forms.contains(f) {
                        bump(&mut zero, "order_table_bad", format!("ORDER table in {}: no row of form {}", t.section, f), &mut problems);
                    }
                }
            }
            "Form" => {
                let got: BTreeSet<&str> = t.rows.iter().filter_map(|r| r.first()).map(String::as_str).collect();
                let want: BTreeSet<&str> = FALLBACK_FORMS[..3].iter().copied().collect();
                if got != want {
                    bump(&mut zero, "form_table_bad", format!("form table in {}: forms {:?}, live_spec {:?}", t.section, got, want), &mut problems);
                }
            }
            "Field" | "Note" => match table_shape(&t.section, first) {
                None => bump(&mut zero, "tables_unmapped", format!("a {} table in section {} the tool does not map to a shape", first, t.section), &mut problems),
                Some(sh) => {
                    let mut listed = BTreeSet::new();
                    for r in &t.rows {
                        for name in r.first().map(|c| spans(c)).unwrap_or_default() {
                            if !known_field(sh, &name) {
                                bump(&mut zero, "table_fields_unknown", format!("{} table in {}: field {} is not a field of {}", first, t.section, name, sh), &mut problems);
                            }
                            listed.insert(name.split('.').next().unwrap_or("").to_string());
                        }
                    }
                    for (f, _) in shape(sh).map(|s| s.fields).unwrap_or_default() {
                        if !listed.contains(*f) && !(TYPES.contains(&sh) && COMMON.contains(f)) {
                            bump(&mut zero, "table_fields_missing", format!("{} table in {}: field {} of {} has no row", first, t.section, f, sh), &mut problems);
                        }
                    }
                }
            },
            _ => {}
        }
    }
    if !code_table {
        bump(&mut zero, "errors_without_row", "no table of error codes".to_string(), &mut problems);
    } else {
        for c in ERRORS {
            if !codes_seen.contains(c) {
                bump(&mut zero, "errors_without_row", format!("error code {} has no row", c), &mut problems);
            }
        }
    }

    // every field of the spec named in its sections
    for sh in SHAPES {
        let Some(h) = homes(sh.name) else {
            bump(&mut zero, "shapes_without_home", format!("shape {} has no section the tool knows", sh.name), &mut problems);
            continue;
        };
        for (f, _) in sh.fields {
            if !h.iter().any(|t| doc.names.get(t).is_some_and(|s| s.contains(*f))) {
                bump(&mut zero, "spec_fields_unmentioned", format!("field {}.{} is not named in {}", sh.name, f, h.join(" or ")), &mut problems);
            }
        }
    }

    // units
    let count = |k: String| seen.get(&k).copied().unwrap_or(0);
    let mut units = vec![("examples".to_string(), doc.examples.len(), MIN_EXAMPLES), (UNKNOWN_UNIT.to_string(), count(UNKNOWN_UNIT.to_string()), MIN_UNKNOWN)];
    for t in TYPES {
        units.push((format!("type {}", t), count(format!("type {}", t)), 1));
    }
    for t in UNSUPPORTED {
        units.push((format!("unsupported {}", t), count(format!("unsupported {}", t)), 1));
    }
    for c in ERRORS {
        units.push((format!("error {}", c), count(format!("error {}", c)), 1));
    }
    for f in FALLBACK_FORMS {
        units.push((format!("fallback {}", f), count(format!("fallback {}", f)), 1));
    }
    for f in ORDER_FORMS {
        units.push((format!("order {}", f), count(format!("order {}", f)), 1));
    }
    for r in REPLY_KINDS {
        units.push((format!("reply {}", r), count(format!("reply {}", r)), 1));
    }
    for sh in SHAPES {
        for (f, _) in sh.fields {
            units.push((format!("field {}.{}", sh.name, f), count(format!("field {}.{}", sh.name, f)), 1));
        }
    }
    for (sh, f, ws) in VALUES {
        for w in *ws {
            units.push((format!("value {}.{}={}", sh, f, w), count(format!("value {}.{}={}", sh, f, w)), 1));
        }
    }
    Report { examples: doc.examples.len(), by_mark, must_zero: zero.into_iter().collect(), units, problems, stopped }
}

/// Whether `path` is a key of an example's message that no shape names (read with the shape of its `type`).
fn names_unknown(body: &str, path: &str) -> bool {
    let Ok(j) = Json::parse(body) else { return false };
    let Some(ty) = j.get("type").and_then(|t| t.as_str()).filter(|t| TYPES.contains(t)) else { return false };
    let mut out = vec![];
    unknown_fields(&j, ty, "", &mut out);
    out.iter().any(|p| p == path)
}

fn bump(zero: &mut BTreeMap<&'static str, usize>, k: &'static str, p: String, problems: &mut Vec<String>) {
    *zero.get_mut(k).unwrap() += 1;
    problems.push(p);
}

fn hit(seen: &mut BTreeMap<String, usize>, k: String) {
    *seen.entry(k).or_insert(0) += 1;
}

/// Counts the fields, listed values and ORDER forms an accepted example holds.
fn cover(body: &str, shape: &str, seen: &mut BTreeMap<String, usize>) {
    let Ok(j) = Json::parse(body) else { return };
    walk(&j, shape, &mut |sh, f, v| {
        *seen.entry(format!("field {}.{}", sh, f)).or_insert(0) += 1;
        if let Some(w) = v.as_str() {
            if VALUES.iter().any(|(s, ff, ws)| *s == sh && *ff == f && ws.contains(&w)) {
                *seen.entry(format!("value {}.{}={}", sh, f, w)).or_insert(0) += 1;
            }
        }
        if kid(sh, f) == Some(Kid::List("order")) {
            for o in v.as_arr().into_iter().flatten() {
                if let Ok(o) = Order::read(o, "order") {
                    *seen.entry(format!("order {}", o.form())).or_insert(0) += 1;
                }
            }
        }
    });
}

/// Counts each key of an accepted example that is not a field of its shape.
fn unknown_in(body: &str, shape: &str, line: usize, zero: &mut BTreeMap<&'static str, usize>, problems: &mut Vec<String>) {
    let Ok(j) = Json::parse(body) else { return };
    let mut out = vec![];
    unknown_fields(&j, shape, "", &mut out);
    for f in out {
        bump(zero, "example_fields_unknown", format!("line {}: {} is not a field of the contract", line, f), problems);
    }
}

/// The keys of `j` read as shape `sh` that no shape names, as paths in the parser's form (`a.b[0].c`).
fn unknown_fields(j: &Json, sh: &str, path: &str, out: &mut Vec<String>) {
    let Some(m) = j.as_obj() else { return };
    let at = |k: &str| if path.is_empty() { k.to_string() } else { format!("{}.{}", path, k) };
    for (k, v) in m {
        match kid(sh, k) {
            None => out.push(at(k)),
            Some(Kid::Leaf) => {}
            Some(Kid::Obj(s)) => unknown_fields(v, s, &at(k), out),
            Some(Kid::List(s) | Kid::OneOrList(s)) => match v {
                Json::Arr(a) => a.iter().enumerate().for_each(|(i, x)| unknown_fields(x, s, &format!("{}[{}]", at(k), i), out)),
                _ => unknown_fields(v, s, &at(k), out),
            },
        }
    }
}

/// Every move an order or an offer position of an example names must be a move of the sets given before: those
/// of the accepted `battle_start` of the example's battle, else (a reply, which names no battle, or a battle with
/// no `battle_start` of its own) those of the last accepted `battle_start` before it. An offer position whose
/// `mon` is one of the sets is held to that set's moves.
fn moves_in_sets(doc: &Doc, zero: &mut BTreeMap<&'static str, usize>, problems: &mut Vec<String>) {
    type Team = Vec<(String, Vec<String>)>;
    let mut teams: BTreeMap<String, Team> = BTreeMap::new();
    let mut last: Option<Team> = None;
    for ex in &doc.examples {
        let Ok(j) = Json::parse(&ex.body) else { continue };
        let ty = j.get("type").and_then(|t| t.as_str()).filter(|t| TYPES.contains(t));
        let battle = j.get("battle").and_then(|b| b.as_str()).map(str::to_string);
        let shape = match (&ex.mark, ty) {
            (Mark::Reply, _) => check_reply_text(&ex.body).ok().and_then(|k| shape_of(&j, k)),
            (Mark::Ok | Mark::Error(..), Some(t)) => Some(t),
            _ => None,
        };
        let Some(shape) = shape else { continue };
        if ex.mark == Mark::Ok && ty == Some(TYPES[0]) {
            let team: Team = j
                .get("own_team")
                .and_then(|t| t.as_arr())
                .into_iter()
                .flatten()
                .filter_map(|s| {
                    let moves = s.get("moves")?.as_arr()?.iter().filter_map(|m| m.as_str().map(str::to_string)).collect();
                    Some((s.get("species")?.as_str()?.to_string(), moves))
                })
                .collect();
            if let Some(b) = &battle {
                teams.insert(b.clone(), team.clone());
            }
            last = Some(team);
            continue;
        }
        let team = battle.as_ref().and_then(|b| teams.get(b)).or(last.as_ref());
        let mut named: Vec<(String, Option<String>)> = vec![];
        walk(&j, shape, &mut |sh, f, v| match (sh, f) {
            ("order", "move") => named.extend(v.as_str().map(|m| (m.to_string(), None))),
            ("offer", "positions") => {
                for p in v.as_arr().into_iter().flatten() {
                    let mon = p.get("mon").and_then(|m| m.as_str()).map(str::to_string);
                    for m in p.get("moves").and_then(|m| m.as_arr()).into_iter().flatten().filter_map(|m| m.as_str()) {
                        named.push((m.to_string(), mon.clone()));
                    }
                }
            }
            _ => {}
        });
        for (mv, mon) in named {
            let ok = team.is_some_and(|t| match mon.as_deref().and_then(|x| t.iter().find(|s| s.0 == x)) {
                Some(set) => set.1.contains(&mv),
                None => t.iter().any(|s| s.1.contains(&mv)),
            });
            if !ok {
                let whose = mon.map(|x| format!(" of {}", x)).unwrap_or_default();
                bump(zero, "moves_not_in_sets", format!("line {}: move {}{} is not a move of the sets given before", ex.line, mv, whose), problems);
            }
        }
    }
}

/// Whether a reply's `notes.pair` agrees with its orders, position `a` with the left choice (the file's reply
/// examples are of sides that are not mirrored). None: no pair or no orders.
fn pair_agrees(body: &str) -> Option<bool> {
    let j = Json::parse(body).ok()?;
    let pair = int(j.get("notes")?.get("pair")?)?;
    let orders = j.get("orders")?.as_arr()?;
    Some(orders.len() == 2 && orders.iter().zip([pair / 45, pair % 45]).all(|(o, a)| Order::read(o, "order").is_ok_and(|o| action_agrees(&o, a))))
}

/// An order against a single action: pass 44, a switch 40..43, forced a non-Mega slot with no target (action 2
/// when the move is outside the slots), a move its Mega and its target (t = 2 none, 3 and 4 their `a` and `b`,
/// 1 and 0 our `a` and `b`).
fn action_agrees(o: &Order, a: i64) -> bool {
    match o {
        Order::Pass => a == 44,
        Order::Switch { .. } => (40..44).contains(&a),
        Order::Forced { .. } => a < 20 && a % 5 == 2,
        Order::Move { target, mega, .. } => {
            let t = a % 5;
            a < 40
                && (a >= 20) == *mega
                && match target {
                    None => t == 2,
                    Some(Target { side: TargetSide::Opp, pos }) => t == 3 + *pos as i64,
                    Some(Target { side: TargetSide::Own, pos }) => t == 1 - *pos as i64,
                }
        }
    }
}

/// The report as printed.
pub fn text(r: &Report, title: &str) -> String {
    let s = live_spec();
    let mut out = format!("{}\n", title);
    out.push_str(&format!(
        "live_spec: contract {}, {} types, {} unsupported, {} error codes, {} shapes, hash {:016x}\n",
        s.contract,
        s.types.len(),
        s.unsupported.len(),
        s.errors.len(),
        s.shapes.len(),
        s.hash()
    ));
    out.push_str(&format!("examples {}: ok {}, error {}, reply {}\n", r.examples, r.by_mark[0], r.by_mark[1], r.by_mark[2]));
    for p in &r.problems {
        out.push_str(&format!("  {}\n", p));
    }
    out.push_str("must be 0:\n");
    for (n, c) in &r.must_zero {
        out.push_str(&format!("  {} {}\n", n, c));
    }
    out.push_str("units (count / minimum):\n");
    let (fields, rest): (Vec<_>, Vec<_>) = r.units.iter().partition(|u| u.0.starts_with("field ") || u.0.starts_with("value "));
    for (n, c, m) in rest {
        out.push_str(&format!("  {} {} / {}\n", n, c, m));
    }
    let covered = fields.iter().filter(|u| u.1 >= u.2).count();
    out.push_str(&format!("  fields and values with an example {} / {}\n", covered, fields.len()));
    for (n, c, m) in fields.iter().filter(|u| u.1 < u.2) {
        out.push_str(&format!("  {} {} / {}\n", n, c, m));
    }
    out
}
