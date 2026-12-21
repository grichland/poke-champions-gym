//! contracts/MODEL-DOUBLES.md agrees with the code: its version and its generated column list (the text
//! between the `columns:begin` and `columns:end` marks). `CG_WRITE_CONTRACT=1` rewrites that text from the
//! code instead of checking it.

use obs::doubles::layout::{columns_markdown, CONTRACT_VERSION};

const BEGIN: &str = "<!-- columns:begin (generated from obs/src/doubles/layout.rs) -->\n";
const END: &str = "<!-- columns:end -->";

#[test]
fn contract_column_list_matches_the_code() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../contracts/MODEL-DOUBLES.md");
    let doc = std::fs::read_to_string(path).expect("contracts/MODEL-DOUBLES.md").replace("\r\n", "\n");
    let i = doc.find(BEGIN).expect("the columns:begin mark") + BEGIN.len();
    let j = doc.find(END).expect("the columns:end mark");
    let want = columns_markdown();
    if std::env::var("CG_WRITE_CONTRACT").is_ok() {
        std::fs::write(path, format!("{}{}{}", &doc[..i], want, &doc[j..])).expect("write the contract");
        return;
    }
    assert!(doc.contains(&format!("\nVersion {},", CONTRACT_VERSION)), "the contract's version line is not {}", CONTRACT_VERSION);
    assert_eq!(&doc[i..j], want, "the contract's column list differs from the code; rewrite it with CG_WRITE_CONTRACT=1 cargo test -p obs --test doubles_contract");
}
