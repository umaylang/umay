//! Wave 17 tests: `impl` method `requires` static `W0105` checks.

use umayc::parse_source;

#[test]
fn method_call_violating_requires_emits_w0105() {
    let src = r#"
struct Counter { val: i64 }

impl Counter {
    fn inc(&mut self, delta: i64) -> i64
        requires { delta > 0i64 }
    {
        self.val = self.val + delta
        return self.val
    }
}

fn main() -> i32 {
    let mut c = Counter { val: 0i64 }
    let _ = c.inc(0i64)
    let _ = c.inc(5i64)
    return 0
}
"#;
    let (out, _map) = parse_source("method_w0105.um", src);
    let count = out.diagnostics.items().iter().filter(|d| d.code == "W0105").count();
    assert_eq!(count, 1, "expected 1 W0105 warning on c.inc(0i64), got: {:?}", out.diagnostics);
}
