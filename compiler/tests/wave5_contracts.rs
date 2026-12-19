//! Tests for Wave 5 Rattle-inspired Design-by-Contract (`requires` / `ensures`).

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
fn requires_and_ensures_on_block_and_expr_bodies() {
    let src = r#"
fn divide(a, b: i64) -> i64
    requires { b != 0i64 }
    ensures { result * b == a }
{
    return a / b
}

fn clamp_pos(x: i64) -> i64
    requires { x >= 0i64 }
    ensures { result >= 0i64 }
    = x

fn abs_checked(x: i64) -> i64
    ensures { result >= 0i64 }
{
    if x < 0i64 {
        return -x
    }
    return x
}

fn main() -> i32 {
    if divide(42i64, 6i64) == 7i64 && clamp_pos(5i64) == 5i64 && abs_checked(-9i64) == 9i64 {
        0
    } else {
        1
    }
}
"#;
    check_clean("contracts_basic.um", src);
}

#[test]
fn multiple_contracts_and_contextual_idents() {
    let src = r#"
fn bounded_add(a, b: i64) -> i64
    requires { a >= 0i64 }
    requires { b >= 0i64 }
    ensures { result >= a }
    ensures { result >= b }
{
    a + b
}

fn main() -> i32 {
    let requires = 3i64
    let ensures = 4i64
    if bounded_add(requires, ensures) == 7i64 { 0 } else { 1 }
}
"#;
    check_clean("contracts_contextual.um", src);
}

#[test]
fn contracts_on_impl_methods_check_cleanly() {
    let src = r#"
struct Counter {
    val: i64,
}

impl Counter {
    fn inc(&mut self, delta: i64) -> i64
        requires { delta > 0i64 }
        ensures { result > 0i64 }
    {
        self.val = self.val + delta
        return self.val
    }
}

fn main() -> i32 {
    let mut c = Counter { val: 0i64 }
    if c.inc(5i64) == 5i64 { 0 } else { 1 }
}
"#;
    check_clean("contracts_method.um", src);
}
