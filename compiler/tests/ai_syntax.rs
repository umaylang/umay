//! Tests for AI-friendly, low-boilerplate additive syntax:
//! - expression-bodied functions: `fn f(x: i64) -> i64 = x + 1`
//! - grouped parameter types:   `fn add(a, b: i64) -> i64 = a + b`
//! - pipeline operator `|>`:    `x |> f |> g(1) |> s.m(2)`
//! - match scrutinee disambiguation (no struct-literal misparse)

use umayc::ast::{ExprKind, Item, StmtKind};
use umayc::{analyze_source, fmt, parse_source};

fn check_clean(src: &str) {
    let (diags, map) = analyze_source("ai_syntax.um", src);
    let rendered = umayc::render_all(&diags, &map, false);
    assert!(
        diags.is_empty(),
        "expected clean analysis, got:\n{rendered}\n---\n{src}"
    );
}

#[test]
fn expr_bodied_fn_parses_and_checks() {
    let src = r#"
fn double(x: i64) -> i64 = x * 2
fn is_positive(x: i64) -> bool = x > 0
pub fn answer() -> i64 = 42

fn main() -> i64 = double(answer())
"#;
    let (out, map) = parse_source("ai_syntax.um", src);
    assert!(
        out.diagnostics.is_empty(),
        "{}",
        umayc::render_all(&out.diagnostics, &map, false)
    );
    assert_eq!(out.program.items.len(), 4);
    for item in &out.program.items {
        let Item::Fn(f) = item else { panic!("expected fn") };
        let body = f.body.as_ref().expect("expr body should lower to Block");
        assert!(body.stmts.is_empty());
        assert!(body.tail.is_some());
    }
    check_clean(src);
}

#[test]
fn grouped_params_parse_and_check() {
    let src = r#"
fn add(a, b: i64) -> i64 = a + b
fn clamp(x, lo, hi: i64) -> i64 = if x < lo { lo } else if x > hi { hi } else { x }
fn mixed(a, b: i64, flag: bool) -> i64 = if flag { add(a, b) } else { a }
fn ignore_pair(_, _: i64) -> i64 = 0

fn main() -> i64 {
    let x = clamp(15, 0, 10)
    let y = mixed(x, 2, true)
    ignore_pair(x, y) + y
}
"#;
    let (out, map) = parse_source("ai_syntax.um", src);
    assert!(
        out.diagnostics.is_empty(),
        "{}",
        umayc::render_all(&out.diagnostics, &map, false)
    );
    let Item::Fn(add_fn) = &out.program.items[0] else {
        panic!("expected fn")
    };
    assert_eq!(add_fn.params.len(), 2);
    assert_eq!(add_fn.params[0].name.as_deref(), Some("a"));
    assert_eq!(add_fn.params[1].name.as_deref(), Some("b"));
    assert_eq!(format!("{:?}", add_fn.params[0].ty), format!("{:?}", add_fn.params[1].ty));

    let Item::Fn(clamp_fn) = &out.program.items[1] else {
        panic!("expected fn")
    };
    assert_eq!(clamp_fn.params.len(), 3);
    assert_eq!(format!("{:?}", clamp_fn.params[0].ty), format!("{:?}", clamp_fn.params[2].ty));

    check_clean(src);
}

#[test]
fn grouped_params_missing_type_reports_e0113() {
    let src = "fn bad(a, b) -> i64 = a";
    let (out, _map) = parse_source("ai_syntax.um", src);
    assert!(
        out.diagnostics.items().iter().any(|d| d.code == "E0113"),
        "expected E0113, got: {:?}",
        out.diagnostics
    );
}

#[test]
fn grouped_params_invalid_second_param_breaks_cleanly() {
    let src = "fn bad(a: i64, 123) -> i64 = a";
    let (out, _map) = parse_source("ai_syntax.um", src);
    assert!(
        out.diagnostics.items().iter().any(|d| d.code == "E0112"),
        "expected E0112, got: {:?}",
        out.diagnostics
    );
}

#[test]
fn pipeline_operator_desugars_and_checks() {
    let src = r#"
fn inc(x: i64) -> i64 = x + 1
fn add(a, b: i64) -> i64 = a + b
fn mul(a, b: i64) -> i64 = a * b

fn compute(x: i64) -> i64 =
    x + 1
        |> inc
        |> add(3)
        |> mul(2)

fn main() -> i64 = compute(4)
"#;
    let (out, map) = parse_source("ai_syntax.um", src);
    assert!(
        out.diagnostics.is_empty(),
        "{}",
        umayc::render_all(&out.diagnostics, &map, false)
    );
    // Verify left-associative desugaring: mul(add(inc(x + 1), 3), 2)
    let Item::Fn(compute_fn) = &out.program.items[3] else {
        panic!("expected fn")
    };
    let tail = compute_fn.body.as_ref().unwrap().tail.as_ref().unwrap();
    match &tail.kind {
        ExprKind::Call { callee, args, .. } => {
            assert_eq!(args.len(), 2);
            assert!(matches!(callee.kind, ExprKind::Ident(ref s) if s == "mul"));
            match &args[0].kind {
                ExprKind::Call { callee: inner_callee, args: inner_args, .. } => {
                    assert_eq!(inner_args.len(), 2);
                    assert!(matches!(inner_callee.kind, ExprKind::Ident(ref s) if s == "add"));
                }
                other => panic!("expected inner Call, got {other:?}"),
            }
        }
        other => panic!("expected Call, got {other:?}"),
    }
    check_clean(src);
}

#[test]
fn pipeline_into_method_call_inserts_first_arg() {
    let src = r#"
struct Acc { base: i64 }

impl Acc {
    fn add_to(&self, x, bonus: i64) -> i64 = self.base + x + bonus
}

fn main() -> i64 {
    let acc = Acc { base: 10 }
    5 |> acc.add_to(2)
}
"#;
    let (out, map) = parse_source("ai_syntax.um", src);
    assert!(
        out.diagnostics.is_empty(),
        "{}",
        umayc::render_all(&out.diagnostics, &map, false)
    );
    let Item::Fn(main_fn) = &out.program.items[2] else {
        panic!("expected fn")
    };
    let tail = main_fn.body.as_ref().unwrap().tail.as_ref().unwrap();
    assert!(matches!(
        &tail.kind,
        ExprKind::MethodCall { method, args, .. } if method == "add_to" && args.len() == 2
    ));
    check_clean(src);
}

#[test]
fn match_scrutinee_does_not_parse_as_struct_literal() {
    let src = r#"
fn classify(x: i64) -> i64 = match x {
    0 | 1 => 10,
    _ => 20,
}

fn main() -> i64 = classify(1)
"#;
    check_clean(src);
}

#[test]
fn pipeline_and_expr_fn_fmt_roundtrip() {
    let src = "fn add(a, b: i64) -> i64 = a + b\nfn main() -> i64 = 1 |> add(2)\n";
    let first = fmt::format(src);
    assert_eq!(first.errors, 0);
    let second = fmt::format(&first.text);
    assert_eq!(second.errors, 0);
    assert_eq!(first.text, second.text, "fmt must be idempotent");
}

#[test]
fn expr_bodied_methods_work_in_impl_blocks() {
    let src = r#"
struct Vec2 { x: i64, y: i64 }

impl Vec2 {
    fn new(x, y: i64) -> Vec2 = Vec2 { x, y }
    fn dot(&self, other: Vec2) -> i64 = self.x * other.x + self.y * other.y
}

fn main() -> i64 {
    let a = Vec2::new(2, 3)
    let b = Vec2::new(4, 5)
    a.dot(b)
}
"#;
    let (out, map) = parse_source("ai_syntax.um", src);
    assert!(
        out.diagnostics.is_empty(),
        "{}",
        umayc::render_all(&out.diagnostics, &map, false)
    );
    let Item::Fn(main_fn) = &out.program.items[2] else {
        panic!("expected fn")
    };
    let stmts = &main_fn.body.as_ref().unwrap().stmts;
    assert!(matches!(stmts[0].kind, StmtKind::Let(_)));
    check_clean(src);
}
