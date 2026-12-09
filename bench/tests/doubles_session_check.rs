//! The exit status of `doubles_session_check`: the contract file passes; a wrong mark, a missing section, a
//! renamed field, a field the contract does not name, a cut reply with orders or picks and a move no set holds
//! are caught on small made-up files and on copies of the contract; later sections and bad arguments exit 2.

use std::path::PathBuf;
use std::process::Command;

/// Runs the tool from the repository root: its exit code and printed report.
fn run(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_doubles_session_check"))
        .args(args)
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
        .output()
        .expect("the tool runs");
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.code().unwrap_or(-1), text)
}

/// Writes `text` to a file of its own in the temp folder; the path.
fn temp(name: &str, text: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("doubles_session_check_{}_{}.md", std::process::id(), name));
    std::fs::write(&p, text).unwrap();
    p
}

fn check_file(name: &str, text: &str) -> (i32, String) {
    let p = temp(name, text);
    let r = run(&["--section", "contract", "--file", p.to_str().unwrap()]);
    let _ = std::fs::remove_file(&p);
    r
}

const ERROR_TABLE: &str = "| Code | When |\n|---|---|\n| `bad_json` | a |\n| `bad_type` | a |\n| `bad_version` | a |\n| `no_battle` | a |\n| `bad_field` | a |\n| `bad_picks` | a |\n| `bad_lines` | a |\n| `unsupported` | a |\n| `ruleset` | a |\n";

/// A small made-up contract with every required section and two examples; `mark` is the second one's.
fn small(mark: &str, notes_heading: bool) -> String {
    let mut s = String::from("# A small contract\n\nVersion 0.1, made up for a test.\n\n## 2. Messages from the controller to CG\n\nAll have `v`, `battle` and `type`.\n\n");
    s.push_str("### 2.1 `battle_start`\n\n### 2.2 `preview_request`\n\n```example ok\n{\"v\":\"0.1\",\"battle\":\"b-1\",\"type\":\"preview_request\"}\n```\n\n");
    s.push_str(&format!("### 2.3 `lines`\n\n```example {}\n{{\"v\":\"0.1\",\"battle\":\"b-1\",\"type\":\"lines\",\"lines\":[\"|\"]}}\n```\n\n", mark));
    s.push_str("### 2.4 `decision_request`\n\n### 2.5 `battle_end`\n\n### 2.6 `status`\n\n### 2.7 Not in version 0.1\n\n`events` and `screen_messages`.\n\n");
    s.push_str("## 6. Messages from CG\n\n### 6.1 Orders\n\n### 6.2 Picks\n\n");
    if notes_heading {
        s.push_str("### 6.3 Notes\n\n");
    }
    s.push_str("### 6.4 Status\n\n### 7.2 Errors\n\n");
    s.push_str(ERROR_TABLE);
    s.push_str("\n## 11. Conformance\n\nAll examples as marked.\n");
    s
}

#[test]
fn the_contract_file_passes() {
    let (code, text) = run(&["--section", "contract", "--file", "contracts/LIVE-DOUBLES.md"]);
    assert_eq!(code, 0, "{}", text);
    assert!(text.contains("\nPASS") && text.contains("verdict_differs 0"), "{}", text);
}

#[test]
fn a_wrong_mark_is_caught() {
    let (_, right) = check_file("right", &small("ok", true));
    assert!(right.contains("verdict_differs 0") && right.contains("sections_missing 0"), "{}", right);
    let (code, wrong) = check_file("wrong", &small("error bad_lines", true));
    assert_eq!(code, 1, "{}", wrong);
    assert!(wrong.contains("verdict_differs 1") && wrong.contains("marked error bad_lines, read as ok"), "{}", wrong);
    let (code, bad) = check_file("badmark", &small("error not_a_code", true));
    assert_eq!(code, 1, "{}", bad);
    assert!(bad.contains("marks_bad 1"), "{}", bad);
}

#[test]
fn a_missing_section_is_caught() {
    let (code, text) = check_file("nonotes", &small("ok", false));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("missing section: Notes") && text.contains("sections_missing 1"), "{}", text);
    // a message type with no section, and a section that is no type
    let (_, text) = check_file("notype", &small("ok", true).replace("### 2.5 `battle_end`", "### 2.5 `battle_over`"));
    assert!(text.contains("types_without_section 1") && text.contains("sections_without_type 1"), "{}", text);
}

#[test]
fn a_renamed_field_in_the_contract_is_caught() {
    let real = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../contracts/LIVE-DOUBLES.md")).unwrap();
    let from = r#""fallback":{"seq":1,"orders":"#;
    assert_eq!(real.matches(from).count(), 1);
    // a field the contract does not name: refused, so the example marked ok fails
    let (code, text) = check_file("renamed", &real.replace(from, r#""fallback":{"seq":1,"order":"#));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("verdict_differs 1") && text.contains("marked ok, read as error bad_field (fallback.order)"), "{}", text);
    // a field of the code that the file does not name
    let (code, text) = check_file("unnamed", &real.replace("`deadline_ms` | optional: time CG has to answer", "`deadline` | optional: time CG has to answer"));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("table_fields_unknown 1"), "{}", text);
}

#[test]
fn later_sections_and_bad_arguments_exit_2() {
    let (code, text) = run(&["--section", "all"]);
    assert_eq!(code, 2, "{}", text);
    assert!(text.contains("not built yet"), "{}", text);
    // a built section without its input
    for (s, why) in [("reader", "unknown source  (set, engine)"), ("agree", "section agree takes --source set"), ("refuse", "--section refuse needs --teams"), ("picker", "--section picker needs --teams or --set")] {
        let (code, text) = run(&["--section", s]);
        assert_eq!(code, 2, "{}", text);
        assert!(text.contains(why), "{}: {}", s, text);
    }
    assert_eq!(run(&["--section", "nothing"]).0, 2);
    assert_eq!(run(&["--section", "contract", "--max-seconds", "601"]).0, 2);
    assert_eq!(run(&["--file", "contracts/LIVE-DOUBLES.md"]).0, 2);
}

fn real() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../contracts/LIVE-DOUBLES.md")).unwrap()
}

#[test]
fn a_field_table_without_a_row_is_caught() {
    let real = real();
    let row = "| `deadline_ms` | optional: time CG has to answer |\n";
    assert_eq!(real.matches(row).count(), 1);
    let (code, text) = check_file("norow", &real.replace(row, ""));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("table_fields_missing 1") && text.contains("field deadline_ms of decision_request has no row"), "{}", text);
    let row = "| `mask_source` | `offer` or `derived` |\n";
    assert_eq!(real.matches(row).count(), 1);
    let (code, text) = check_file("nonote", &real.replace(row, ""));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("table_fields_missing 1"), "{}", text);
}

#[test]
fn the_stated_hash_is_compared() {
    let real = real();
    let at = real.find("The hash of this version is `").unwrap() + "The hash of this version is `".len();
    let stated = &real[at..at + 16];
    let other = if stated.starts_with('0') { format!("1{}", &stated[1..]) } else { format!("0{}", &stated[1..]) };
    let (code, text) = check_file("hash", &real.replacen(stated, &other, 1));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("hash_differs 1"), "{}", text);
    let (code, text) = check_file("nohash", &real.replace("The hash of this version is `", "The hash is `"));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("hash_differs 1") && text.contains("states hash (none)"), "{}", text);
}

#[test]
fn a_pair_that_does_not_match_its_orders_is_caught() {
    let real = real();
    // each wrong pair holds a choice of another kind, target or Mega than its order
    for (from, to) in [(r#""pair":149"#, r#""pair":150"#), (r#""pair":2022"#, r#""pair":2010"#), (r#""pair":359"#, r#""pair":1"#), (r#""pair":484"#, r#""pair":1250"#)] {
        assert!(real.contains(from), "{}", from);
        let (code, text) = check_file("pair", &real.replacen(from, to, 1));
        assert_eq!(code, 1, "{} -> {}: {}", from, to, text);
        assert!(text.contains("pair_differs 1"), "{} -> {}: {}", from, to, text);
    }
}

#[test]
fn an_error_naming_another_field_is_caught() {
    let real = real();
    let from = "```example error bad_field when\n";
    assert_eq!(real.matches(from).count(), 1);
    let (code, text) = check_file("what", &real.replace(from, "```example error bad_field kind\n"));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("verdict_differs 1") && text.contains("read as naming when"), "{}", text);
    let (code, text) = check_file("what4", &real.replace(from, "```example error bad_field when extra\n"));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("marks_bad 1"), "{}", text);
}

#[test]
fn unknown_fields_are_refused_in_the_file() {
    let real = real();
    let (code, text) = run(&["--section", "contract", "--file", "contracts/LIVE-DOUBLES.md"]);
    assert_eq!(code, 0, "{}", text);
    assert!(text.contains("error bad_field on a field the contract does not name 3 / 3") && text.contains("example_fields_unknown 0"), "{}", text);
    // an example marked ok that holds such a field: at the top level, and nested
    let win = r#"{"v":"0.1","battle":"b-0001","type":"battle_end","result":"win"}"#;
    assert_eq!(real.matches(win).count(), 1);
    let (code, text) = check_file("top", &real.replace(win, r#"{"v":"0.1","battle":"b-0001","type":"battle_end","result":"win","screen":"result"}"#));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("verdict_differs 1") && text.contains("read as error bad_field (screen)"), "{}", text);
    let offer = r#""pass":false}]}}"#;
    let at = real.find(offer).unwrap();
    let nested = format!("{}{}{}", &real[..at], r#""pass":false,"hint":1}]}}"#, &real[at + offer.len()..]);
    let (code, text) = check_file("nested", &nested);
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("verdict_differs 1") && text.contains("(offer.positions[1].hint)"), "{}", text);
    // an error example whose field is taken out reads as ok, and the unit falls below its minimum
    let timer = r#""pass":false,"timer":31}"#;
    assert_eq!(real.matches(timer).count(), 1);
    let (code, text) = check_file("timer", &real.replace(timer, r#""pass":false}"#));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("marked error bad_field, read as ok") && text.contains("does not name 2 < 3"), "{}", text);
    // an error example naming a field the contract names does not count for the unit
    let tap = "```example error bad_field refused.orders[0].tap\n";
    assert_eq!(real.matches(tap).count(), 1);
    // the order's unknown field is null: refused by its name alone, not by its value
    assert_eq!(real.matches(r#""mega":false,"tap":null}"#).count(), 1);
    let named = real.replace(tap, "```example error bad_field refused.orders[0].mega\n").replace(r#""mega":false,"tap":null}"#, r#""mega":2}"#);
    let (code, text) = check_file("named", &named);
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("verdict_differs 0") && text.contains("does not name 2 < 3"), "{}", text);
    // an example mark with a word the tool does not know is a bad mark
    let (code, text) = check_file("declared", &small("ok extra", true));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("marks_bad 1"), "{}", text);
}

#[test]
fn a_cut_reply_with_orders_or_picks_is_caught() {
    let real = real();
    let turn = r#"{"seq":15,"notes":{"cut":true,"#;
    let preview = r#"{"notes":{"cut":true,"kind":"preview","anomalies":0,"#;
    assert_eq!(real.matches(turn).count(), 1);
    assert_eq!(real.matches(preview).count(), 1);
    for (name, from, to) in [
        ("orders", turn, r#"{"seq":15,"orders":[{"kind":"pass"},{"kind":"pass"}],"notes":{"cut":true,"#),
        ("pair", turn, r#"{"seq":15,"notes":{"pair":2024,"cut":true,"#),
        ("replayed", turn, r#"{"seq":15,"replayed":true,"notes":{"cut":true,"#),
        ("last_resort", turn, r#"{"seq":15,"notes":{"last_resort":true,"cut":true,"#),
        ("picks", preview, r#"{"picks":[0,1,2,3],"notes":{"cut":true,"kind":"preview","anomalies":0,"#),
    ] {
        let (code, text) = check_file(&format!("cut_{}", name), &real.replacen(from, to, 1));
        assert_eq!(code, 1, "{}: {}", name, text);
        assert!(text.contains("verdict_differs 1") && text.contains("marked reply, not a reply of the contract"), "{}: {}", name, text);
    }
    // the note `replayed` is allowed: a cut reply to a replayed request
    let (code, text) = check_file("cut_noted", &real.replacen(turn, r#"{"seq":15,"notes":{"replayed":true,"cut":true,"#, 1));
    assert_eq!(code, 0, "{}", text);
    // without its cut examples the file has no reply of kind cut
    let (code, text) = check_file("nocut", &real.replace(turn, r#"{"seq":15,"notes":{"cut":false,"last_resort":true,"#).replace(preview, r#"{"picks":[0,1,2,5],"notes":{"cut":false,"kind":"preview","anomalies":0,"#));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("reply cut 0 < 1"), "{}", text);
}

#[test]
fn a_move_no_set_holds_is_caught() {
    let real = real();
    // an order (a refusal's forced order), a reply's order, an offer's move of another Pokémon of the team
    let forced = r#""refused":{"orders":[{"kind":"forced","move":"flareblitz"}"#;
    assert_eq!(real.matches(forced).count(), 1);
    let (code, text) = check_file("forced", &real.replace(forced, r#""refused":{"orders":[{"kind":"forced","move":"outrage"}"#));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("moves_not_in_sets 1") && text.contains("move outrage is not a move of the sets given before"), "{}", text);
    let reply = r#"{"seq":4,"orders":[{"kind":"forced","move":"flareblitz"}"#;
    assert_eq!(real.matches(reply).count(), 1);
    let (code, text) = check_file("reply", &real.replace(reply, r#"{"seq":4,"orders":[{"kind":"forced","move":"earthquake"}"#));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("moves_not_in_sets 1"), "{}", text);
    let offer = r#"{"mon":"whimsicott","moves":["moonblast","tailwind""#;
    assert_eq!(real.matches(offer).count(), 1);
    let (code, text) = check_file("offer", &real.replace(offer, r#"{"mon":"whimsicott","moves":["moonblast","flareblitz""#));
    assert_eq!(code, 1, "{}", text);
    assert!(text.contains("moves_not_in_sets 1") && text.contains("move flareblitz of whimsicott"), "{}", text);
}
