//! Parser: expressions and patterns. (`impl Parser` block.)

use crate::ast::*;
use crate::diagnostics::{Diagnostic, Severity};
use crate::source::Span;
use crate::token::{Keyword, TokenKind};

use super::Parser;

impl Parser {
    pub(crate) fn error_with_hint(
        &mut self,
        code: &'static str,
        message: impl Into<String>,
        span: Span,
        cause: impl Into<String>,
        explanation: impl Into<String>,
    ) {
        self.diagnostics.push(
            Diagnostic::new(code, Severity::Error, message)
                .at(span)
                .with_cause(cause)
                .with_explanation(explanation),
        );
    }

    pub fn parse_expr(&mut self) -> Expr {
        if !self.enter(self.span()) {
            self.recover_stmt();
            return Expr { kind: ExprKind::Infer, span: self.prev_span() };
        }
        // A closure body is a full expression and binds looser than any binary
        // operator, so closures are recognised here -- before `parse_assign` /
        // `parse_binary` -- and the body is parsed with `parse_expr`. `|x| x + 1`
        // is therefore `|x| (x + 1)`, not `(|x| x) + 1`.
        let e = if self.at(&TokenKind::Pipe) || self.at(&TokenKind::PipePipe) {
            self.parse_closure()
        } else if self.at_keyword(Keyword::Move)
            && matches!(self.nth_kind(1), TokenKind::Pipe | TokenKind::PipePipe)
        {
            // `move` normally parses its operand through `parse_prefix_operand`,
            // which cannot see a looser closure. Handle `move |..|` here so the
            // Move node wraps the whole Closure node.
            let start = self.advance().span;
            let inner = self.parse_closure();
            let span = start.to(inner.span);
            Expr { kind: ExprKind::Move(Box::new(inner)), span }
        } else {
            self.parse_assign()
        };
        self.leave();
        e
    }

    /// Parses a closure: `|params| body` or `|| body`.
    ///
    /// Called only from `parse_expr` in prefix position. A leading `|` there can
    /// only begin a closure (bitwise-or needs a left operand), and the lexer
    /// emits a single `PipePipe` for `||`, which means zero parameters.
    fn parse_closure(&mut self) -> Expr {
        let pipe = self.advance();
        let pipe_span = pipe.span;
        let mut params = Vec::new();
        if pipe.kind != TokenKind::PipePipe {
            while !self.at(&TokenKind::Pipe)
                && !self.at(&TokenKind::PipePipe)
                && !self.at_eof()
            {
                let (name, name_span) = match self.expect_ident("E0360", "for the closure parameter") {
                    Some(v) => v,
                    None => break,
                };
                let ty = if self.eat(&TokenKind::Colon) {
                    Some(self.parse_type())
                } else {
                    None
                };
                params.push(ClosureParam { name, name_span, ty });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            // A single `|` closes the parameter list. `expect` reports a missing
            // one with an existing diagnostic code and never panics on EOF.
            self.expect(TokenKind::Pipe, "E0322", "closure parameters");
        }
        let body = self.parse_expr();
        let span = pipe_span.to(body.span);
        Expr { kind: ExprKind::Closure { params, body: Box::new(body), pipe_span }, span }
    }

    /// Returns the 1-based line where the current expression starts, for
    /// newline-aware termination.
    fn cur_line(&self) -> u32 {
        self.line_of(self.pos)
    }

    /// Compound assignment operators and the binary operator they desugar to.
    fn compound_assign_op(kind: &TokenKind) -> Option<BinaryOp> {
        Some(match kind {
            TokenKind::PlusEq => BinaryOp::Add,
            TokenKind::MinusEq => BinaryOp::Sub,
            TokenKind::StarEq => BinaryOp::Mul,
            TokenKind::SlashEq => BinaryOp::Div,
            TokenKind::PercentEq => BinaryOp::Rem,
            TokenKind::AmpEq => BinaryOp::BitAnd,
            TokenKind::PipeEq => BinaryOp::BitOr,
            TokenKind::CaretEq => BinaryOp::BitXor,
            TokenKind::ShlEq => BinaryOp::Shl,
            TokenKind::ShrEq => BinaryOp::Shr,
            _ => return None,
        })
    }

    /// Parses left-associative pipeline expressions (`a |> f |> g(b)`).
    ///
    /// Desugars directly into calls:
    /// - `a |> f`       -> `f(a)`
    /// - `a |> f(b, c)` -> `f(a, b, c)`
    /// - `a |> s.m(b)`  -> `s.m(a, b)`
    ///
    /// Parses right-associative null-coalescing expressions (`opt ?? fallback`).
    /// Desugars directly into `match opt { Option::Some(v) => v, Option::None => fallback }`.
    fn parse_coalesce(&mut self) -> Expr {
        let lhs = self.parse_binary(0);
        if !self.at(&TokenKind::QuestionQuestion) {
            return lhs;
        }
        let start = lhs.span;
        self.advance(); // consume `??`
        let rhs = self.parse_coalesce();
        let rhs_span = rhs.span;
        let span = start.to(rhs_span);
        let some_path = qualify_builtin_variant("Some", span).unwrap();
        let none_path = qualify_builtin_variant("None", rhs_span).unwrap();
        let bind_name = "__umay_coalesce".to_string();
        Expr {
            kind: ExprKind::Match {
                scrutinee: Box::new(lhs),
                arms: vec![
                    MatchArm {
                        pattern: Pattern {
                            kind: PatternKind::Variant {
                                path: some_path,
                                kind: VariantPatternKind::Tuple(vec![Pattern {
                                    kind: PatternKind::Binding {
                                        name: bind_name.clone(),
                                        mutable: false,
                                        by_ref: None,
                                    },
                                    span,
                                }]),
                            },
                            span,
                        },
                        guard: None,
                        body: Expr { kind: ExprKind::Ident(bind_name), span },
                        span,
                    },
                    MatchArm {
                        pattern: Pattern {
                            kind: PatternKind::Variant {
                                path: none_path,
                                kind: VariantPatternKind::Unit,
                            },
                            span: rhs_span,
                        },
                        guard: None,
                        body: rhs,
                        span: rhs_span,
                    },
                ],
            },
            span,
        }
    }

    fn parse_pipe(&mut self) -> Expr {
        let mut lhs = self.parse_coalesce();
        while self.at(&TokenKind::PipeGt) {
            self.advance(); // consume `|>`
            let rhs = self.parse_postfix();
            let span = lhs.span.to(rhs.span);
            lhs = match rhs.kind {
                ExprKind::Call { callee, mut args, trailing_comma } => {
                    args.insert(0, lhs);
                    Expr { kind: ExprKind::Call { callee, args, trailing_comma }, span }
                }
                ExprKind::MethodCall { receiver, method, method_span, mut args } => {
                    args.insert(0, lhs);
                    Expr { kind: ExprKind::MethodCall { receiver, method, method_span, args }, span }
                }
                _ => Expr {
                    kind: ExprKind::Call {
                        callee: Box::new(rhs),
                        args: vec![lhs],
                        trailing_comma: false,
                    },
                    span,
                },
            };
        }
        lhs
    }

    fn parse_assign(&mut self) -> Expr {
        let lhs = self.parse_pipe();
        if let Some(op) = Self::compound_assign_op(self.kind()) {
            let start = lhs.span;
            let op_span = self.span();
            self.advance();
            let value = self.parse_assign();
            let span = start.to(value.span);
            let _ = op_span;
            return Expr {
                kind: ExprKind::AssignOp { op, place: Box::new(lhs), value: Box::new(value) },
                span,
            };
        }
        if self.at(&TokenKind::Eq) {
            let start = lhs.span;
            self.advance();
            let rhs = self.parse_assign();
            let span = start.to(rhs.span);
            // Plain assignment is not a binary operator: `a == b` compares and
            // `a = b` stores. They use different AST nodes so that the checker
            // cannot confuse them.
            return Expr { kind: ExprKind::Assign { place: Box::new(lhs), value: Box::new(rhs) }, span };
        }
        lhs
    }

    fn op_prec(op: &TokenKind) -> Option<(u8, BinaryOp)> {
        Some(match op {
            TokenKind::PipePipe => (2, BinaryOp::Or),
            TokenKind::AmpAmp => (3, BinaryOp::And),
            TokenKind::EqEq => (4, BinaryOp::Eq),
            TokenKind::Ne => (4, BinaryOp::Ne),
            TokenKind::Lt => (4, BinaryOp::Lt),
            TokenKind::Le => (4, BinaryOp::Le),
            TokenKind::Gt => (4, BinaryOp::Gt),
            TokenKind::Ge => (4, BinaryOp::Ge),
            TokenKind::Pipe => (5, BinaryOp::BitOr),
            TokenKind::Caret => (6, BinaryOp::BitXor),
            TokenKind::Amp => (7, BinaryOp::BitAnd),
            TokenKind::Shl => (8, BinaryOp::Shl),
            TokenKind::Shr => (8, BinaryOp::Shr),
            TokenKind::Plus => (9, BinaryOp::Add),
            TokenKind::Minus => (9, BinaryOp::Sub),
            TokenKind::Star => (10, BinaryOp::Mul),
            TokenKind::Slash => (10, BinaryOp::Div),
            TokenKind::Percent => (10, BinaryOp::Rem),
            _ => return None,
        })
    }

    fn parse_binary(&mut self, min_prec: u8) -> Expr {
        let mut lhs = self.parse_unary();
        loop {
            // Range operators bind looser than comparisons.
            if self.at(&TokenKind::DotDot) || self.at(&TokenKind::DotDotEq) {
                let inclusive = self.at(&TokenKind::DotDotEq);
                let start = lhs.span;
                self.advance();
                let end = if self.expr_ended(self.cur_line()) {
                    None
                } else {
                    Some(Box::new(self.parse_binary(2)))
                };
                let span = match &end {
                    Some(r) => start.to(r.span),
                    None => start.to(self.prev_span()),
                };
                lhs = Expr { kind: ExprKind::Range { start: Some(Box::new(lhs)), end, inclusive }, span };
                continue;
            }
            // Membership check: `x in lo..hi` or `x in lo..=hi`.
            if min_prec <= 4 && self.at_keyword(Keyword::In) {
                let start = lhs.span;
                self.advance(); // consume `in`
                let range_expr = self.parse_binary(2);
                let span = start.to(range_expr.span);
                if let ExprKind::Range { start: r_lo, end: r_hi, inclusive } = range_expr.kind {
                    let val_name = "__umay_in".to_string();
                    let val_ident = |sp| Expr { kind: ExprKind::Ident(val_name.clone()), span: sp };
                    let mut cond: Option<Expr> = None;
                    if let Some(lo) = r_lo {
                        let cmp = Expr {
                            kind: ExprKind::Binary {
                                op: BinaryOp::Le,
                                lhs: lo,
                                rhs: Box::new(val_ident(span)),
                            },
                            span,
                        };
                        cond = Some(cmp);
                    }
                    if let Some(hi) = r_hi {
                        let hi_op = if inclusive { BinaryOp::Le } else { BinaryOp::Lt };
                        let cmp = Expr {
                            kind: ExprKind::Binary {
                                op: hi_op,
                                lhs: Box::new(val_ident(span)),
                                rhs: hi,
                            },
                            span,
                        };
                        cond = Some(match cond {
                            Some(prev) => Expr {
                                kind: ExprKind::Binary {
                                    op: BinaryOp::And,
                                    lhs: Box::new(prev),
                                    rhs: Box::new(cmp),
                                },
                                span,
                            },
                            None => cmp,
                        });
                    }
                    let tail = cond.unwrap_or(Expr { kind: ExprKind::BoolLit(true), span });
                    let bind_stmt = Stmt {
                        kind: StmtKind::Let(LetStmt {
                            mutable: false,
                            pattern: Pattern {
                                kind: PatternKind::Binding {
                                    name: val_name,
                                    mutable: false,
                                    by_ref: None,
                                },
                                span: start,
                            },
                            ty: None,
                            init: Some(lhs),
                            else_block: None,
                            span: start,
                        }),
                        span: start,
                    };
                    lhs = Expr {
                        kind: ExprKind::Block(Block {
                            stmts: vec![bind_stmt],
                            tail: Some(Box::new(tail)),
                            span,
                        }),
                        span,
                    };
                    continue;
                }
                // Fallback if RHS was not a range literal: preserve error cleanly.
                self.error("E0322", "expected a range (`lo..hi` or `lo..=hi`) after `in`", range_expr.span);
                lhs = range_expr;
                continue;
            }
            let Some((prec, op)) = Self::op_prec(self.kind()) else { break };
            if prec < min_prec || self.deref_starts_line() {
                break;
            }
            let start = lhs.span;
            self.advance();
            let rhs = self.parse_binary(prec + 1);
            // Chained comparisons: `0 <= i < len` or `lo <= x <= hi`.
            // Middle expressions are bound to temporaries so side effects run once.
            if is_comparison_op(op)
                && matches!(Self::op_prec(self.kind()), Some((_, next_op)) if is_comparison_op(next_op))
            {
                let mut ops = vec![op];
                let mut operands = vec![lhs, rhs];
                while let Some((nprec, nop)) = Self::op_prec(self.kind()) {
                    if !is_comparison_op(nop) || self.deref_starts_line() {
                        break;
                    }
                    self.advance();
                    ops.push(nop);
                    operands.push(self.parse_binary(nprec + 1));
                }
                let span = start.to(operands.last().map(|e| e.span).unwrap_or(start));
                let mut stmts = Vec::new();
                let mut bound_refs: Vec<Expr> = Vec::with_capacity(operands.len());
                let last_idx = operands.len() - 1;
                for (idx, expr) in operands.into_iter().enumerate() {
                    if idx > 0 && idx < last_idx {
                        let tmp = format!("__umay_cmp_{idx}");
                        let sp = expr.span;
                        stmts.push(Stmt {
                            kind: StmtKind::Let(LetStmt {
                                mutable: false,
                                pattern: Pattern {
                                    kind: PatternKind::Binding {
                                        name: tmp.clone(),
                                        mutable: false,
                                        by_ref: None,
                                    },
                                    span: sp,
                                },
                                ty: None,
                                init: Some(expr),
                                else_block: None,
                                span: sp,
                            }),
                            span: sp,
                        });
                        bound_refs.push(Expr { kind: ExprKind::Ident(tmp), span: sp });
                    } else {
                        bound_refs.push(expr);
                    }
                }
                let mut chain = Expr {
                    kind: ExprKind::Binary {
                        op: ops[0],
                        lhs: Box::new(bound_refs[0].clone()),
                        rhs: Box::new(bound_refs[1].clone()),
                    },
                    span,
                };
                for k in 1..ops.len() {
                    let next_cmp = Expr {
                        kind: ExprKind::Binary {
                            op: ops[k],
                            lhs: Box::new(bound_refs[k].clone()),
                            rhs: Box::new(bound_refs[k + 1].clone()),
                        },
                        span,
                    };
                    chain = Expr {
                        kind: ExprKind::Binary {
                            op: BinaryOp::And,
                            lhs: Box::new(chain),
                            rhs: Box::new(next_cmp),
                        },
                        span,
                    };
                }
                lhs = Expr {
                    kind: ExprKind::Block(Block {
                        stmts,
                        tail: Some(Box::new(chain)),
                        span,
                    }),
                    span,
                };
                continue;
            }
            let span = start.to(rhs.span);
            lhs = Expr { kind: ExprKind::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) }, span };
        }
        lhs
    }

    /// A prefix operator's operand: one operand, with no `as` after it.
    ///
    /// `as` binds looser than every prefix operator, so `&v as *const T` is
    /// `(&v) as *const T`, and `*p as usize` is `(*p) as usize`. Taking a whole
    /// unary expression as the operand would read both the other way round -- the
    /// cast would then apply to the thing being pointed at, which is a different
    /// type and, for `&`, a different address.
    fn parse_prefix_operand(&mut self) -> Expr {
        let start = self.span();
        match self.kind().clone() {
            TokenKind::Minus => {
                self.advance();
                let operand = self.parse_prefix_operand();
                let span = start.to(operand.span);
                Expr { kind: ExprKind::Unary { op: UnaryOp::Neg, operand: Box::new(operand) }, span }
            }
            TokenKind::Bang => {
                self.advance();
                let operand = self.parse_prefix_operand();
                let span = start.to(operand.span);
                Expr { kind: ExprKind::Unary { op: UnaryOp::Not, operand: Box::new(operand) }, span }
            }
            TokenKind::Star => {
                self.advance();
                let operand = self.parse_prefix_operand();
                let span = start.to(operand.span);
                Expr { kind: ExprKind::Unary { op: UnaryOp::Deref, operand: Box::new(operand) }, span }
            }
            TokenKind::Amp => {
                self.advance();
                let mutable = self.eat_keyword(Keyword::Mut);
                let operand = self.parse_prefix_operand();
                let span = start.to(operand.span);
                Expr { kind: ExprKind::Ref { mutable, operand: Box::new(operand) }, span }
            }
            TokenKind::Keyword(Keyword::Move) => {
                self.advance();
                let operand = self.parse_prefix_operand();
                let span = start.to(operand.span);
                Expr { kind: ExprKind::Move(Box::new(operand)), span }
            }
            _ => self.parse_postfix(),
        }
    }

    /// A unary expression, then any number of `as` casts.
    fn parse_unary(&mut self) -> Expr {
        let mut expr = self.parse_prefix_operand();
        while self.at(&TokenKind::Keyword(Keyword::As)) {
            let start = expr.span;
            self.advance();
            let ty = self.parse_type();
            let span = start.to(ty.span());
            expr = Expr { kind: ExprKind::Cast { expr: Box::new(expr), ty }, span };
        }
        expr
    }

    fn parse_postfix(&mut self) -> Expr {
        let mut expr = self.parse_primary();
        loop {
            match self.kind().clone() {
                TokenKind::LParen => {
                    // A `(` on the next line starts a new statement, not a call:
                    // semicolons are optional, so `let y = x == k` followed by a
                    // line beginning `(` must not become `k(..)`.
                    if self.starts_new_line() {
                        break;
                    }
                    let start = expr.span;
                    self.advance();
                    let mut args = Vec::new();
                    let mut trailing_comma = false;
                    if !self.at(&TokenKind::RParen) {
                        loop {
                            args.push(self.parse_expr());
                            if self.eat(&TokenKind::Comma) {
                                trailing_comma = true;
                                if self.at(&TokenKind::RParen) {
                                    break;
                                }
                                continue;
                            }
                            trailing_comma = false;
                            break;
                        }
                    }
                    let end = self.expect(TokenKind::RParen, "E0310", "call arguments").unwrap_or(self.prev_span());
                    expr = Expr {
                        kind: ExprKind::Call { callee: Box::new(expr), args, trailing_comma },
                        span: start.to(end),
                    };
                }
                TokenKind::LBracket => {
                    // As with `(`, a `[` on the next line begins a new statement
                    // rather than indexing the previous one.
                    if self.starts_new_line() {
                        break;
                    }
                    let start = expr.span;
                    self.advance();
                    let index = self.parse_expr();
                    let end = self.expect(TokenKind::RBracket, "E0311", "index expression").unwrap_or(index.span);
                    expr = Expr {
                        kind: ExprKind::Index { base: Box::new(expr), index: Box::new(index) },
                        span: start.to(end),
                    };
                }
                TokenKind::Dot => {
                    let start = expr.span;
                    self.advance();
                    match self.kind().clone() {
                        TokenKind::Ident(name) => {
                            let name_span = self.advance().span;
                            if name == "await" && !self.at(&TokenKind::LParen) {
                                // v2 contextual postfix `await`. It is only special
                                // directly after a dot and without a following `(`,
                                // so `obj.await()` remains a method call and `await`
                                // is still usable as a plain name elsewhere.
                                expr = Expr {
                                    kind: ExprKind::Await { base: Box::new(expr), span: start.to(name_span) },
                                    span: start.to(name_span),
                                };
                            } else if self.at(&TokenKind::LParen) {
                                let (args, end) = self.parse_call_args("E0312", "method arguments");
                                expr = Expr {
                                    kind: ExprKind::MethodCall {
                                        receiver: Box::new(expr),
                                        method: name,
                                        method_span: name_span,
                                        args,
                                    },
                                    span: start.to(end),
                                };
                            } else {
                                expr = Expr {
                                    kind: ExprKind::FieldAccess {
                                        base: Box::new(expr),
                                        field: name,
                                        field_span: name_span,
                                    },
                                    span: start.to(name_span),
                                };
                            }
                        }
                        TokenKind::Int { value, .. } => {
                            // Tuple field access: `pair.0`
                            let sp = self.advance().span;
                            let field = value.to_string();
                            expr = Expr {
                                kind: ExprKind::FieldAccess { base: Box::new(expr), field, field_span: sp },
                                span: start.to(sp),
                            };
                        }
                        other => {
                            let found = other.describe();
                            self.error("E0313", format!("expected a field or method name after `.`, found {found}"), self.span());
                            break;
                        }
                    }
                }
                TokenKind::Question => {
                    let start = expr.span;
                    let end = self.advance().span;
                    expr = Expr { kind: ExprKind::Try(Box::new(expr)), span: start.to(end) };
                }
                _ => break,
            }
        }
        expr
    }

    fn parse_call_args(&mut self, code: &'static str, context: &str) -> (Vec<Expr>, Span) {
        self.advance(); // consume '('
        let mut args = Vec::new();
        if !self.at(&TokenKind::RParen) {
            loop {
                args.push(self.parse_expr());
                if self.eat(&TokenKind::Comma) {
                    if self.at(&TokenKind::RParen) {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        let end = self.expect(TokenKind::RParen, code, context).unwrap_or(self.prev_span());
        (args, end)
    }

    fn parse_primary(&mut self) -> Expr {
        let start = self.span();
        match self.kind().clone() {
            TokenKind::Int { value, suffix } => {
                let span = self.advance().span;
                Expr { kind: ExprKind::IntLit { value, suffix }, span }
            }
            TokenKind::Float { value, suffix, text } => {
                let span = self.advance().span;
                Expr { kind: ExprKind::FloatLit { value, suffix, text }, span }
            }
            TokenKind::Str(s) => {
                let span = self.advance().span;
                Expr { kind: ExprKind::StrLit(s), span }
            }
            TokenKind::StrInterp(parts) => {
                let span = self.advance().span;
                Expr { kind: ExprKind::StrInterp(parts), span }
            }
            TokenKind::Char(c) => {
                let span = self.advance().span;
                Expr { kind: ExprKind::CharLit(c), span }
            }
            TokenKind::Keyword(Keyword::True) => {
                let span = self.advance().span;
                Expr { kind: ExprKind::BoolLit(true), span }
            }
            TokenKind::Keyword(Keyword::False) => {
                let span = self.advance().span;
                Expr { kind: ExprKind::BoolLit(false), span }
            }
            TokenKind::Keyword(Keyword::Sizeof) => {
                // `sizeof(Type)`. A size is a property of the type, so it is read
                // from a type rather than from a value, and no value is evaluated.
                let start = self.advance().span;
                if !self.at(&TokenKind::LParen) {
                    let sp = self.span();
                    self.error("E0322", "expected `(` after `sizeof`", sp);
                    return Expr { kind: ExprKind::Infer, span: start.to(sp) };
                }
                self.advance();
                let ty = self.parse_type();
                let end = self.expect(TokenKind::RParen, "E0322", "`sizeof(`").unwrap_or(start);
                Expr { kind: ExprKind::Sizeof { ty }, span: start.to(end) }
            }
            TokenKind::Underscore => {
                let span = self.advance().span;
                Expr { kind: ExprKind::Infer, span }
            }
            TokenKind::LParen => self.parse_paren(),
            TokenKind::LBracket => self.parse_array(),
            TokenKind::LBrace => {
                let block = self.parse_block();
                Expr { span: block.span, kind: ExprKind::Block(block) }
            }
            TokenKind::Keyword(Keyword::If) => self.parse_if(),
            TokenKind::Keyword(Keyword::Match) => self.parse_match(),
            TokenKind::Keyword(Keyword::While) => self.parse_while(),
            TokenKind::Keyword(Keyword::Loop) => {
                self.advance();
                let invariants = self.parse_loop_invariants();
                let mut body = self.parse_block();
                prepend_loop_invariants(&mut body, &invariants);
                let span = start.to(body.span);
                let loop_expr = Expr { kind: ExprKind::Loop { body }, span };
                wrap_with_entry_invariants(loop_expr, &invariants)
            }
            TokenKind::Keyword(Keyword::For) => {
                self.advance();
                let pattern = self.parse_pattern();
                self.expect(TokenKind::Keyword(Keyword::In), "E0320", "`for` loop");
                let iter = self.parse_condition();
                let invariants = self.parse_loop_invariants();
                let mut body = self.parse_block();
                prepend_loop_invariants(&mut body, &invariants);
                let span = start.to(body.span);
                Expr { kind: ExprKind::For { pattern, iter: Box::new(iter), body }, span }
            }
            TokenKind::Keyword(Keyword::Return) => {
                self.advance();
                let line = self.cur_line();
                let value = if self.expr_ended(line) { None } else { Some(Box::new(self.parse_expr())) };
                let span = start.to(self.prev_span());
                Expr { kind: ExprKind::Return(value), span }
            }
            TokenKind::Keyword(Keyword::Break) => {
                self.advance();
                let line = self.cur_line();
                let value = if self.expr_ended(line) { None } else { Some(Box::new(self.parse_expr())) };
                let span = start.to(self.prev_span());
                Expr { kind: ExprKind::Break(value), span }
            }
            TokenKind::Keyword(Keyword::Continue) => {
                let span = self.advance().span;
                Expr { kind: ExprKind::Continue, span }
            }
            TokenKind::Keyword(Keyword::Defer) => {
                self.advance();
                let body = self.parse_block();
                let span = start.to(body.span);
                Expr { kind: ExprKind::Defer(body), span }
            }
            TokenKind::Keyword(Keyword::Unsafe) => {
                self.advance();
                let body = self.parse_block();
                let span = start.to(body.span);
                Expr { kind: ExprKind::Unsafe(body), span }
            }
            TokenKind::Ident(_) | TokenKind::Keyword(Keyword::SelfValue) | TokenKind::Keyword(Keyword::SelfType) => {
                self.parse_ident_like()
            }
            TokenKind::ColonColon => {
                // Absolute path: `::std::print`
                match self.parse_path() {
                    Some(p) => Expr { span: p.span, kind: ExprKind::Path(p) },
                    None => {
                        let span = self.advance().span;
                        self.error("E0321", "expected a path after `::`", span);
                        Expr { kind: ExprKind::Infer, span }
                    }
                }
            }
            other => {
                let found = other.describe();
                let span = self.span();
                // A lexer error already produced a diagnostic for this byte
                // range; do not pile a second one on top of it.
                if !matches!(other, TokenKind::Error) {
                    self.diagnostics.push(
                        Diagnostic::error("E0322", format!("expected an expression, found {found}"))
                            .at(span)
                            .with_cause("the parser expected a value, call, literal or block here"),
                    );
                }
                // Consume the offending token to guarantee progress.
                if !matches!(other, TokenKind::Eof) {
                    self.advance();
                }
                Expr { kind: ExprKind::Infer, span }
            }
        }
    }

    /// Identifiers, `self`, `Self`, paths and struct literals.
    fn parse_ident_like(&mut self) -> Expr {
        let path_start = self.span();
        let mut segments = Vec::new();
        loop {
            let (name, sp) = match self.kind().clone() {
                TokenKind::Ident(name) => (name, self.advance().span),
                TokenKind::Keyword(Keyword::SelfValue) => ("self".to_string(), self.advance().span),
                TokenKind::Keyword(Keyword::SelfType) => ("Self".to_string(), self.advance().span),
                _ => break,
            };
            let mut args = Vec::new();
            // `Path::<T>` names the type arguments of a call explicitly. The `::`
            // is what makes the `<` unambiguous, so the lookahead heuristic is not
            // needed and the turbofish is accepted on its own.
            let turbofish = self.at(&TokenKind::ColonColon) && *self.nth_kind(1) == TokenKind::Lt;
            if turbofish {
                self.advance();
            }
            if self.at(&TokenKind::Lt) && (turbofish || self.looks_like_generic_args()) {
                self.advance();
                self.split_closing_angles();
                while !self.at(&TokenKind::Gt) && !self.at_eof() {
                    args.push(self.parse_type());
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(TokenKind::Gt, "E0330", "generic arguments");
            }
            segments.push(PathSegment { name, span: sp, args, bindings: Vec::new() });
            // A turbofish used up the `::` that would otherwise join the next
            // segment, so the path ends here unless the next token is another.
            if turbofish || !self.eat(&TokenKind::ColonColon) {
                break;
            }
        }
        if segments.is_empty() {
            let span = self.advance().span;
            return Expr { kind: ExprKind::Infer, span };
        }
        let end = segments.last().map(|s| s.span).unwrap_or(path_start);
        let path = Path { segments, span: path_start.to(end) };

        // Struct literal: `Path { ... }`
        if self.at(&TokenKind::LBrace) && self.looks_like_struct_literal() {
            return self.parse_struct_literal(path);
        }
        if path.segments.len() == 1 && path.segments[0].args.is_empty() {
            let name = path.segments[0].name.clone();
            let span = path.span;
            if let Some(qualified) = qualify_builtin_variant(&name, span) {
                Expr { span, kind: ExprKind::Path(qualified) }
            } else {
                Expr { kind: ExprKind::Ident(name), span }
            }
        } else {
            Expr { span: path.span, kind: ExprKind::Path(path) }
        }
    }

    /// Heuristic for distinguishing `f::<T>()`-style generics from `<` comparison.
    /// UMAY requires `<` in expression position to be followed by a type-ish
    /// token to be treated as generic arguments. Every token up to the closing
    /// `>` must also be type-ish: without that check a `<` comparison can pick
    /// up a `>` from a later expression or statement (e.g.
    /// `while x < 6i32 ... { ... return a > (b) }`).
    fn looks_like_generic_args(&self) -> bool {
        if !self.at(&TokenKind::Lt) {
            return false;
        }
        // Scan forward: generic args must be closed by `>` followed by one of
        // `(`, `::`, `{`. Anything that cannot appear in a type ends the scan.
        let mut depth = 0i32;
        let mut parens = 0i32;
        let mut brackets = 0i32;
        let mut i = 1;
        let limit = 64;
        while i < limit {
            match self.nth_kind(i) {
                TokenKind::Lt => depth += 1,
                TokenKind::Gt => {
                    if depth == 0 {
                        return matches!(
                            self.nth_kind(i + 1),
                            TokenKind::LParen | TokenKind::ColonColon | TokenKind::LBrace
                        );
                    }
                    depth -= 1;
                }
                // A `)` or `]` that closes a group opened before the `<` means
                // this `<` was a comparison: `(p < q) > r` must not be read as
                // `p<q>(...)`. A group opened inside the generic arguments is
                // fine, as in `f<(i32, i32)>()` or `f<[u8; 4]>()`.
                TokenKind::LParen => parens += 1,
                TokenKind::RParen => {
                    if parens == 0 {
                        return false;
                    }
                    parens -= 1;
                }
                TokenKind::LBracket => brackets += 1,
                TokenKind::RBracket => {
                    if brackets == 0 {
                        return false;
                    }
                    brackets -= 1;
                }
                // Tokens accepted by `parse_type` (items.rs). Presence of any
                // other token means this `<` is a comparison operator.
                TokenKind::Ident(_)
                | TokenKind::Amp
                | TokenKind::Star
                | TokenKind::Comma
                | TokenKind::Colon
                | TokenKind::ColonColon
                | TokenKind::Arrow
                | TokenKind::Underscore
                | TokenKind::Bang
                | TokenKind::Keyword(
                    Keyword::Fn
                    | Keyword::Impl
                    | Keyword::Dyn
                    | Keyword::Mut
                    | Keyword::Const
                    | Keyword::SelfValue
                    | Keyword::SelfType
                ) => {}
                _ => return false,
            }
            i += 1;
        }
        false
    }

    /// `Path { ... }` is a struct literal when the braces contain field-like
    /// syntax. An empty `{}` after a path is always a struct literal in
    /// expression position; UMAY requires an explicit block for closures.
    fn looks_like_struct_literal(&self) -> bool {
        // In a condition, `{` opens the body rather than a literal.
        if self.no_struct_literal {
            return false;
        }
        if self.nth_kind(1) == &TokenKind::RBrace {
            return true;
        }
        if self.nth_kind(1) == &TokenKind::DotDot {
            return true;
        }
        matches!(self.nth_kind(1), TokenKind::Ident(_) | TokenKind::Keyword(Keyword::Mut))
            && matches!(self.nth_kind(2), TokenKind::Colon | TokenKind::Comma | TokenKind::RBrace)
    }

    fn parse_struct_literal(&mut self, path: Path) -> Expr {
        let start = path.span;
        self.advance(); // consume '{'
        let mut fields = Vec::new();
        let mut base = None;
        while !self.at(&TokenKind::RBrace) && !self.at_eof() {
            if self.eat(&TokenKind::DotDot) {
                base = Some(Box::new(self.parse_expr()));
                break;
            }
            let field_span = self.span();
            let (name, name_span) = match self.expect_ident("E0340", "for the struct field") {
                Some(v) => v,
                None => break,
            };
            let value = if self.eat(&TokenKind::Colon) {
                Some(self.parse_expr())
            } else {
                None
            };
            let end = value.as_ref().map(|v| v.span).unwrap_or(name_span);
            fields.push(FieldInit { name, name_span, value, span: field_span.to(end) });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        let end = self.expect(TokenKind::RBrace, "E0341", "struct literal").unwrap_or(self.prev_span());
        Expr { kind: ExprKind::StructLit { path, fields, base }, span: start.to(end) }
    }

    fn parse_paren(&mut self) -> Expr {
        let start = self.span();
        self.advance(); // '('
        if self.eat(&TokenKind::RParen) {
            let span = start.to(self.prev_span());
            return Expr { kind: ExprKind::Tuple { elems: Vec::new() }, span };
        }
        let first = self.parse_expr();
        if self.eat(&TokenKind::Comma) {
            let mut elems = vec![first];
            while !self.at(&TokenKind::RParen) && !self.at_eof() {
                elems.push(self.parse_expr());
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            let end = self.expect(TokenKind::RParen, "E0342", "tuple expression").unwrap_or(self.prev_span());
            return Expr { kind: ExprKind::Tuple { elems }, span: start.to(end) };
        }
        let end = self.expect(TokenKind::RParen, "E0343", "parenthesized expression").unwrap_or(first.span);
        // Parenthesized expression: preserve the inner node but widen the span.
        Expr { span: start.to(end), kind: first.kind }
    }

    fn parse_array(&mut self) -> Expr {
        let start = self.span();
        self.advance(); // '['
        if self.eat(&TokenKind::RBracket) {
            let span = start.to(self.prev_span());
            return Expr { kind: ExprKind::ArrayLit { elems: Vec::new() }, span };
        }
        let first = self.parse_expr();
        if self.eat(&TokenKind::Semi) {
            let count = self.parse_expr();
            let end = self.expect(TokenKind::RBracket, "E0344", "repeat array expression").unwrap_or(count.span);
            return Expr {
                kind: ExprKind::ArrayRepeat { value: Box::new(first), count: Box::new(count) },
                span: start.to(end),
            };
        }
        let mut elems = vec![first];
        while self.eat(&TokenKind::Comma) {
            if self.at(&TokenKind::RBracket) {
                break;
            }
            elems.push(self.parse_expr());
        }
        let end = self.expect(TokenKind::RBracket, "E0345", "array literal").unwrap_or(self.prev_span());
        Expr { kind: ExprKind::ArrayLit { elems }, span: start.to(end) }
    }

    /// Parses the condition of `if`, `while` or `for`, where a `{` opens the
    /// body instead of a struct literal.
    fn parse_condition(&mut self) -> Expr {
        let saved = self.no_struct_literal;
        self.no_struct_literal = true;
        let expr = self.parse_expr();
        self.no_struct_literal = saved;
        expr
    }

    fn parse_loop_invariants(&mut self) -> Vec<Block> {
        let mut invariants = Vec::new();
        while matches!(self.kind(), TokenKind::Ident(s) if s == "invariant")
            && matches!(self.nth_kind(1), TokenKind::LBrace)
        {
            self.advance();
            let inv = self.parse_block();
            super::items::warn_if_const_false_contract(self, &inv, "invariant", "");
            invariants.push(inv);
        }
        invariants
    }

    fn parse_while(&mut self) -> Expr {
        let start = self.span();
        self.advance(); // while
        if self.eat_keyword(Keyword::Let) {
            let pat = self.parse_pattern();
            self.expect(TokenKind::Eq, "E0320", "`while let`");
            let scrutinee = self.parse_condition();
            let invariants = self.parse_loop_invariants();
            let mut body = self.parse_block();
            prepend_loop_invariants(&mut body, &invariants);
            let end = body.span;
            let span = start.to(end);
            let match_expr = Expr {
                kind: ExprKind::Match {
                    scrutinee: Box::new(scrutinee),
                    arms: vec![
                        MatchArm {
                            pattern: pat,
                            guard: None,
                            body: Expr { kind: ExprKind::Block(body), span: end },
                            span,
                        },
                        MatchArm {
                            pattern: Pattern {
                                kind: PatternKind::Binding {
                                    name: "_".into(),
                                    mutable: false,
                                    by_ref: None,
                                },
                                span: end,
                            },
                            guard: None,
                            body: Expr { kind: ExprKind::Break(None), span: end },
                            span: end,
                        },
                    ],
                },
                span,
            };
            let loop_body = Block {
                stmts: Vec::new(),
                tail: Some(Box::new(match_expr)),
                span,
            };
            return Expr { kind: ExprKind::Loop { body: loop_body }, span };
        }
        let cond = self.parse_condition();
        let invariants = self.parse_loop_invariants();
        let mut body = self.parse_block();
        prepend_loop_invariants(&mut body, &invariants);
        let span = start.to(body.span);
        let while_expr = Expr { kind: ExprKind::While { cond: Box::new(cond), body }, span };
        wrap_with_entry_invariants(while_expr, &invariants)
    }

    fn parse_if(&mut self) -> Expr {
        let start = self.span();
        self.advance(); // if
        if self.eat_keyword(Keyword::Let) {
            let pat = self.parse_pattern();
            self.expect(TokenKind::Eq, "E0320", "`if let`");
            let scrutinee = self.parse_condition();
            let then_block = self.parse_block();
            let then_span = then_block.span;
            let else_expr = if self.at_keyword(Keyword::Else) {
                self.advance();
                if self.at_keyword(Keyword::If) {
                    self.parse_if()
                } else {
                    let b = self.parse_block();
                    let sp = b.span;
                    Expr { kind: ExprKind::Block(b), span: sp }
                }
            } else {
                Expr { kind: ExprKind::Tuple { elems: Vec::new() }, span: then_span }
            };
            let else_span = else_expr.span;
            let span = start.to(else_span);
            return Expr {
                kind: ExprKind::Match {
                    scrutinee: Box::new(scrutinee),
                    arms: vec![
                        MatchArm {
                            pattern: pat,
                            guard: None,
                            body: Expr { kind: ExprKind::Block(then_block), span: then_span },
                            span: then_span,
                        },
                        MatchArm {
                            pattern: Pattern {
                                kind: PatternKind::Binding {
                                    name: "_".into(),
                                    mutable: false,
                                    by_ref: None,
                                },
                                span: else_span,
                            },
                            guard: None,
                            body: else_expr,
                            span: else_span,
                        },
                    ],
                },
                span,
            };
        }
        let cond = self.parse_condition();
        let then_block = self.parse_block();
        let mut else_branch = None;
        if self.at_keyword(Keyword::Else) {
            self.advance();
            if self.at_keyword(Keyword::If) {
                else_branch = Some(Box::new(self.parse_if()));
            } else {
                let b = self.parse_block();
                let sp = b.span;
                else_branch = Some(Box::new(Expr { kind: ExprKind::Block(b), span: sp }));
            }
        }
        let end = else_branch.as_ref().map(|e| e.span).unwrap_or(then_block.span);
        Expr { kind: ExprKind::If { cond: Box::new(cond), then_block, else_branch }, span: start.to(end) }
    }

    /// True when the current token can begin a pattern, so another arm follows.
    ///
    /// A pattern starts with an identifier, `_`, a literal, `(`, `[`, `&` or a
    /// unary minus. Any other token means the arms are over, and the caller's
    /// `}` check reports what is missing.
    fn starts_match_arm(&self) -> bool {
        matches!(
            self.kind(),
            TokenKind::Ident(_)
                | TokenKind::Underscore
                | TokenKind::Int { .. }
                | TokenKind::Float { .. }
                | TokenKind::Str(_)
                | TokenKind::StrInterp(_)
                | TokenKind::Char(_)
                | TokenKind::Keyword(crate::token::Keyword::True)
                | TokenKind::Keyword(crate::token::Keyword::False)
                | TokenKind::LParen
                | TokenKind::LBracket
                | TokenKind::Amp
                | TokenKind::Minus
        )
    }

    fn parse_match(&mut self) -> Expr {
        let start = self.span();
        self.advance(); // match
        let scrutinee = self.parse_condition();
        if !self.eat(&TokenKind::LBrace) {
            // Tolerate `match x` with a missing body.
            self.error("E0350", "expected `{` to start the `match` body", self.span());
            return Expr { kind: ExprKind::Match { scrutinee: Box::new(scrutinee), arms: Vec::new() }, span: start.to(self.prev_span()) };
        }
        let mut arms = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at_eof() {
            let arm_start = self.span();
            let pattern = self.parse_pattern();
            let guard = if self.at_keyword(Keyword::If) {
                self.advance();
                Some(self.parse_expr())
            } else {
                None
            };
            self.expect(TokenKind::FatArrow, "E0351", "match arm");
            let body = self.parse_expr();
            let end = body.span;
            arms.push(MatchArm { pattern, guard, body, span: arm_start.to(end) });
            if !self.eat(&TokenKind::Comma) {
                // Arms may omit the comma when the previous one ended in a block:
                // `Json::Array(b) => { .. }` followed by `_ => ..`. Only a `}` or
                // the start of another arm is a legal place to stop.
                if !self.at(&TokenKind::RBrace) && !self.starts_match_arm() {
                    break;
                }
            }
        }
        let end = self.expect(TokenKind::RBrace, "E0352", "match body").unwrap_or(self.prev_span());
        Expr { kind: ExprKind::Match { scrutinee: Box::new(scrutinee), arms }, span: start.to(end) }
    }

    // ---- patterns ---------------------------------------------------------

    pub fn parse_pattern(&mut self) -> Pattern {
        if !self.enter(self.span()) {
            let span = self.span();
            return Pattern { kind: PatternKind::Binding { name: "_".into(), mutable: false, by_ref: None }, span };
        }
        let p = self.parse_pattern_or();
        self.leave();
        p
    }

    fn parse_pattern_or(&mut self) -> Pattern {
        let start = self.span();
        let mut alternatives = vec![self.parse_pattern_atom()];
        while self.at(&TokenKind::Pipe) && !self.at(&TokenKind::PipePipe) {
            self.advance();
            alternatives.push(self.parse_pattern_atom());
        }
        if alternatives.len() == 1 {
            return alternatives.pop().unwrap();
        }
        let span = start.to(self.prev_span());
        Pattern { kind: PatternKind::Or(alternatives), span }
    }

    fn parse_pattern_atom(&mut self) -> Pattern {
        let start = self.span();
        match self.kind().clone() {
            TokenKind::Underscore => {
                let span = self.advance().span;
                Pattern { kind: PatternKind::Binding { name: "_".into(), mutable: false, by_ref: None }, span }
            }
            TokenKind::Keyword(Keyword::Mut) => {
                self.advance();
                match self.expect_ident("E0360", "for the binding pattern") {
                    Some((name, sp)) => Pattern {
                        kind: PatternKind::Binding { name, mutable: true, by_ref: None },
                        span: start.to(sp),
                    },
                    None => Pattern { kind: PatternKind::Binding { name: "_".into(), mutable: false, by_ref: None }, span: start },
                }
            }
            TokenKind::Ident(_) | TokenKind::Keyword(Keyword::SelfValue) | TokenKind::Keyword(Keyword::SelfType) => {
                self.parse_path_pattern()
            }
            TokenKind::ColonColon => self.parse_path_pattern(),
            TokenKind::Int { .. } | TokenKind::Str(_) | TokenKind::Char(_) | TokenKind::Float { .. } => {
                let e = self.parse_primary();
                let span = e.span;
                // Range patterns: `1..=5`
                if self.at(&TokenKind::DotDotEq) || self.at(&TokenKind::DotDot) {
                    let inclusive = self.at(&TokenKind::DotDotEq);
                    self.advance();
                    let end_p = self.parse_pattern_atom();
                    let span2 = start.to(end_p.span);
                    return Pattern {
                        kind: PatternKind::Range { start: Box::new(Pattern { kind: PatternKind::Literal(Box::new(e)), span }), end: Box::new(end_p), inclusive },
                        span: span2,
                    };
                }
                Pattern { kind: PatternKind::Literal(Box::new(e)), span }
            }
            TokenKind::Keyword(Keyword::True) | TokenKind::Keyword(Keyword::False) => {
                let e = self.parse_primary();
                let span = e.span;
                Pattern { kind: PatternKind::Literal(Box::new(e)), span }
            }
            TokenKind::Minus => {
                // Negative literal pattern.
                let e = self.parse_unary();
                let span = e.span;
                Pattern { kind: PatternKind::Literal(Box::new(e)), span }
            }
            TokenKind::LParen => {
                self.advance();
                let mut elems = Vec::new();
                while !self.at(&TokenKind::RParen) && !self.at_eof() {
                    elems.push(self.parse_pattern());
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                let end = self.expect(TokenKind::RParen, "E0361", "tuple pattern").unwrap_or(self.prev_span());
                Pattern { kind: PatternKind::Tuple(elems), span: start.to(end) }
            }
            TokenKind::LBracket => {
                self.advance();
                let mut elems = Vec::new();
                let mut rest = false;
                while !self.at(&TokenKind::RBracket) && !self.at_eof() {
                    if self.eat(&TokenKind::DotDot) {
                        rest = true;
                        break;
                    }
                    elems.push(self.parse_pattern());
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                let end = self.expect(TokenKind::RBracket, "E0362", "slice pattern").unwrap_or(self.prev_span());
                Pattern { kind: PatternKind::Slice { elems, rest }, span: start.to(end) }
            }
            other => {
                let found = other.describe();
                let span = self.span();
                self.diagnostics.push(
                    Diagnostic::error("E0363", format!("expected a pattern, found {found}"))
                        .at(span)
                        .with_cause("patterns are used in `let`, `match` arms and `for` loops"),
                );
                if !matches!(other, TokenKind::Eof) {
                    self.advance();
                }
                Pattern { kind: PatternKind::Binding { name: "_".into(), mutable: false, by_ref: None }, span }
            }
        }
    }

    fn parse_path_pattern(&mut self) -> Pattern {
        let start = self.span();
        let Some(path) = self.parse_path() else {
            let span = self.span();
            return Pattern { kind: PatternKind::Binding { name: "_".into(), mutable: false, by_ref: None }, span };
        };
        // Unit path or binding?
        if path.segments.len() == 1 && path.segments[0].args.is_empty() && !self.at(&TokenKind::LParen) && !self.at(&TokenKind::LBrace) {
            let name = path.segments[0].name.clone();
            if name == "None" {
                let q = qualify_builtin_variant("None", path.span).unwrap();
                return Pattern {
                    kind: PatternKind::Variant { path: q, kind: VariantPatternKind::Unit },
                    span: path.span,
                };
            }
            return Pattern { kind: PatternKind::Binding { name, mutable: false, by_ref: None }, span: path.span };
        }
        if self.at(&TokenKind::LParen) {
            self.advance();
            let mut fields = Vec::new();
            while !self.at(&TokenKind::RParen) && !self.at_eof() {
                fields.push(self.parse_pattern());
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            let end = self.expect(TokenKind::RParen, "E0364", "variant pattern").unwrap_or(self.prev_span());
            let vpath = if path.segments.len() == 1 && path.segments[0].args.is_empty() {
                qualify_builtin_variant(&path.segments[0].name, path.span).unwrap_or(path)
            } else {
                path
            };
            return Pattern { kind: PatternKind::Variant { path: vpath, kind: VariantPatternKind::Tuple(fields) }, span: start.to(end) };
        }
        if self.at(&TokenKind::LBrace) {
            self.advance();
            let mut fields = Vec::new();
            let mut rest = false;
            while !self.at(&TokenKind::RBrace) && !self.at_eof() {
                if self.eat(&TokenKind::DotDot) {
                    rest = true;
                    break;
                }
                let fspan = self.span();
                let Some((name, name_span)) = self.expect_ident("E0365", "for the pattern field") else { break };
                let pattern = if self.eat(&TokenKind::Colon) { Some(self.parse_pattern()) } else { None };
                let fend = pattern.as_ref().map(|p| p.span).unwrap_or(name_span);
                fields.push(PatternField { name, name_span, pattern, span: fspan.to(fend) });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            let end = self.expect(TokenKind::RBrace, "E0366", "struct pattern").unwrap_or(self.prev_span());
            return Pattern {
                kind: PatternKind::Variant { path, kind: VariantPatternKind::Struct { fields, rest } },
                span: start.to(end),
            };
        }
        Pattern { span: path.span, kind: PatternKind::Variant { path, kind: VariantPatternKind::Unit } }
    }
}

/// Checks whether `op` participates in Python-style chained comparisons.
fn is_comparison_op(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge | BinaryOp::Eq | BinaryOp::Ne
    )
}

/// Desugars bare `Some`, `None`, `Ok`, `Err` into `Option::Some`, `Option::None`,
/// `Result::Ok`, `Result::Err`.
fn qualify_builtin_variant(name: &str, span: Span) -> Option<Path> {
    let (owner, variant) = match name {
        "Some" => ("Option", "Some"),
        "None" => ("Option", "None"),
        "Ok" => ("Result", "Ok"),
        "Err" => ("Result", "Err"),
        _ => return None,
    };
    Some(Path {
        segments: vec![
            PathSegment { name: owner.to_string(), span, args: Vec::new(), bindings: Vec::new() },
            PathSegment { name: variant.to_string(), span, args: Vec::new(), bindings: Vec::new() },
        ],
        span,
    })
}

/// Prepends Rattle-inspired `invariant { ... }` checks at the start of each loop
/// iteration so both normal flow and `continue` paths verify the invariant.
fn prepend_loop_invariants(body: &mut Block, invariants: &[Block]) {
    if invariants.is_empty() {
        return;
    }
    let mut prefix: Vec<Stmt> = invariants
        .iter()
        .cloned()
        .map(|b| super::items::contract_check_stmt(b, "contract violation: loop invariant failed".into()))
        .collect();
    prefix.extend(std::mem::take(&mut body.stmts));
    body.stmts = prefix;
}

/// Checks loop invariants once before entering `while` / `loop`, catching
/// broken invariants even when a loop executes zero iterations.
fn wrap_with_entry_invariants(loop_expr: Expr, invariants: &[Block]) -> Expr {
    if invariants.is_empty() {
        return loop_expr;
    }
    let span = loop_expr.span;
    let stmts: Vec<Stmt> = invariants
        .iter()
        .cloned()
        .map(|b| super::items::contract_check_stmt(b, "contract violation: loop invariant failed".into()))
        .collect();
    Expr {
        kind: ExprKind::Block(Block { stmts, tail: Some(Box::new(loop_expr)), span }),
        span,
    }
}
