//! contracts/MODEL-DOUBLES-OPEN.md agrees with the code: its interface line, its generated column list (the
//! text between the `columns:begin` and `columns:end` marks), and its hand-written tables: the arrays and
//! entries of section 2, the two extra row columns and the widths line of section 6. `CG_WRITE_CONTRACT=1`
//! rewrites the generated text from the code instead of checking it.

use obs::doubles::open::{columns_markdown, ACTION, ARRAYS, CONTEXT, ENTRIES, FIELD, INTERFACE, LAST, LAST_IDS, N_ACT, N_OWN, POS, ROW, ROW_COLS, ROW_IDS};

const BEGIN: &str = "<!-- columns:begin (generated from obs/src/doubles/open.rs) -->\n";
const END: &str = "<!-- columns:end -->";

fn contract() -> (String, &'static str) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../contracts/MODEL-DOUBLES-OPEN.md");
    (std::fs::read_to_string(path).expect("contracts/MODEL-DOUBLES-OPEN.md").replace("\r\n", "\n"), path)
}

/// The text between `from` and `to` (both found in order).
fn between<'a>(doc: &'a str, from: &str, to: &str) -> &'a str {
    let i = doc.find(from).unwrap_or_else(|| panic!("{:?} in the contract", from)) + from.len();
    let j = i + doc[i..].find(to).unwrap_or_else(|| panic!("{:?} after {:?} in the contract", to, from));
    &doc[i..j]
}

/// The entries of the table rows of `text` whose first entry is a code name.
fn named_rows(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .filter(|l| l.starts_with("| `"))
        .map(|l| l.trim_matches('|').split(" | ").map(|c| c.trim().trim_matches('`').to_string()).collect())
        .collect()
}

#[test]
fn open_contract_column_list_matches_the_code() {
    let (doc, path) = contract();
    let i = doc.find(BEGIN).expect("the columns:begin mark") + BEGIN.len();
    let j = doc.find(END).expect("the columns:end mark");
    let want = columns_markdown();
    if std::env::var("CG_WRITE_CONTRACT").is_ok() {
        std::fs::write(path, format!("{}{}{}", &doc[..i], want, &doc[j..])).expect("write the contract");
        return;
    }
    assert!(doc.contains(&format!("\nInterface {},", INTERFACE)), "the contract's interface line is not {}", INTERFACE);
    assert_eq!(&doc[i..j], want, "the contract's column list differs from the code; rewrite it with CG_WRITE_CONTRACT=1 cargo test -p obs --test doubles_open_contract");
}

#[test]
fn open_contract_hand_tables_match_the_code() {
    let (doc, _) = contract();
    // section 2: the arrays (name, shape, dtype)
    let arrays = named_rows(between(&doc, "## 2. Arrays", "**Batch entries.**"));
    let got: Vec<(String, String, String)> = arrays.iter().map(|c| (c[0].clone(), c[1].clone(), c[2].clone())).collect();
    let want: Vec<(String, String, String)> = ARRAYS
        .iter()
        .map(|a| {
            let shape: Vec<String> = a.shape.iter().map(|x| x.to_string()).collect();
            (a.name.to_string(), format!("[{}]", shape.join(", ")), a.dtype.to_string())
        })
        .collect();
    assert_eq!(got, want, "section 2's arrays table");
    // the batch entries (name, dtype)
    let entries = named_rows(between(&doc, "**Batch entries.**", "An observation of the seat"));
    let got: Vec<(String, String)> = entries.iter().map(|c| (c[0].clone(), c[1].clone())).collect();
    let want: Vec<(String, String)> = ENTRIES.iter().map(|a| (a.name.to_string(), a.dtype.to_string())).collect();
    assert_eq!(got, want, "section 2's batch entries table");
    // the two columns rows adds
    let extra = between(&doc, "`rows` adds two columns", "**Filled differently");
    for c in &ROW_COLS[ROW_COLS.len() - 2..] {
        assert!(extra.contains(&format!("\n| {} | `{}` |", c.offset, c.name)), "section 2: column {} at {}", c.name, c.offset);
    }
    // section 6: the widths line
    let line = format!(
        "| Widths | rows {}, row ids {}, field {}, positions {}, last {} + {}, context {}, actions {} × {} × {}, pair mask {} × {} |",
        ROW, ROW_IDS, FIELD, POS, LAST, LAST_IDS, CONTEXT, N_OWN, N_ACT, ACTION, N_ACT, N_ACT
    );
    assert!(doc.lines().any(|l| l == line), "section 6's widths line, want: {}", line);
}
