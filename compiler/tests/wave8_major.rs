//! Tests for Wave 8 major AI-native language update:
//! - `old(expr)` inside `ensures { ... }` postconditions
//! - `#[derive(PartialEq)]` for primitives, `Bytes`, and nested structs
//! - bidirectional expected-type hinting on assignment RHS, `if`/`else`, and `match`
//! - prelude assertion helpers (`assert`, `assert_msg`, `assert_eq_*`)

use umayc::{analyze_source, parse_source};

fn check_clean(name: &str, src: &str) {
    let (diags, map) = analyze_source(name, src);
    let rendered = umayc::render_all(&diags, &map, false);
    assert!(
        diags.is_empty(),
        "expected clean analysis for {name}, got:\n{rendered}\n---\n{src}"
    );
}

#[test]
fn old_expr_in_ensures_checks_cleanly() {
    let src = r#"
struct Counter {
    val: i64,
}

impl Counter {
    fn inc(&mut self, delta: i64) -> i64
        requires { delta > 0i64 }
        ensures { result == old(self.val) + delta }
        ensures { self.val == old(self.val) + delta }
    {
        self.val = self.val + delta
        return self.val
    }
}

fn main() -> i32 {
    let mut c = Counter { val: 10i64 }
    let r = c.inc(5i64)
    assert_eq_i64(r, 15i64)
    assert_eq_i64(c.val, 15i64)
    return 0
}
"#;
    check_clean("old_contract.um", src);
}

#[test]
fn derive_partial_eq_with_bytes_and_nested_struct() {
    let src = r#"
#[derive(Default, PartialEq)]
struct Meta {
    version: i64,
    active: bool,
}

#[derive(Default, PartialEq)]
struct User {
    name: Bytes,
    age: i64,
    meta: Meta,
}

fn main() -> i32 {
    let a = User {
        name: Bytes::from_str("umay"),
        age: 3i64,
        meta: Meta { version: 1i64, active: true },
    }
    let b = User {
        name: Bytes::from_str("umay"),
        age: 3i64,
        meta: Meta { version: 1i64, active: true },
    }
    let c = User {
        name: Bytes::from_str("other"),
        age: 3i64,
        meta: Meta { version: 1i64, active: true },
    }
    assert_eq_bool(a.eq(&b), true)
    assert_eq_bool(a.eq(&c), false)
    return 0
}
"#;
    check_clean("derive_partial_eq.um", src);
}

#[test]
fn derive_partial_eq_rejects_generic_struct_with_e0115() {
    let src = r#"
#[derive(PartialEq)]
struct Wrap<T> {
    inner: T,
}
"#;
    let (out, _map) = parse_source("derive_eq_generic.um", src);
    assert!(
        out.diagnostics.items().iter().any(|d| d.code == "E0115"),
        "expected E0115, got: {:?}",
        out.diagnostics
    );
}

#[test]
fn bidirectional_hinting_assign_if_and_match() {
    let src = r#"
fn main() -> i32 {
    let mut x: Option<i64> = Option::Some(1i64)
    x = Option::None

    let flag = true
    let y: Option<i64> = if flag { Option::None } else { Option::Some(2i64) }

    let k = 0i64
    let z: Option<i64> = match k {
        0i64 => Option::None,
        _ => Option::Some(9i64),
    }

    let r: Result<i64, i64> = if flag { Result::Ok(7i64) } else { Result::Err(1i64) }
    assert(x.is_none())
    assert(y.is_none())
    assert(z.is_none())
    if let Result::Ok(v) = r {
        assert_eq_i64(v, 7i64)
    }
    assert_eq_str("umay", "umay")
    return 0
}
"#;
    check_clean("full_hinting.um", src);
}
