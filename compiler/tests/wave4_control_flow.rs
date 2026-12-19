//! Tests for Wave 4 AI-friendly control-flow features:
//! - `if let PAT = EXPR { ... } [else { ... } | else if let ...]`
//! - `while let PAT = EXPR { ... }`
//! - per-binding `mut` preservation in `let ... else`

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
fn if_let_statement_and_expression() {
    let src = r#"
fn double_opt(v: Option<i64>) -> i64 {
    if let Option::Some(x) = v {
        x * 2i64
    } else {
        0i64
    }
}

fn main() -> i32 {
    let mut hit = 0i64
    let v = Option::Some(21i64)
    if let Option::Some(x) = v {
        hit = x
    }
    if hit == 21i64 && double_opt(v) == 42i64 && double_opt(Option::None) == 0i64 {
        0
    } else {
        1
    }
}
"#;
    check_clean("if_let_basic.um", src);
}

#[test]
fn if_let_else_if_let_chain() {
    let src = r#"
fn pick(a: Option<i64>, b: Option<i64>) -> i64 {
    if let Option::Some(x) = a {
        x
    } else if let Option::Some(y) = b {
        y + 10i64
    } else {
        -1i64
    }
}

fn classify(r: Result<i64, i64>) -> i64 {
    if let Result::Ok(v) = r {
        v
    } else if let Result::Err(e) = r {
        -e
    } else {
        0i64
    }
}

fn main() -> i32 {
    let s = pick(Option::None, Option::Some(5i64))
    let c = classify(Result::Ok(7i64))
    if s == 15i64 && c == 7i64 { 0 } else { 1 }
}
"#;
    check_clean("if_let_chain.um", src);
}

#[test]
fn while_let_drains_and_supports_break_continue() {
    let src = r#"
fn next_item(counter: &mut i64) -> Option<i64> {
    if *counter <= 0i64 {
        return Option::None
    }
    let v = *counter
    *counter = *counter - 1i64
    return Option::Some(v)
}

fn main() -> i32 {
    let mut n = 6i64
    let mut sum = 0i64
    while let Option::Some(x) = next_item(&mut n) {
        if x == 3i64 {
            continue
        }
        if x == 1i64 {
            break
        }
        sum = sum + x
    }
    if sum == 17i64 { 0 } else { 1 }
}
"#;
    check_clean("while_let.um", src);
}

#[test]
fn let_else_preserves_inner_and_outer_mut() {
    let src = r#"
fn bump_inner(v: Option<i64>) -> i64 {
    let Option::Some(mut x) = v else {
        return -1i64
    }
    x = x + 1i64
    return x
}

fn bump_outer(v: Option<i64>) -> i64 {
    let mut Option::Some(x) = v else {
        return -1i64
    }
    x = x + 2i64
    return x
}

fn bump_tuple(v: Option<(i64, i64)>) -> i64 {
    let Option::Some((mut a, b)) = v else {
        return -1i64
    }
    a = a + b
    return a
}

fn main() -> i32 {
    if bump_inner(Option::Some(4i64)) == 5i64
        && bump_outer(Option::Some(4i64)) == 6i64
        && bump_tuple(Option::Some((3i64, 4i64))) == 7i64
    {
        0
    } else {
        1
    }
}
"#;
    check_clean("let_else_mut.um", src);
}
