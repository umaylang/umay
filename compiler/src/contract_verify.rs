//! Optional bounded interval and constant-flow static verifier for UMAY.
//!
//! Invoked via `umay check --verify-contracts <file>`. Checks plain UMAY code
//! without any separate proof language:
//! - `W0106`: division or remainder by zero (`/` or `%`) when the divisor's
//!   tracked value is constant `0` or its interval includes `0` on a reachable
//!   unsafe branch.
//! - `W0107`: out-of-bounds indexing into a fixed-size array literal (`arr[idx]`)
//!   when the index interval violates `0 <= idx < len`.
//!
//! Propagates top-level `const` bindings, immutable local `let` bindings,
//! interval arithmetic (`+`, `-`, `*`), and branch-guard facts (`==`, `!=`,
//! `<`, `<=`, `>`, `>=`) with zero external dependencies.

use std::collections::HashMap;

use crate::ast::*;
use crate::diagnostics::Diagnostic;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Interval {
    min: i128,
    max: i128,
}

impl Interval {
    fn exact(v: i128) -> Self {
        Interval { min: v, max: v }
    }

    fn is_zero(self) -> bool {
        self.min == 0 && self.max == 0
    }

    fn contains(self, v: i128) -> bool {
        self.min <= v && v <= self.max
    }

    fn add(self, rhs: Self) -> Option<Self> {
        Some(Interval {
            min: self.min.checked_add(rhs.min)?,
            max: self.max.checked_add(rhs.max)?,
        })
    }

    fn sub(self, rhs: Self) -> Option<Self> {
        Some(Interval {
            min: self.min.checked_sub(rhs.max)?,
            max: self.max.checked_sub(rhs.min)?,
        })
    }

    fn mul(self, rhs: Self) -> Option<Self> {
        let p1 = self.min.checked_mul(rhs.min)?;
        let p2 = self.min.checked_mul(rhs.max)?;
        let p3 = self.max.checked_mul(rhs.min)?;
        let p4 = self.max.checked_mul(rhs.max)?;
        Some(Interval {
            min: p1.min(p2).min(p3).min(p4),
            max: p1.max(p2).max(p3).max(p4),
        })
    }

    fn intersect(self, other: Self) -> Option<Self> {
        let lo = self.min.max(other.min);
        let hi = self.max.min(other.max);
        (lo <= hi).then_some(Interval { min: lo, max: hi })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fact {
    Int(Interval),
    Bool(bool),
}

#[derive(Default, Clone)]
struct Env {
    facts: HashMap<String, Fact>,
    array_lens: HashMap<String, usize>,
}

/// Runs bounded static contract and safety checks on a parsed program.
pub fn verify_program(program: &Program) -> Vec<Diagnostic> {
    let mut base = Env::default();
    for item in &program.items {
        if let Item::Const(c) = item {
            if let Some(v) = eval_fact(&c.value, &base) {
                base.facts.insert(c.name.clone(), v);
            }
        }
    }

    let mut out = Vec::new();
    for item in &program.items {
        match item {
            Item::Fn(f) => {
                if let Some(body) = &f.body {
                    let mut env = base.clone();
                    check_block(body, &mut env, &mut out);
                }
            }
            Item::Impl(imp) => {
                for m in &imp.methods {
                    if let Some(body) = &m.body {
                        let mut env = base.clone();
                        check_block(body, &mut env, &mut out);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn eval_fact(expr: &Expr, env: &Env) -> Option<Fact> {
    match &expr.kind {
        ExprKind::IntLit { value, .. } => Some(Fact::Int(Interval::exact(*value as i128))),
        ExprKind::BoolLit(b) => Some(Fact::Bool(*b)),
        ExprKind::Ident(name) => env.facts.get(name).copied(),
        ExprKind::Unary { op: UnaryOp::Neg, operand } => match eval_fact(operand, env)? {
            Fact::Int(iv) => Some(Fact::Int(Interval {
                min: iv.max.checked_neg()?,
                max: iv.min.checked_neg()?,
            })),
            _ => None,
        },
        ExprKind::Unary { op: UnaryOp::Not, operand } => match eval_fact(operand, env)? {
            Fact::Bool(b) => Some(Fact::Bool(!b)),
            _ => None,
        },
        ExprKind::Block(b) if b.stmts.is_empty() => eval_fact(b.tail.as_deref()?, env),
        ExprKind::Cast { expr, .. } => eval_fact(expr, env),
        ExprKind::Binary { op, lhs, rhs } => {
            let l = eval_fact(lhs, env)?;
            let r = eval_fact(rhs, env)?;
            match (op, l, r) {
                (BinaryOp::Add, Fact::Int(a), Fact::Int(b)) => Some(Fact::Int(a.add(b)?)),
                (BinaryOp::Sub, Fact::Int(a), Fact::Int(b)) => Some(Fact::Int(a.sub(b)?)),
                (BinaryOp::Mul, Fact::Int(a), Fact::Int(b)) => Some(Fact::Int(a.mul(b)?)),
                (BinaryOp::Div, Fact::Int(a), Fact::Int(b))
                    if a.min == a.max && b.min == b.max && b.min != 0 =>
                {
                    Some(Fact::Int(Interval::exact(a.min.checked_div(b.min)?)))
                }
                (BinaryOp::Rem, Fact::Int(a), Fact::Int(b))
                    if a.min == a.max && b.min == b.max && b.min != 0 =>
                {
                    Some(Fact::Int(Interval::exact(a.min.checked_rem(b.min)?)))
                }
                (BinaryOp::Eq, Fact::Int(a), Fact::Int(b)) if a.min == a.max && b.min == b.max => {
                    Some(Fact::Bool(a.min == b.min))
                }
                (BinaryOp::Ne, Fact::Int(a), Fact::Int(b)) if a.min == a.max && b.min == b.max => {
                    Some(Fact::Bool(a.min != b.min))
                }
                (BinaryOp::Lt, Fact::Int(a), Fact::Int(b)) if a.max < b.min => Some(Fact::Bool(true)),
                (BinaryOp::Lt, Fact::Int(a), Fact::Int(b)) if a.min >= b.max => Some(Fact::Bool(false)),
                (BinaryOp::Le, Fact::Int(a), Fact::Int(b)) if a.max <= b.min => Some(Fact::Bool(true)),
                (BinaryOp::Le, Fact::Int(a), Fact::Int(b)) if a.min > b.max => Some(Fact::Bool(false)),
                (BinaryOp::Gt, Fact::Int(a), Fact::Int(b)) if a.min > b.max => Some(Fact::Bool(true)),
                (BinaryOp::Gt, Fact::Int(a), Fact::Int(b)) if a.max <= b.min => Some(Fact::Bool(false)),
                (BinaryOp::Ge, Fact::Int(a), Fact::Int(b)) if a.min >= b.max => Some(Fact::Bool(true)),
                (BinaryOp::Ge, Fact::Int(a), Fact::Int(b)) if a.max < b.min => Some(Fact::Bool(false)),
                (BinaryOp::Eq, Fact::Bool(a), Fact::Bool(b)) => Some(Fact::Bool(a == b)),
                (BinaryOp::Ne, Fact::Bool(a), Fact::Bool(b)) => Some(Fact::Bool(a != b)),
                (BinaryOp::And, Fact::Bool(a), Fact::Bool(b)) => Some(Fact::Bool(a && b)),
                (BinaryOp::Or, Fact::Bool(a), Fact::Bool(b)) => Some(Fact::Bool(a || b)),
                _ => None,
            }
        }
        _ => None,
    }
}

fn static_array_len(expr: &Expr, env: &Env) -> Option<usize> {
    match &expr.kind {
        ExprKind::ArrayLit { elems } => Some(elems.len()),
        ExprKind::ArrayRepeat { count, .. } => match eval_fact(count, env)? {
            Fact::Int(iv) if iv.min == iv.max && iv.min >= 0 => usize::try_from(iv.min).ok(),
            _ => None,
        },
        ExprKind::Ident(name) => env.array_lens.get(name).copied(),
        _ => None,
    }
}

fn refine_branch(env: &mut Env, name: &str, op: &BinaryOp, bound: Interval, is_then: bool) {
    let cur = match env.facts.get(name) {
        Some(Fact::Int(iv)) => *iv,
        _ => Interval { min: i128::MIN / 4, max: i128::MAX / 4 },
    };
    let effective = if is_then {
        *op
    } else {
        match op {
            BinaryOp::Eq => BinaryOp::Ne,
            BinaryOp::Ne => BinaryOp::Eq,
            BinaryOp::Lt => BinaryOp::Ge,
            BinaryOp::Le => BinaryOp::Gt,
            BinaryOp::Gt => BinaryOp::Le,
            BinaryOp::Ge => BinaryOp::Lt,
            _ => return,
        }
    };
    let refined = match effective {
        BinaryOp::Eq if bound.min == bound.max => cur.intersect(bound),
        BinaryOp::Lt => bound.max.checked_sub(1).and_then(|hi| cur.intersect(Interval { min: cur.min, max: hi })),
        BinaryOp::Le => cur.intersect(Interval { min: cur.min, max: bound.max }),
        BinaryOp::Gt => bound.min.checked_add(1).and_then(|lo| cur.intersect(Interval { min: lo, max: cur.max })),
        BinaryOp::Ge => cur.intersect(Interval { min: bound.min, max: cur.max }),
        _ => None,
    };
    if let Some(iv) = refined {
        env.facts.insert(name.to_string(), Fact::Int(iv));
    }
}

fn check_block(block: &Block, env: &mut Env, out: &mut Vec<Diagnostic>) {
    let saved = env.clone();
    for stmt in &block.stmts {
        match &stmt.kind {
            StmtKind::Let(l) => {
                if let Some(init) = &l.init {
                    check_expr(init, env, out);
                    if let PatternKind::Binding { name, mutable: false, .. } = &l.pattern.kind {
                        if !l.mutable {
                            if let Some(v) = eval_fact(init, env) {
                                env.facts.insert(name.clone(), v);
                            } else {
                                env.facts.remove(name);
                            }
                            if let Some(len) = static_array_len(init, env) {
                                env.array_lens.insert(name.clone(), len);
                            } else {
                                env.array_lens.remove(name);
                            }
                        } else {
                            env.facts.remove(name);
                            env.array_lens.remove(name);
                        }
                    } else if let PatternKind::Binding { name, .. } = &l.pattern.kind {
                        env.facts.remove(name);
                        env.array_lens.remove(name);
                    }
                }
            }
            StmtKind::Expr(e) => check_expr(e, env, out),
            StmtKind::Item(_) => {}
        }
    }
    if let Some(tail) = &block.tail {
        check_expr(tail, env, out);
    }
    *env = saved;
}

fn check_expr(expr: &Expr, env: &mut Env, out: &mut Vec<Diagnostic>) {
    match &expr.kind {
        ExprKind::Binary { op, lhs, rhs } => {
            check_expr(lhs, env, out);
            check_expr(rhs, env, out);
            if matches!(op, BinaryOp::Div | BinaryOp::Rem) {
                if let Some(Fact::Int(iv)) = eval_fact(rhs, env) {
                    if iv.is_zero() || (iv.contains(0) && iv.min != iv.max) {
                        let sym = if matches!(op, BinaryOp::Div) { "/" } else { "%" };
                        let cause = if iv.is_zero() {
                            "the divisor evaluates to `0` on this path"
                        } else {
                            "the divisor interval includes `0` on this path"
                        };
                        out.push(
                            Diagnostic::warning(
                                "W0106",
                                format!("division or remainder `{sym}` by constant zero"),
                            )
                            .at(expr.span)
                            .with_cause(cause),
                        );
                    }
                }
            }
        }
        ExprKind::Index { base, index } => {
            check_expr(base, env, out);
            check_expr(index, env, out);
            if let (Some(len), Some(Fact::Int(iv))) = (static_array_len(base, env), eval_fact(index, env)) {
                let len_i = len as i128;
                if iv.min < 0 || iv.max >= len_i {
                    let shown = if iv.min == iv.max {
                        iv.min.to_string()
                    } else {
                        format!("{}..={}", iv.min, iv.max)
                    };
                    out.push(
                        Diagnostic::warning(
                            "W0107",
                            format!(
                                "static array index `{shown}` is out of bounds for array of length `{len}`"
                            ),
                        )
                        .at(expr.span)
                        .with_cause("index must satisfy `0 <= index < len`"),
                    );
                }
            }
        }
        ExprKind::If { cond, then_block, else_branch } => {
            check_expr(cond, env, out);
            let mut then_env = env.clone();
            let mut else_env = env.clone();
            if let ExprKind::Binary { op, lhs, rhs } = &cond.kind {
                if let (ExprKind::Ident(name), Some(Fact::Int(bound))) = (&lhs.kind, eval_fact(rhs, env)) {
                    refine_branch(&mut then_env, name, op, bound, true);
                    refine_branch(&mut else_env, name, op, bound, false);
                }
            }
            check_block(then_block, &mut then_env, out);
            if let Some(eb) = else_branch {
                check_expr(eb, &mut else_env, out);
            }
        }
        ExprKind::Block(b) | ExprKind::Unsafe(b) | ExprKind::Defer(b) => {
            check_block(b, env, out);
        }
        ExprKind::Match { scrutinee, arms } => {
            check_expr(scrutinee, env, out);
            for arm in arms {
                let mut arm_env = env.clone();
                if let Some(g) = &arm.guard {
                    check_expr(g, &mut arm_env, out);
                }
                check_expr(&arm.body, &mut arm_env, out);
            }
        }
        ExprKind::While { cond, body } => {
            check_expr(cond, env, out);
            let mut loop_env = env.clone();
            if let ExprKind::Binary { op, lhs, rhs } = &cond.kind {
                if let (ExprKind::Ident(name), Some(Fact::Int(bound))) = (&lhs.kind, eval_fact(rhs, env)) {
                    refine_branch(&mut loop_env, name, op, bound, true);
                }
            }
            check_block(body, &mut loop_env, out);
        }
        ExprKind::Loop { body } => check_block(body, env, out),
        ExprKind::For { pattern, iter, body } => {
            check_expr(iter, env, out);
            let mut loop_env = env.clone();
            if let (PatternKind::Binding { name, .. }, ExprKind::Range { start, end, inclusive }) =
                (&pattern.kind, &iter.kind)
            {
                let lo = start
                    .as_deref()
                    .and_then(|s| match eval_fact(s, env)? {
                        Fact::Int(iv) => Some(iv.min),
                        _ => None,
                    });
                let hi = end
                    .as_deref()
                    .and_then(|e| match eval_fact(e, env)? {
                        Fact::Int(iv) => {
                            if *inclusive {
                                Some(iv.max)
                            } else {
                                iv.max.checked_sub(1)
                            }
                        }
                        _ => None,
                    });
                if let (Some(min), Some(max)) = (lo, hi) {
                    if min <= max {
                        loop_env.facts.insert(name.clone(), Fact::Int(Interval { min, max }));
                    }
                }
            }
            check_block(body, &mut loop_env, out);
        }
        ExprKind::Assign { place, value } | ExprKind::AssignOp { place, value, .. } => {
            check_expr(place, env, out);
            check_expr(value, env, out);
            if let ExprKind::Ident(name) = &place.kind {
                env.facts.remove(name);
            }
        }
        ExprKind::Unary { operand, .. }
        | ExprKind::Ref { operand, .. }
        | ExprKind::Cast { expr: operand, .. }
        | ExprKind::Try(operand)
        | ExprKind::Move(operand)
        | ExprKind::Await { base: operand, .. }
        | ExprKind::FieldAccess { base: operand, .. } => {
            check_expr(operand, env, out);
        }
        ExprKind::Return(Some(v)) | ExprKind::Break(Some(v)) => check_expr(v, env, out),
        ExprKind::Call { callee, args, .. } => {
            check_expr(callee, env, out);
            for a in args {
                check_expr(a, env, out);
            }
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            check_expr(receiver, env, out);
            for a in args {
                check_expr(a, env, out);
            }
        }
        ExprKind::ArrayLit { elems } | ExprKind::Tuple { elems } => {
            for e in elems {
                check_expr(e, env, out);
            }
        }
        ExprKind::ArrayRepeat { value, count } => {
            check_expr(value, env, out);
            check_expr(count, env, out);
        }
        ExprKind::StructLit { fields, base, .. } => {
            for f in fields {
                if let Some(v) = &f.value {
                    check_expr(v, env, out);
                }
            }
            if let Some(b) = base {
                check_expr(b, env, out);
            }
        }
        ExprKind::Closure { body, .. } => {
            let mut inner = env.clone();
            check_expr(body, &mut inner, out);
        }
        ExprKind::Range { start, end, .. } => {
            if let Some(s) = start {
                check_expr(s, env, out);
            }
            if let Some(e) = end {
                check_expr(e, env, out);
            }
        }
        ExprKind::IntLit { .. }
        | ExprKind::FloatLit { .. }
        | ExprKind::StrLit(_)
        | ExprKind::StrInterp(_)
        | ExprKind::CharLit(_)
        | ExprKind::BoolLit(_)
        | ExprKind::Ident(_)
        | ExprKind::Path(_)
        | ExprKind::Sizeof { .. }
        | ExprKind::Return(None)
        | ExprKind::Break(None)
        | ExprKind::Continue
        | ExprKind::Infer => {}
    }
}

#[cfg(test)]
mod interval_tests {
    use super::*;

    #[test]
    fn interval_arithmetic_and_intersection_work() {
        let a = Interval { min: 1, max: 3 };
        let b = Interval { min: -2, max: 1 };
        assert_eq!(a.add(b), Some(Interval { min: -1, max: 4 }));
        assert_eq!(a.sub(b), Some(Interval { min: 0, max: 5 }));
        assert_eq!(a.mul(b), Some(Interval { min: -6, max: 3 }));
        assert!(a.mul(b).unwrap().contains(0));
        assert_eq!(a.intersect(b), Some(Interval { min: 1, max: 1 }));
        assert!(Interval::exact(0).is_zero());
    }
}
