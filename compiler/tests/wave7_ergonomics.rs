//! Tests for Wave 7 ergonomics:
//! - struct-literal field expected-type hinting (`User { nickname: Option::None }`)
//! - loop `invariant { ... }` entry check on 0-iteration `while` loops

use umayc::analyze_source;

fn check_clean(name: &str, src: &str) {
    let (diags, map) = analyze_source(name, src);
    let rendered = umayc::render_all(&diags, &map, false);
    assert!(
        diags.is_empty(),
        "expected clean analysis for {name}, got:\n{rendered}\n---\n{src}"
    );
}

#[test]
fn struct_literal_hints_option_none_and_result() {
    let src = r#"
struct User {
    id: i64,
    nickname: Option<i64>,
    status: Result<i64, i64>,
}

fn main() -> i32 {
    let u = User {
        id: 1i64,
        nickname: Option::None,
        status: Result::Ok(200i64),
    }
    if u.id == 1i64 { 0 } else { 1 }
}
"#;
    check_clean("struct_hint.um", src);
}

#[test]
fn zero_iteration_while_invariant_checks_cleanly() {
    let src = r#"
fn main() -> i32 {
    let x = 5i64
    while false invariant { x >= 0i64 } {
        let _ = x
    }
    return 0
}
"#;
    check_clean("while_entry_invariant.um", src);
}
