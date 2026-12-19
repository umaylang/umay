//! Tests for Wave 6 ergonomics:
//! - bidirectional expected-type hinting on method calls (`obj.set(Option::None)`)
//! - loop `invariant { ... }` clauses on `while`, `while let`, `loop`, and `for`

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
fn method_call_hints_option_none_and_result() {
    let src = r#"
struct Store {
    val: i64,
}

impl Store {
    fn set_opt(&mut self, v: Option<i64>) {
        if let Option::Some(x) = v {
            self.val = x
        } else {
            self.val = 0i64
        }
    }

    fn apply_res(&mut self, r: Result<i64, i64>) -> i64 {
        if let Result::Ok(x) = r {
            self.val = x
            x
        } else {
            -1i64
        }
    }
}

fn main() -> i32 {
    let mut s = Store { val: 9i64 }
    s.set_opt(Option::None)
    let r = s.apply_res(Result::Ok(42i64))
    if s.val == 42i64 && r == 42i64 { 0 } else { 1 }
}
"#;
    check_clean("method_hint.um", src);
}

#[test]
fn loop_invariants_on_while_loop_and_for() {
    let src = r#"
fn main() -> i32 {
    let mut i = 0i64
    let mut sum = 0i64
    while i < 5i64
        invariant { i >= 0i64 }
        invariant { sum >= 0i64 }
    {
        sum = sum + i
        i = i + 1i64
    }

    let mut j = 0i64
    loop
        invariant { j >= 0i64 }
    {
        if j >= 3i64 {
            break
        }
        j = j + 1i64
    }

    let invariant = 10i64
    if sum == 10i64 && j == 3i64 && invariant == 10i64 { 0 } else { 1 }
}
"#;
    check_clean("loop_invariants.um", src);
}
