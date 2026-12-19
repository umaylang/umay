//! Parser: top-level items and type expressions. (`impl Parser` block.)

use crate::ast::*;
use crate::diagnostics::Diagnostic;
use crate::source::Span;
use crate::token::{Keyword, TokenKind};

use super::Parser;

impl Parser {
    pub fn parse_program(&mut self) -> Program {
        let start = self.span();
        let mut features = Vec::new();
        // Crate-level inner attributes must precede every item. Several
        // `#![feature(...)]` attributes, and several names in each, are one
        // enabled set; each name is stored separately so a gate diagnostic can
        // point at the exact spelling.
        while self.at(&TokenKind::Hash) && self.nth_kind(1) == &TokenKind::Bang {
            match self.parse_feature_attr() {
                Some(list) => features.extend(list),
                None => continue, // the malformed attribute still consumed its `#!`
            }
        }
        let mut items = Vec::new();
        loop {
            if self.at_eof() && self.pending_items.is_empty() {
                break;
            }
            if !self.pending_items.is_empty() {
                items.append(&mut self.pending_items);
                continue;
            }
            match self.parse_item() {
                Some(item) => items.push(item),
                None => {
                    self.recover_item();
                }
            }
        }
        if !self.fn_defaults.is_empty() {
            desugar_default_and_named_calls(self, &mut items);
        }
        if !self.fn_contracts.is_empty() {
            check_static_contract_calls(self, &items);
        }
        let end = self.prev_span();
        Program { items, features, span: start.to(end) }
    }

    /// Parses one `#![feature(name, ...)]` at the crate root.
    ///
    /// Malformed input produces a diagnostic and consumes up to the next `]`
    /// (or item boundary), so a missing bracket never desynchronises the item
    /// loop. Unknown names are deliberately *not* validated here: gate
    /// enforcement is a later pass and owns the `E0154`/`E0155`/`E0156` rules.
    fn parse_feature_attr(&mut self) -> Option<Vec<FeatureAttr>> {
        let hash = self.advance(); // #
        self.advance(); // !
        let start = hash.span;
        if !self.eat(&TokenKind::LBracket) {
            self.diagnostics.push(
                Diagnostic::error("E0120", "expected `[` after `#!`")
                    .at(self.span())
                    .with_cause("a crate-level attribute is written `#![feature(name)]`"),
            );
            self.skip_inner_attr();
            return None;
        }
        let (_name, _name_span) = match self.expect_ident("E0121", "for the inner attribute") {
            Some(v) => v,
            None => {
                self.skip_inner_attr();
                return None;
            }
        };
        if !self.eat(&TokenKind::LParen) {
            self.diagnostics.push(
                Diagnostic::error("E0123", "expected `(` after `feature`")
                    .at(self.span())
                    .with_cause("write the gate name as `#![feature(name)]`"),
            );
            self.skip_inner_attr();
            return None;
        }
        let mut out = Vec::new();
        while !self.at(&TokenKind::RParen) {
            if self.at_eof() || self.at(&TokenKind::RBracket) || self.at(&TokenKind::LBrace) {
                break;
            }
            match self.expect_ident("E0121", "for a feature name") {
                Some((fname, fspan)) => out.push(FeatureAttr {
                    name: fname,
                    name_span: fspan,
                    span: start.to(fspan),
                }),
                None => break,
            }
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(TokenKind::RParen, "E0123", "feature name list");
        if self.eat(&TokenKind::RBracket) {
            let end = self.prev_span();
            for f in &mut out {
                f.span = start.to(end);
            }
        } else {
            self.diagnostics.push(
                Diagnostic::error("E0124", "malformed inner attribute: expected `]`")
                    .at(self.span())
                    .with_cause("the feature attribute was not closed with `]`"),
            );
            self.skip_inner_attr();
        }
        // An attribute with no names still parsed; nothing to enable.
        Some(out)
    }

    /// Recovers from a broken `#![...]` by advancing to the next closing `]`,
    /// `}` or EOF, whichever comes first.
    fn skip_inner_attr(&mut self) {
        while !self.at_eof() {
            if self.at(&TokenKind::RBracket) {
                self.advance();
                return;
            }
            // Do not swallow the next attribute or item while looking for this
            // one's `]`.
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::LBrace) || self.at(&TokenKind::Hash) {
                return;
            }
            if matches!(
                self.kind(),
                TokenKind::Keyword(
                    Keyword::Fn
                        | Keyword::Struct
                        | Keyword::Enum
                        | Keyword::Trait
                        | Keyword::Impl
                        | Keyword::Const
                        | Keyword::Use
                        | Keyword::Mod
                        | Keyword::Type
                        | Keyword::Extern
                )
            ) {
                return;
            }
            self.advance();
        }
    }

    /// Consumes a contextual `async` when it is immediately followed by `fn`.
    ///
    /// `async` is deliberately *not* in [`Keyword`]: every other use of it stays
    /// an ordinary identifier, so v1 programs like `let async = 1` keep working.
    fn eat_contextual_async(&mut self) -> bool {
        if matches!(self.kind(), TokenKind::Ident(s) if s == "async")
            && matches!(self.nth_kind(1), TokenKind::Keyword(Keyword::Fn))
        {
            self.advance();
            true
        } else {
            false
        }
    }

    pub fn parse_item(&mut self) -> Option<Item> {
        let start = self.span();
        // Attributes. An inner `#![...]` is only legal at the crate root, where
        // `parse_program` consumes it before reaching this loop.
        let mut attrs = Vec::new();
        while self.at(&TokenKind::Hash) {
            if self.nth_kind(1) == &TokenKind::Bang {
                self.error(
                    "E0100",
                    "an inner attribute is only allowed at the crate root",
                    self.span(),
                );
                self.parse_feature_attr();
                continue;
            }
            match self.parse_attribute() {
                Some(a) => attrs.push(a),
                None => break,
            }
        }
        let pub_keyword = self.eat_keyword(Keyword::Pub);
        // `extern fn name(...) -> T` declares a function implemented elsewhere.
        // The keyword is required rather than inferred from a missing body, so
        // that forgetting a body is reported instead of silently becoming a
        // declaration of a symbol that does not exist.
        let extern_span = if self.at_keyword(Keyword::Extern) {
            let span = self.span();
            self.advance();
            Some(span)
        } else {
            None
        };
        let is_extern = extern_span.is_some();

        // An ABI string may precede either a grouped block or a single
        // declaration: `extern "C" { ... }` and `extern "C" fn f();`.
        let abi_name = if is_extern {
            if let TokenKind::Str(s) = self.kind().clone() {
                let next_is_block = self.nth_kind(1) == &TokenKind::LBrace;
                let next_is_fn = matches!(self.nth_kind(1), TokenKind::Keyword(Keyword::Fn));
                if next_is_block || next_is_fn {
                    self.advance();
                    Some(s)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        // v2 `extern "C" { ... }` (the ABI may be omitted, defaulting to "C").
        // The block expands to several ordinary items; only the first is
        // returned, the rest wait in `pending_items` for the item loop.
        if is_extern && self.at(&TokenKind::LBrace) {
            return self.parse_extern_block(extern_span, abi_name.unwrap_or_else(|| "C".into()), attrs, pub_keyword);
        }

        let is_async = self.eat_contextual_async();

        let item = match self.kind().clone() {
            TokenKind::Keyword(Keyword::Fn) => {
                let fn_span = self.span();
                self.advance();
                // `extern fn "symbol" name(..)` names the linker symbol separately
                // from the UMAY name. The prelude needs this: it declares `read` and
                // `write` to reach the C library, and a program is free to have its
                // own `read`. Without a separate symbol the prelude would occupy
                // those names for every program.
                let link_name = if is_extern {
                    if let TokenKind::Str(symbol) = self.kind().clone() {
                        let span = self.span();
                        self.advance();
                        Some((symbol, span))
                    } else {
                        None
                    }
                } else {
                    None
                };
                let mut f = self.parse_fn_body(false, is_extern)?;
                f.is_extern = is_extern;
                f.is_async = is_async;
                f.fn_span = fn_span;
                f.extern_span = extern_span;
                if let Some((symbol, span)) = link_name.clone() {
                    f.link_name = Some(symbol);
                    f.link_name_span = Some(span);
                }
                Item::Fn(f)
            }
            _ if is_extern => {
                let span = self.span();
                self.error("E0110", "`extern` must be followed by an `fn` declaration", span);
                return None;
            }
            TokenKind::Keyword(Keyword::Struct) => {
                self.advance();
                let s = self.parse_struct()?;
                Item::Struct(s)
            }
            TokenKind::Keyword(Keyword::Enum) => {
                self.advance();
                let e = self.parse_enum()?;
                Item::Enum(e)
            }
            TokenKind::Keyword(Keyword::Trait) => {
                self.advance();
                let t = self.parse_trait()?;
                Item::Trait(t)
            }
            TokenKind::Keyword(Keyword::Impl) => {
                self.advance();
                let i = self.parse_impl()?;
                Item::Impl(i)
            }
            TokenKind::Keyword(Keyword::Const) => {
                self.advance();
                let c = self.parse_const()?;
                Item::Const(c)
            }
            TokenKind::Keyword(Keyword::Use) => {
                self.advance();
                let u = self.parse_use()?;
                Item::Use(u)
            }
            TokenKind::Keyword(Keyword::Mod) => {
                self.advance();
                let m = self.parse_mod()?;
                Item::Mod(m)
            }
            TokenKind::Keyword(Keyword::Type) => {
                self.advance();
                let t = self.parse_type_alias()?;
                Item::TypeAlias(t)
            }
            TokenKind::Eof => return None,
            other => {
                let found = other.describe();
                let sp = self.span();
                self.diagnostics.push(
                    Diagnostic::error("E0100", format!("expected an item (fn, struct, enum, trait, ...), found {found}"))
                        .at(sp)
                        .with_cause("a declaration must start with a keyword such as `fn`, `struct`, `enum` or `const`"),
                );
                return None;
            }
        };

        let mut item = item;
        // Attach attributes/visibility to the item that supports them.
        apply_attrs(&mut item, attrs, pub_keyword, self);
        if let (Item::Fn(f), Some(abi)) = (&mut item, abi_name) {
            f.attrs.push(Attribute {
                name: "abi".into(),
                args: vec![abi],
                span: start,
            });
        }
        let _ = start;
        Some(item)
    }

    fn parse_attribute(&mut self) -> Option<Attribute> {
        // consume '#'
        self.advance();
        let start = self.prev_span();
        if !self.eat(&TokenKind::LBracket) {
            self.diagnostics.push(
                Diagnostic::error("E0120", "expected `[` after `#`")
                    .at(self.span())
                    .with_cause("attributes look like `#[name]` or `#[name(arg)]`"),
            );
            return None;
        }
        let (name, _name_span) = self.expect_ident("E0121", "for the attribute")?;
        let mut args = Vec::new();
        if self.eat(&TokenKind::LParen) {
            while !self.at(&TokenKind::RParen) {
                if self.at_eof() {
                    break;
                }
                match self.kind().clone() {
                    TokenKind::Ident(s) => {
                        args.push(s);
                        self.advance();
                    }
                    TokenKind::Str(s) => {
                        args.push(s);
                        self.advance();
                    }
                    TokenKind::Int { value, .. } => {
                        args.push(value.to_string());
                        self.advance();
                    }
                    other => {
                        self.error("E0122", format!("unexpected {} in attribute arguments", other.describe()), self.span());
                        self.advance();
                    }
                }
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RParen, "E0123", "attribute arguments");
        }
        let end = self.expect(TokenKind::RBracket, "E0124", "attribute")?;
        Some(Attribute { name, args, span: start.to(end) })
    }

    // ---- extern blocks -----------------------------------------------------

    /// Parses the body of `extern "abi" { ... }` into ordinary items.
    ///
    /// `parse_item` returns one item, so the first declaration is returned and
    /// the rest are queued on the parser for the enclosing item loop.
    fn parse_extern_block(
        &mut self,
        extern_span: Option<Span>,
        abi: String,
        attrs: Vec<Attribute>,
        pub_keyword: bool,
    ) -> Option<Item> {
        self.expect(TokenKind::LBrace, "E0110", "extern block");
        let mut decls = Vec::new();
        while !self.at(&TokenKind::RBrace) {
            if self.at_eof() {
                self.error("E0110", "unterminated extern block", self.span());
                break;
            }
            match self.parse_extern_item(&abi, extern_span, &attrs, pub_keyword) {
                Some(item) => decls.push(item),
                None => self.recover_item_in_body(),
            }
        }
        self.expect(TokenKind::RBrace, "E0110", "extern block");
        if decls.is_empty() {
            return None;
        }
        let first = decls.remove(0);
        self.pending_items.extend(decls);
        Some(first)
    }

    /// One declaration inside an extern block, mapped onto an existing item.
    fn parse_extern_item(
        &mut self,
        abi: &str,
        extern_span: Option<Span>,
        attrs: &[Attribute],
        pub_keyword: bool,
    ) -> Option<Item> {
        let start = self.span();
        match self.kind().clone() {
            TokenKind::Keyword(Keyword::Fn) => {
                let fn_span = self.span();
                self.advance();
                let mut f = self.parse_fn_body(false, true)?;
                f.is_extern = true;
                f.fn_span = fn_span;
                f.extern_span = extern_span;
                f.is_pub = pub_keyword;
                f.attrs.extend(attrs.iter().cloned());
                f.attrs.push(Attribute {
                    name: "abi".into(),
                    args: vec![abi.into()],
                    span: start,
                });
                Some(Item::Fn(f))
            }
            TokenKind::Keyword(Keyword::Type) => {
                self.advance();
                let (name, name_span) = self.expect_ident("E0195", "after `type` in an extern block")?;
                self.eat_semi();
                let end = self.prev_span();
                // v1 has no opaque-type item. A fieldless struct is the
                // smallest existing representation that analysis registers as a
                // named type, which is all a pointer to it needs.
                Some(Item::Struct(StructDecl {
                    name,
                    name_span,
                    generics: Vec::new(),
                    fields: Vec::new(),
                    attrs: attrs.to_vec(),
                    is_pub: pub_keyword,
                    span: name_span.to(end),
                }))
            }
            TokenKind::Keyword(Keyword::Static) => {
                self.advance();
                self.eat_keyword(Keyword::Mut);
                let _ = self.expect_ident("E0110", "after `extern static`");
                if self.eat(&TokenKind::Colon) {
                    let _ = self.parse_type();
                }
                self.eat_semi();
                self.error("E0110", "`extern static` declarations are not supported yet", start);
                None
            }
            other => {
                self.error("E0110", format!("unexpected {} in extern block", other.describe()), self.span());
                None
            }
        }
    }

    // ---- functions ---------------------------------------------------------

    /// Parses `name<...>(params) -> Ret { body }` after `fn` is consumed.
    fn parse_fn_body(&mut self, method: bool, allow_variadic: bool) -> Option<FnDecl> {
        let (name, name_span) = self.expect_ident("E0110", "after `fn`")?;
        let generics = self.parse_generic_params();
        let mut self_param = None;
        let mut params = Vec::new();
        let mut param_defaults: Vec<(String, Option<Expr>)> = Vec::new();
        let mut seen_default = false;
        let mut variadic = false;
        if self.eat(&TokenKind::LParen) {
            if !self.at(&TokenKind::RParen) {
                loop {
                    // `...` lexes as `..` + `.`. It is terminal in an extern
                    // declaration and needs at least one fixed parameter.
                    if allow_variadic
                        && self.at(&TokenKind::DotDot)
                        && self.nth_kind(1) == &TokenKind::Dot
                    {
                        self.advance();
                        self.advance();
                        variadic = true;
                        break;
                    }
                    if self.at_keyword(Keyword::SelfValue) && self.nth_kind(1) == &TokenKind::RParen || self.at_keyword(Keyword::SelfValue) && self.nth_kind(1) == &TokenKind::Comma {
                        // `self`, `&self`, `&mut self`
                        let sp = self.span();
                        self.advance();
                        self_param = Some(SelfParam { mutable: false, by_ref: None, span: sp });
                    } else if self.at(&TokenKind::Amp) && self.nth_kind(1) == &TokenKind::Keyword(Keyword::Mut) && self.nth_kind(2) == &TokenKind::Keyword(Keyword::SelfValue) {
                        let sp = self.span().to(self.nth(2).span);
                        self.advance();
                        self.advance();
                        self.advance();
                        self_param = Some(SelfParam { mutable: true, by_ref: Some(true), span: sp });
                    } else if self.at(&TokenKind::Amp) && self.nth_kind(1) == &TokenKind::Keyword(Keyword::SelfValue) {
                        let sp = self.span().to(self.nth(1).span);
                        self.advance();
                        self.advance();
                        self_param = Some(SelfParam { mutable: false, by_ref: Some(false), span: sp });
                    } else {
                        let before = params.len();
                        let group = self.parse_param_group();
                        if group.is_empty() {
                            break;
                        }
                        let default_expr = if self.eat(&TokenKind::Eq) {
                            Some(self.parse_expr())
                        } else {
                            None
                        };
                        let g_len = group.len();
                        for (gi, p) in group.into_iter().enumerate() {
                            let def = if gi + 1 == g_len {
                                default_expr.clone()
                            } else {
                                None
                            };
                            if def.is_some() {
                                seen_default = true;
                            } else if seen_default {
                                self.diagnostics.push(
                                    Diagnostic::error(
                                        "E0116",
                                        format!(
                                            "required parameter `{}` cannot follow a parameter with a default value",
                                            p.name.as_deref().unwrap_or("_")
                                        ),
                                    )
                                    .at(p.span)
                                    .with_cause("default parameters must be trailing"),
                                );
                            }
                            param_defaults.push((p.name.clone().unwrap_or_default(), def));
                            params.push(p);
                        }
                        if params.len() == before {
                            break;
                        }
                    }
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                    if self.at(&TokenKind::RParen) {
                        break;
                    }
                }
            }
            self.expect(TokenKind::RParen, "E0111", "parameter list");
        }
        let mut ret = None;
        if self.eat(&TokenKind::Arrow) {
            ret = Some(self.parse_type());
        }
        let mut requires = Vec::new();
        let mut ensures = Vec::new();
        loop {
            if matches!(self.kind(), TokenKind::Ident(s) if s == "requires")
                && matches!(self.nth_kind(1), TokenKind::LBrace)
            {
                self.advance();
                requires.push(self.parse_block());
            } else if matches!(self.kind(), TokenKind::Ident(s) if s == "ensures")
                && matches!(self.nth_kind(1), TokenKind::LBrace)
            {
                self.advance();
                ensures.push(self.parse_block());
            } else {
                break;
            }
        }
        let mut body = if self.at(&TokenKind::LBrace) {
            Some(self.parse_block())
        } else if self.eat(&TokenKind::Eq) {
            let expr = self.parse_expr();
            let span = expr.span;
            Some(Block { stmts: Vec::new(), tail: Some(Box::new(expr)), span })
        } else if !method {
            self.eat_semi();
            None
        } else {
            None
        };
        if param_defaults.iter().any(|(_, d)| d.is_some()) {
            self.fn_defaults.insert(name.clone(), param_defaults);
        }
        if !requires.is_empty() {
            let pnames: Vec<String> = params.iter().map(|p| p.name.clone().unwrap_or_default()).collect();
            self.fn_contracts.insert(name.clone(), (pnames, requires.clone()));
        }
        if let Some(b) = body.take() {
            if !requires.is_empty() || !ensures.is_empty() {
                for r in &requires {
                    warn_if_const_false_contract(self, r, "requires", &name);
                }
                for e in &ensures {
                    warn_if_const_false_contract(self, e, "ensures", &name);
                }
                body = Some(wrap_body_with_contracts(&name, b, requires, ensures, ret.is_some()));
            } else {
                body = Some(b);
            }
        }
        let end = if body.is_some() { self.prev_span() } else { self.span() };
        let mut attrs = Vec::new();
        if variadic {
            attrs.push(Attribute { name: "variadic".into(), args: Vec::new(), span: name_span });
        }
        Some(FnDecl {
            name,
            name_span,
            generics,
            params,
            self_param,
            ret,
            body,
            attrs,
            is_extern: false,
            is_pub: false, // free functions are set by `apply_attrs`, methods by the impl parser
            is_async: false, // set by the caller when a contextual `async` preceded `fn`
            link_name: None,
            link_name_span: None,
            fn_span: name_span,
            extern_span: None,
            span: name_span.to(end),
        })
    }

    /// Parses one parameter or a grouped parameter list sharing a type:
    /// `a: i64` or `a, b, c: i64`. Desugars directly into `Param` entries.
    fn parse_param_group(&mut self) -> Vec<Param> {
        let mut names: Vec<(Option<String>, Span, Span)> = Vec::new();
        loop {
            let start = self.span();
            let (name, name_span) = match self.kind().clone() {
                TokenKind::Ident(name) => {
                    let sp = self.advance().span;
                    (Some(name), sp)
                }
                TokenKind::Underscore => {
                    let sp = self.advance().span;
                    (None, sp)
                }
                other => {
                    let found = other.describe();
                    self.diagnostics.push(
                        Diagnostic::error("E0112", format!("expected a parameter name, found {found}"))
                            .at(self.span())
                            .with_cause("function parameters are written `name: Type` or `a, b: Type`"),
                    );
                    return Vec::new();
                }
            };
            names.push((name, name_span, start));
            if self.eat(&TokenKind::Colon) {
                let ty = self.parse_type();
                let end = ty.span();
                return names
                    .into_iter()
                    .map(|(n, ns, st)| Param { name: n, name_span: ns, ty: ty.clone(), span: st.to(end) })
                    .collect();
            }
            if self.at(&TokenKind::Comma)
                && matches!(self.nth_kind(1), TokenKind::Ident(_) | TokenKind::Underscore)
            {
                self.advance(); // consume `,` separating grouped names
                continue;
            }
            self.expect(TokenKind::Colon, "E0113", "parameter type annotation");
            return Vec::new();
        }
    }

    fn parse_generic_params(&mut self) -> Vec<GenericParam> {
        let mut out = Vec::new();
        if !self.eat(&TokenKind::Lt) {
            return out;
        }
        self.split_closing_angles();
        while !self.at(&TokenKind::Gt) {
            if self.at_eof() {
                break;
            }
            match self.kind().clone() {
                TokenKind::Ident(name) => {
                    let sp = self.advance().span;
                    let bounds = if self.eat(&TokenKind::Colon) {
                        self.parse_trait_bounds()
                    } else {
                        Vec::new()
                    };
                    out.push(GenericParam { name, span: sp, bounds });
                }
                other => {
                    self.error("E0114", format!("expected a generic parameter name, found {}", other.describe()), self.span());
                    self.advance();
                }
            }
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(TokenKind::Gt, "E0115", "generic parameter list");
        out
    }

    fn parse_trait_bounds(&mut self) -> Vec<Path> {
        let mut bounds = Vec::new();
        loop {
            if let Some(p) = self.parse_path() {
                bounds.push(p);
            }
            if !self.eat(&TokenKind::Plus) {
                break;
            }
        }
        bounds
    }

    // ---- struct / enum / trait / impl --------------------------------------

    fn parse_struct(&mut self) -> Option<StructDecl> {
        let (name, name_span) = self.expect_ident("E0130", "after `struct`")?;
        let generics = self.parse_generic_params();
        let mut fields = Vec::new();
        if self.eat(&TokenKind::LBrace) {
            while !self.at(&TokenKind::RBrace) {
                if self.at_eof() {
                    self.error("E0131", "unexpected end of file in struct body", self.span());
                    break;
                }
                match self.parse_field() {
                    Some(f) => fields.push(f),
                    None => break,
                }
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RBrace, "E0132", "struct body");
        }
        let end = self.prev_span();
        Some(StructDecl { name, name_span, generics, fields, attrs: Vec::new(), is_pub: false, span: name_span.to(end) })
    }

    fn parse_field(&mut self) -> Option<FieldDecl> {
        let start = self.span();
        let mutable = self.eat_keyword(Keyword::Mut);
        let (name, name_span) = self.expect_ident("E0133", "for the field")?;
        self.expect(TokenKind::Colon, "E0134", "field type annotation");
        let ty = self.parse_type();
        let end = ty.span();
        Some(FieldDecl { name, name_span, ty, mutable, span: start.to(end) })
    }

    fn parse_enum(&mut self) -> Option<EnumDecl> {
        let (name, name_span) = self.expect_ident("E0140", "after `enum`")?;
        let generics = self.parse_generic_params();
        let mut variants = Vec::new();
        if self.eat(&TokenKind::LBrace) {
            while !self.at(&TokenKind::RBrace) {
                if self.at_eof() {
                    self.error("E0141", "unexpected end of file in enum body", self.span());
                    break;
                }
                match self.parse_enum_variant() {
                    Some(v) => variants.push(v),
                    None => break,
                }
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RBrace, "E0142", "enum body");
        }
        let end = self.prev_span();
        Some(EnumDecl { name, name_span, generics, variants, attrs: Vec::new(), is_pub: false, span: name_span.to(end) })
    }

    fn parse_enum_variant(&mut self) -> Option<EnumVariant> {
        let (name, name_span) = self.expect_ident("E0143", "for the enum variant")?;
        let mut tuple_fields = None;
        let mut struct_fields = None;
        let mut discriminant = None;
        if self.at(&TokenKind::LParen) {
            self.advance();
            let mut fields = Vec::new();
            while !self.at(&TokenKind::RParen) {
                if self.at_eof() {
                    break;
                }
                fields.push(self.parse_type());
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RParen, "E0144", "variant tuple fields");
            tuple_fields = Some(fields);
        } else if self.at(&TokenKind::LBrace) {
            self.advance();
            let mut fields = Vec::new();
            while !self.at(&TokenKind::RBrace) {
                if self.at_eof() {
                    break;
                }
                match self.parse_field() {
                    Some(f) => fields.push(f),
                    None => break,
                }
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RBrace, "E0145", "variant struct fields");
            struct_fields = Some(fields);
        }
        if self.eat(&TokenKind::Eq) {
            discriminant = Some(self.parse_expr());
        }
        let end = self.prev_span();
        Some(EnumVariant { name, name_span, tuple_fields, struct_fields, discriminant, span: name_span.to(end) })
    }

    fn parse_trait(&mut self) -> Option<TraitDecl> {
        let (name, name_span) = self.expect_ident("E0150", "after `trait`")?;
        let generics = self.parse_generic_params();
        // `trait Sub: Base + Other { ... }`. Bounds are stored as paths; name
        // resolution and duplicate/unknown checks happen in sema (E1025).
        let mut supertraits = Vec::new();
        if self.eat(&TokenKind::Colon) {
            loop {
                match self.parse_path() {
                    Some(path) => supertraits.push(path),
                    None => {
                        self.error("E0150", "expected a supertrait name after `:`", self.span());
                        break;
                    }
                }
                if !self.eat(&TokenKind::Plus) {
                    break;
                }
            }
        }
        let mut methods = Vec::new();
        if self.eat(&TokenKind::LBrace) {
            while !self.at(&TokenKind::RBrace) {
                if self.at_eof() {
                    self.error("E0151", "unexpected end of file in trait body", self.span());
                    break;
                }
                // A method may carry a visibility and attributes, the same as a
                // free function.
                let is_pub = self.skip_method_decorations();
                let is_async = self.eat_contextual_async();
                if self.at_keyword(Keyword::Fn) {
                    self.advance();
                    match self.parse_fn_body(true, false) {
                        Some(mut f) => {
                            f.is_pub = is_pub;
                            f.is_async = is_async;
                            methods.push(f);
                        }
                        None => break,
                    }
                } else {
                    self.error("E0152", "expected `fn` in trait body", self.span());
                    self.recover_item_in_body();
                }
            }
            self.expect(TokenKind::RBrace, "E0153", "trait body");
        }
        let end = self.prev_span();
        Some(TraitDecl { name, name_span, generics, supertraits, methods, span: name_span.to(end) })
    }

    fn parse_impl(&mut self) -> Option<ImplBlock> {
        let start = self.span();
        let generics = self.parse_generic_params();
        let mut trait_path = None;
        let self_ty;
        if let Some(path) = self.parse_path() {
            if self.eat_keyword(Keyword::For) {
                trait_path = Some(path);
                self_ty = self.parse_type();
            } else {
                self_ty = TypeExpr::Path(path);
            }
        } else {
            self.error("E0160", "expected a type after `impl`", self.span());
            return None;
        }
        let mut methods = Vec::new();
        if self.eat(&TokenKind::LBrace) {
            while !self.at(&TokenKind::RBrace) {
                if self.at_eof() {
                    self.error("E0161", "unexpected end of file in impl body", self.span());
                    break;
                }
                // A method may carry a visibility and attributes, the same as a
                // free function. They meant nothing to the impl body until now,
                // so `pub fn` inside an `impl` was a parse error -- in a module,
                // where a method is normally written `pub`, that made the
                // ordinary way to write an `impl` unusable.
                let is_pub = self.skip_method_decorations();
                let is_async = self.eat_contextual_async();
                if self.at_keyword(Keyword::Fn) {
                    self.advance();
                    match self.parse_fn_body(true, false) {
                        Some(mut f) => {
                            f.is_pub = is_pub;
                            f.is_async = is_async;
                            methods.push(f);
                        }
                        None => break,
                    }
                } else {
                    self.error("E0162", "expected `fn` in impl body", self.span());
                    self.recover_item_in_body();
                }
            }
            self.expect(TokenKind::RBrace, "E0163", "impl body");
        }
        let end = self.prev_span();
        Some(ImplBlock { generics, trait_path, self_ty, methods, span: start.to(end) })
    }

    /// Consumes the attributes and visibility that may precede a method,
    /// returning whether it was `pub`.
    fn skip_method_decorations(&mut self) -> bool {
        // `parse_attribute` consumes a `#` before looking, so it is only called
        // when one is there -- otherwise every non-attribute token after a method
        // became "expected `[` after `#`".
        while self.at(&TokenKind::Hash) && self.parse_attribute().is_some() {}
        self.eat_keyword(Keyword::Pub)
    }

    fn parse_const(&mut self) -> Option<ConstDecl> {
        let (name, name_span) = self.expect_ident("E0170", "after `const`")?;
        let mut ty = None;
        if self.eat(&TokenKind::Colon) {
            ty = Some(self.parse_type());
        }
        self.expect(TokenKind::Eq, "E0171", "const initializer");
        let value = self.parse_expr();
        self.eat_semi();
        let end = self.prev_span();
        Some(ConstDecl { name, name_span, ty, value, attrs: Vec::new(), is_pub: false, span: name_span.to(end) })
    }

    fn parse_use(&mut self) -> Option<UseDecl> {
        let start = self.span();
        let mut subtree = false;
        let mut alias = None;
        let mut path = match self.parse_path() {
            Some(p) => p,
            None => {
                self.error("E0180", "expected a path after `use`", self.span());
                return None;
            }
        };
        if self.eat(&TokenKind::ColonColon) && self.at(&TokenKind::LBrace) {
            // use a::b::{c, d}
            self.advance(); // {
            let mut segs = Vec::new();
            while !self.at(&TokenKind::RBrace) {
                if self.at_eof() {
                    break;
                }
                match self.expect_ident("E0181", "in `use` list") {
                    Some((name, sp)) => segs.push(PathSegment { name, span: sp, args: Vec::new(), bindings: Vec::new() }),
                    None => break,
                }
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RBrace, "E0182", "`use` list");
            // A grouped use is simplified into a single segment path for now.
            path.segments.extend(segs);
            subtree = true;
        }
        if self.eat_keyword(Keyword::As) {
            alias = Some(self.expect_ident("E0183", "after `as`")?.0);
        }
        let end = self.prev_span();
        Some(UseDecl { path, alias, subtree, span: start.to(end) })
    }

    fn parse_mod(&mut self) -> Option<ModDecl> {
        let (name, name_span) = self.expect_ident("E0190", "after `mod`")?;
        let mut items = None;
        if self.at(&TokenKind::LBrace) {
            self.advance();
            let mut list = Vec::new();
            loop {
                if !self.pending_items.is_empty() {
                    list.append(&mut self.pending_items);
                    continue;
                }
                if self.at(&TokenKind::RBrace) || self.at_eof() {
                    break;
                }
                match self.parse_item() {
                    Some(i) => list.push(i),
                    None => {
                        self.recover_item_in_body();
                    }
                }
            }
            self.expect(TokenKind::RBrace, "E0191", "module body");
            items = Some(list);
        } else {
            self.eat_semi();
        }
        let end = self.prev_span();
        Some(ModDecl { name, name_span, items, span: name_span.to(end) })
    }

    fn parse_type_alias(&mut self) -> Option<TypeAlias> {
        let (name, name_span) = self.expect_ident("E0195", "after `type`")?;
        let generics = self.parse_generic_params();
        self.expect(TokenKind::Eq, "E0196", "type alias");
        let ty = self.parse_type();
        self.eat_semi();
        let end = self.prev_span();
        Some(TypeAlias { name, name_span, generics, ty, span: name_span.to(end) })
    }

    // ---- type expressions ---------------------------------------------------

    pub fn parse_type(&mut self) -> TypeExpr {
        let start = self.span();
        let t = match self.kind().clone() {
            TokenKind::Amp => {
                self.advance();
                let mutable = self.eat_keyword(Keyword::Mut);
                let inner = Box::new(self.parse_type());
                let end = inner.span();
                TypeExpr::Ref { mutable, inner, span: start.to(end) }
            }
            TokenKind::Star => {
                self.advance();
                // `*mut T` and `*const T`. The qualifier is required: a bare `*T`
                // would leave the pointer's mutability unstated, and the two forms
                // print differently in diagnostics.
                let mutable = if self.eat_keyword(Keyword::Mut) {
                    true
                } else if self.eat_keyword(Keyword::Const) {
                    false
                } else {
                    let span = self.span();
                    self.error(
                        "E0224",
                        "a raw pointer needs `mut` or `const`, as in `*mut u8`",
                        span,
                    );
                    false
                };
                let inner = Box::new(self.parse_type());
                let end = inner.span();
                TypeExpr::Ptr { mutable, inner, span: start.to(end) }
            }
            TokenKind::LBracket => {
                self.advance();
                let elem = Box::new(self.parse_type());
                if self.eat(&TokenKind::Semi) {
                    let len = self.parse_expr();
                    let end = self.expect(TokenKind::RBracket, "E0220", "array type").unwrap_or(len.span);
                    TypeExpr::Array { elem, len: Box::new(len), span: start.to(end) }
                } else {
                    let end = self.expect(TokenKind::RBracket, "E0221", "slice type").unwrap_or(elem.span());
                    TypeExpr::Slice { elem, span: start.to(end) }
                }
            }
            TokenKind::LParen => {
                self.advance();
                let mut elems = Vec::new();
                if !self.at(&TokenKind::RParen) {
                    loop {
                        let t = self.parse_type();
                        let end = t.span();
                        elems.push(t);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                        let _ = end;
                        if self.at(&TokenKind::RParen) {
                            break;
                        }
                    }
                }
                let end = self.expect(TokenKind::RParen, "E0222", "tuple type").unwrap_or(start);
                TypeExpr::Tuple { elems, span: start.to(end) }
            }
            TokenKind::Keyword(Keyword::Fn) => {
                self.advance();
                let params = if self.eat(&TokenKind::LParen) {
                    let mut ps = Vec::new();
                    if !self.at(&TokenKind::RParen) {
                        loop {
                            ps.push(self.parse_type());
                            if !self.eat(&TokenKind::Comma) {
                                break;
                            }
                            if self.at(&TokenKind::RParen) {
                                break;
                            }
                        }
                    }
                    self.expect(TokenKind::RParen, "E0223", "function type parameters");
                    ps
                } else {
                    Vec::new()
                };
                let ret = if self.eat(&TokenKind::Arrow) {
                    Some(Box::new(self.parse_type()))
                } else {
                    None
                };
                let end = ret.as_ref().map(|r| r.span()).unwrap_or(start);
                TypeExpr::Fn { params, ret, span: start.to(end) }
            }
            TokenKind::Keyword(Keyword::Impl) => {
                self.advance();
                let bounds = self.parse_trait_bounds();
                let end = bounds.last().map(|p| p.span).unwrap_or(start);
                TypeExpr::ImplTrait { bounds, span: start.to(end) }
            }
            TokenKind::Keyword(Keyword::Dyn) => {
                self.advance();
                let bounds = self.parse_trait_bounds();
                let end = bounds.last().map(|p| p.span).unwrap_or(start);
                TypeExpr::DynTrait { bounds, span: start.to(end) }
            }
            TokenKind::Underscore => {
                let sp = self.advance().span;
                TypeExpr::Infer { span: sp }
            }
            TokenKind::Bang => {
                let sp = self.advance().span;
                TypeExpr::Never { span: sp }
            }
            TokenKind::Ident(_) | TokenKind::Keyword(Keyword::SelfType) | TokenKind::ColonColon => self.parse_type_path(),
            other => {
                let found = other.describe();
                let sp = self.span();
                self.diagnostics.push(
                    Diagnostic::error("E0224", format!("expected a type, found {found}"))
                        .at(sp)
                        .with_cause("a type expression was required here"),
                );
                TypeExpr::Path(Path { segments: Vec::new(), span: sp })
            }
        };
        t
    }

    /// Parses the contents of the `<…>` after a path segment name. The caller has
    /// already consumed `<` and split any `>>`. Each entry is either a type
    /// argument (`i64`) or an associated-type binding (`Item = u8`); both are
    /// kept so neither is silently dropped.
    fn parse_generic_args(&mut self, err_code: &'static str) -> (Vec<TypeExpr>, Vec<AssocTypeBinding>) {
        let mut args = Vec::new();
        let mut bindings = Vec::new();
        while !self.at(&TokenKind::Gt) {
            if self.at_eof() {
                break;
            }
            if let TokenKind::Ident(name) = self.kind().clone() {
                if self.nth_kind(1) == &TokenKind::Eq {
                    let name_span = self.advance().span;
                    self.advance(); // `=`
                    let ty = self.parse_type();
                    let span = name_span.to(ty.span());
                    bindings.push(AssocTypeBinding { name, name_span, ty, span });
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                    continue;
                }
            }
            args.push(self.parse_type());
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(TokenKind::Gt, err_code, "generic arguments");
        (args, bindings)
    }

    fn parse_type_path(&mut self) -> TypeExpr {
        let start = self.span();
        // Leading '::'
        if self.at(&TokenKind::ColonColon) {
            self.advance();
        }
        let mut segments = Vec::new();
        loop {
            let (name, sp) = match self.kind().clone() {
                TokenKind::Ident(name) => (name, self.advance().span),
                TokenKind::Keyword(Keyword::SelfType) => ("Self".to_string(), self.advance().span),
                TokenKind::Keyword(Keyword::SelfValue) => ("self".to_string(), self.advance().span),
                other => {
                    if segments.is_empty() {
                        let found = other.describe();
                        let sp = self.span();
                        self.diagnostics.push(
                            Diagnostic::error("E0225", format!("expected a type name, found {found}"))
                                .at(sp)
                                .with_cause("a type path must start with a name"),
                        );
                        return TypeExpr::Path(Path { segments, span: start });
                    }
                    break;
                }
            };
            let mut args = Vec::new();
            let mut bindings = Vec::new();
            if self.at(&TokenKind::Lt) {
                self.advance();
                self.split_closing_angles();
                (args, bindings) = self.parse_generic_args("E0226");
            }
            segments.push(PathSegment { name, span: sp, args, bindings });
            if self.eat(&TokenKind::ColonColon) {
                continue;
            }
            break;
        }
        let end = segments.last().map(|s| s.span).unwrap_or(start);
        TypeExpr::Path(Path { segments, span: start.to(end) })
    }

    pub fn parse_path(&mut self) -> Option<Path> {
        let start = self.span();
        if self.at(&TokenKind::ColonColon) {
            self.advance();
        }
        let mut segments = Vec::new();
        loop {
            let (name, sp) = match self.kind().clone() {
                TokenKind::Ident(name) => (name, self.advance().span),
                TokenKind::Keyword(Keyword::SelfType) => ("Self".to_string(), self.advance().span),
                TokenKind::Keyword(Keyword::SelfValue) => ("self".to_string(), self.advance().span),
                _ => break,
            };
            let mut args = Vec::new();
            let mut bindings = Vec::new();
            if self.at(&TokenKind::Lt) {
                self.advance();
                self.split_closing_angles();
                (args, bindings) = self.parse_generic_args("E0230");
            }
            segments.push(PathSegment { name, span: sp, args, bindings });
            if self.eat(&TokenKind::ColonColon) {
                continue;
            }
            break;
        }
        if segments.is_empty() {
            None
        } else {
            let end = segments.last().map(|s| s.span).unwrap_or(start);
            Some(Path { segments, span: start.to(end) })
        }
    }
}

/// A `derive` with only implemented traits is a real attribute, not a stub.
/// `Copy` marks value-copy types; `Json` synthesizes `to_json`/`from_json`;
/// `Default` synthesizes `default() -> Self`.
fn recognized_derive(attr: &Attribute) -> bool {
    (attr.name == "test" && attr.args.is_empty())
        || (attr.name == "derive"
            && !attr.args.is_empty()
            && attr.args.iter().all(|a| {
                a == "Copy"
                    || a == "Json"
                    || a == "Default"
                    || a == "PartialEq"
                    || a == "Clone"
                    || a == "Hash"
                    || a == "Debug"
            }))
}

/// Synthesizes `impl Name { pub fn debug_bytes(&self) -> Bytes { ... } }` for `#[derive(Debug)]`.
fn synthesize_derive_debug(s: &StructDecl, p: &mut Parser) -> Option<Item> {
    if !s.generics.is_empty() {
        p.diagnostics.push(
            Diagnostic::error("E0115", format!("`#[derive(Debug)]` does not support generic struct `{}` yet", s.name))
                .at(s.span),
        );
        return None;
    }
    let mut body = String::from("let mut out = JsonOut::new().begin_object()\n");
    for field in &s.fields {
        let fname = &field.name;
        let Some((kind, _ty_name)) = json_field_type_info(&field.ty) else {
            p.diagnostics.push(
                Diagnostic::error(
                    "E0115",
                    format!("`#[derive(Debug)]` cannot format field `{fname}` of `{}`", s.name),
                )
                .at(field.ty.span()),
            );
            return None;
        };
        match kind {
            "bytes" => body.push_str(&format!("out = out.key(\"{fname}\").string(self.{fname})\n")),
            "bool" => body.push_str(&format!("out = out.key(\"{fname}\").boolean(self.{fname})\n")),
            "i64" => body.push_str(&format!("out = out.key(\"{fname}\").int(self.{fname})\n")),
            "int_cast" => body.push_str(&format!("out = out.key(\"{fname}\").int(self.{fname} as i64)\n")),
            "str" => body.push_str(&format!("out = out.key(\"{fname}\").string(Bytes::from_str(self.{fname}))\n")),
            _ => body.push_str(&format!("out = out.key(\"{fname}\").json(self.{fname}.debug_bytes())\n")),
        }
    }
    body.push_str("out = out.end_object()\nreturn out.bytes()\n");
    let sname = &s.name;
    let src = format!("impl {sname} {{\n    pub fn debug_bytes(&self) -> Bytes {{\n{body}    }}\n}}\n");
    let (tokens, lex_errs) = crate::lexer::tokenize(&src, s.span.file);
    if !lex_errs.is_empty() {
        return None;
    }
    let mut sub = Parser::new(tokens, s.span.file);
    let item = sub.parse_item()?;
    if !sub.diagnostics.is_empty() {
        return None;
    }
    Some(item)
}

/// Synthesizes `impl Name { pub fn hash_u64(&self) -> u64 { ... } }` for `#[derive(Hash)]`
/// using deterministic FNV-1a 64-bit mixing.
fn synthesize_derive_hash(s: &StructDecl, p: &mut Parser) -> Option<Item> {
    if !s.generics.is_empty() {
        p.diagnostics.push(
            Diagnostic::error("E0115", format!("`#[derive(Hash)]` does not support generic struct `{}` yet", s.name))
                .at(s.span),
        );
        return None;
    }
    let mut lines = Vec::new();
    lines.push("let mut __h: u64 = 14695981039346656037u64".to_string());
    for field in &s.fields {
        let fname = &field.name;
        let mix = match &field.ty {
            TypeExpr::Path(path) if path.segments.len() == 1 && path.segments[0].args.is_empty() => {
                match path.segments[0].name.as_str() {
                    "Bytes" => format!("__h = (__h ^ self.{fname}.hash_u64()) * 1099511628211u64"),
                    "bool" => format!("__h = (__h ^ (if self.{fname} {{ 1u64 }} else {{ 0u64 }})) * 1099511628211u64"),
                    "char" | "i8" | "i16" | "i32" | "i64" | "i128"
                    | "u8" | "u16" | "u32" | "u64" | "u128" | "usize" | "isize" => {
                        format!("__h = (__h ^ (self.{fname} as u64)) * 1099511628211u64")
                    }
                    _ => format!("__h = (__h ^ self.{fname}.hash_u64()) * 1099511628211u64"),
                }
            }
            _ => {
                p.diagnostics.push(
                    Diagnostic::error(
                        "E0115",
                        format!("`#[derive(Hash)]` cannot hash field `{fname}` of `{}`", s.name),
                    )
                    .at(field.ty.span()),
                );
                return None;
            }
        };
        lines.push(mix);
    }
    lines.push("return __h".to_string());
    let sname = &s.name;
    let body = lines.join("\n        ");
    let src = format!("impl {sname} {{\n    pub fn hash_u64(&self) -> u64 {{\n        {body}\n    }}\n}}\n");
    let (tokens, lex_errs) = crate::lexer::tokenize(&src, s.span.file);
    if !lex_errs.is_empty() {
        return None;
    }
    let mut sub = Parser::new(tokens, s.span.file);
    let item = sub.parse_item()?;
    if !sub.diagnostics.is_empty() {
        return None;
    }
    Some(item)
}

/// Synthesizes `impl Name { pub fn clone(&self) -> Name { ... } }` for `#[derive(Clone)]`.
fn synthesize_derive_clone(s: &StructDecl, p: &mut Parser) -> Option<Item> {
    if !s.generics.is_empty() {
        p.diagnostics.push(
            Diagnostic::error("E0115", format!("`#[derive(Clone)]` does not support generic struct `{}` yet", s.name))
                .at(s.span),
        );
        return None;
    }
    let mut fields_init = Vec::new();
    for field in &s.fields {
        let fname = &field.name;
        let val = match &field.ty {
            TypeExpr::Path(path) if path.segments.len() == 1 && path.segments[0].args.is_empty() => {
                match path.segments[0].name.as_str() {
                    "Bytes" | "bool" | "char" | "i8" | "i16" | "i32" | "i64" | "i128"
                    | "u8" | "u16" | "u32" | "u64" | "u128" | "usize" | "isize" | "f32" | "f64" => {
                        format!("self.{fname}")
                    }
                    _ => format!("self.{fname}.clone()"),
                }
            }
            _ => {
                p.diagnostics.push(
                    Diagnostic::error(
                        "E0115",
                        format!("`#[derive(Clone)]` cannot clone field `{fname}` of `{}`", s.name),
                    )
                    .at(field.ty.span()),
                );
                return None;
            }
        };
        fields_init.push(format!("{fname}: {val}"));
    }
    let sname = &s.name;
    let body = fields_init.join(", ");
    let src = format!("impl {sname} {{\n    pub fn clone(&self) -> {sname} = {sname} {{ {body} }}\n}}\n");
    let (tokens, lex_errs) = crate::lexer::tokenize(&src, s.span.file);
    if !lex_errs.is_empty() {
        return None;
    }
    let mut sub = Parser::new(tokens, s.span.file);
    let item = sub.parse_item()?;
    if !sub.diagnostics.is_empty() {
        return None;
    }
    Some(item)
}

/// Synthesizes `impl Name { fn eq(&self, other: &Name) -> bool { ... } }` for `#[derive(PartialEq)]`.
fn synthesize_derive_partial_eq(s: &StructDecl, p: &mut Parser) -> Option<Item> {
    if !s.generics.is_empty() {
        p.diagnostics.push(
            Diagnostic::error("E0115", format!("`#[derive(PartialEq)]` does not support generic struct `{}` yet", s.name))
                .at(s.span),
        );
        return None;
    }
    let mut checks = Vec::new();
    for field in &s.fields {
        let fname = &field.name;
        let cmp = match &field.ty {
            TypeExpr::Path(path) if path.segments.len() == 1 && path.segments[0].args.is_empty() => {
                match path.segments[0].name.as_str() {
                    "Bytes" => format!("self.{fname}.equals(&other.{fname})"),
                    "bool" | "char" | "i8" | "i16" | "i32" | "i64" | "i128" | "u8" | "u16"
                    | "u32" | "u64" | "u128" | "usize" | "isize" | "f32" | "f64" => {
                        format!("self.{fname} == other.{fname}")
                    }
                    _ => format!("self.{fname}.eq(&other.{fname})"),
                }
            }
            _ => {
                p.diagnostics.push(
                    Diagnostic::error(
                        "E0115",
                        format!("`#[derive(PartialEq)]` cannot compare field `{fname}` of `{}`", s.name),
                    )
                    .at(field.ty.span()),
                );
                return None;
            }
        };
        checks.push(cmp);
    }
    let sname = &s.name;
    let body = if checks.is_empty() { "true".to_string() } else { checks.join(" && ") };
    let src = format!("impl {sname} {{\n    pub fn eq(&self, other: &{sname}) -> bool = {body}\n}}\n");
    let (tokens, lex_errs) = crate::lexer::tokenize(&src, s.span.file);
    if !lex_errs.is_empty() {
        return None;
    }
    let mut sub = Parser::new(tokens, s.span.file);
    let item = sub.parse_item()?;
    if !sub.diagnostics.is_empty() {
        return None;
    }
    Some(item)
}

/// Synthesizes `impl Name { fn default() -> Name { ... } }` for `#[derive(Default)]`.
fn synthesize_derive_default(s: &StructDecl, p: &mut Parser) -> Option<Item> {
    if !s.generics.is_empty() {
        p.diagnostics.push(
            Diagnostic::error("E0115", format!("`#[derive(Default)]` does not support generic struct `{}` yet", s.name))
                .at(s.span),
        );
        return None;
    }
    let mut fields_init = Vec::new();
    for field in &s.fields {
        let init_expr = match &field.ty {
            TypeExpr::Path(path) if path.segments.len() == 1 && path.segments[0].args.is_empty() => {
                match path.segments[0].name.as_str() {
                    "Bytes" => "Bytes::from_str(\"\")".to_string(),
                    "bool" => "false".to_string(),
                    "i8" => "0i8".to_string(),
                    "i16" => "0i16".to_string(),
                    "i32" => "0i32".to_string(),
                    "i64" => "0i64".to_string(),
                    "i128" => "0i128".to_string(),
                    "u8" => "0u8".to_string(),
                    "u16" => "0u16".to_string(),
                    "u32" => "0u32".to_string(),
                    "u64" => "0u64".to_string(),
                    "u128" => "0u128".to_string(),
                    "usize" => "0usize".to_string(),
                    "isize" => "0isize".to_string(),
                    "f32" => "0.0f32".to_string(),
                    "f64" => "0.0f64".to_string(),
                    other => format!("{other}::default()"),
                }
            }
            _ => {
                p.diagnostics.push(
                    Diagnostic::error(
                        "E0115",
                        format!("`#[derive(Default)]` cannot construct field `{}` of `{}`", field.name, s.name),
                    )
                    .at(field.ty.span()),
                );
                return None;
            }
        };
        fields_init.push(format!("{}: {init_expr}", field.name));
    }
    let sname = &s.name;
    let body = fields_init.join(", ");
    let src = format!("impl {sname} {{\n    fn default() -> {sname} = {sname} {{ {body} }}\n}}\n");
    let (tokens, lex_errs) = crate::lexer::tokenize(&src, s.span.file);
    if !lex_errs.is_empty() {
        return None;
    }
    let mut sub = Parser::new(tokens, s.span.file);
    let item = sub.parse_item()?;
    if !sub.diagnostics.is_empty() {
        return None;
    }
    Some(item)
}

/// Returns the simple type name for a struct field used by `#[derive(Json)]`.
fn json_field_type_info(ty: &TypeExpr) -> Option<(&'static str, String)> {
    match ty {
        TypeExpr::Path(p) if p.segments.len() == 1 && p.segments[0].args.is_empty() => {
            let name = p.segments[0].name.as_str();
            match name {
                "Bytes" => Some(("bytes", name.to_string())),
                "bool" => Some(("bool", name.to_string())),
                "i64" => Some(("i64", name.to_string())),
                "i8" | "i16" | "i32" | "u8" | "u16" | "u32" | "u64" | "usize" | "isize" => {
                    Some(("int_cast", name.to_string()))
                }
                _ => Some(("struct", name.to_string())),
            }
        }
        TypeExpr::Ref { mutable: false, inner, .. } => match inner.as_ref() {
            TypeExpr::Path(p) if p.segments.len() == 1 && p.segments[0].name == "str" => {
                Some(("str", "str".to_string()))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Synthesizes `impl Name { fn to_json(&self) -> Bytes ... fn from_json(doc: &Bytes) -> Option<Name> ... }`
/// for a struct decorated with `#[derive(Json)]`.
fn synthesize_derive_json(s: &StructDecl, p: &mut Parser) -> Option<Item> {
    if !s.generics.is_empty() {
        p.diagnostics.push(
            Diagnostic::error("E0115", format!("`#[derive(Json)]` does not support generic struct `{}` yet", s.name))
                .at(s.span),
        );
        return None;
    }
    let mut to_body = String::from("let mut out = JsonOut::new().begin_object()\n");
    let mut from_body = String::new();
    let mut field_names = Vec::new();
    for field in &s.fields {
        let Some((kind, ty_name)) = json_field_type_info(&field.ty) else {
            p.diagnostics.push(
                Diagnostic::error(
                    "E0115",
                    format!("`#[derive(Json)]` cannot serialize field `{}` of `{}`", field.name, s.name),
                )
                .at(field.ty.span())
                .with_cause("supported field types are `Bytes`, `&str`, `bool`, integer primitives, and nested `#[derive(Json)]` structs"),
            );
            return None;
        };
        let fname = &field.name;
        field_names.push(fname.clone());
        match kind {
            "bytes" => {
                to_body.push_str(&format!("out = out.key(\"{fname}\").string(self.{fname})\n"));
                from_body.push_str(&format!(
                    "let {fname} = match json_get(body, \"{fname}\") {{ Json::Text(v) => v, _ => return Option::None }}\n"
                ));
            }
            "str" => {
                p.diagnostics.push(
                    Diagnostic::error(
                        "E0115",
                        format!("`#[derive(Json)]` field `{fname}` uses `&str`; use `Bytes` for `from_json`"),
                    )
                    .at(field.ty.span()),
                );
                return None;
            }
            "bool" => {
                to_body.push_str(&format!("out = out.key(\"{fname}\").boolean(self.{fname})\n"));
                from_body.push_str(&format!(
                    "let {fname} = match json_get(body, \"{fname}\") {{ Json::Bool(v) => v, _ => return Option::None }}\n"
                ));
            }
            "i64" => {
                to_body.push_str(&format!("out = out.key(\"{fname}\").int(self.{fname})\n"));
                from_body.push_str(&format!(
                    "let {fname} = match json_get(body, \"{fname}\") {{ Json::Number(v) => json_number_as_i64(v), _ => return Option::None }}\n"
                ));
            }
            "int_cast" => {
                to_body.push_str(&format!("out = out.key(\"{fname}\").int(self.{fname} as i64)\n"));
                from_body.push_str(&format!(
                    "let {fname} = match json_get(body, \"{fname}\") {{ Json::Number(v) => json_number_as_i64(v) as {ty_name}, _ => return Option::None }}\n"
                ));
            }
            _ => {
                to_body.push_str(&format!("out = out.key(\"{fname}\").json(self.{fname}.to_json())\n"));
                from_body.push_str(&format!(
                    "let {fname} = match json_get(body, \"{fname}\") {{ Json::Object(v) => match {ty_name}::from_json_object(&v) {{ Option::Some(x) => x, _ => return Option::None }}, _ => return Option::None }}\n"
                ));
            }
        }
    }
    to_body.push_str("out = out.end_object()\nreturn out.bytes()\n");
    let ctor_fields = field_names.join(", ");
    let sname = &s.name;
    from_body.push_str(&format!("return Option::Some({sname} {{ {ctor_fields} }})\n"));

    let src = format!(
        "impl {sname} {{\n    fn to_json(&self) -> Bytes {{\n{to_body}    }}\n    fn from_json_object(body: &Bytes) -> Option<{sname}> {{\n{from_body}    }}\n    fn from_json(doc: &Bytes) -> Option<{sname}> {{\n        return match json_parse(doc) {{\n            Json::Object(body) => {sname}::from_json_object(&body),\n            _ => Option::None,\n        }}\n    }}\n}}\n"
    );
    let (tokens, lex_errs) = crate::lexer::tokenize(&src, s.span.file);
    if !lex_errs.is_empty() {
        return None;
    }
    let mut sub = Parser::new(tokens, s.span.file);
    let item = sub.parse_item()?;
    if !sub.diagnostics.is_empty() {
        return None;
    }
    Some(item)
}

/// Attaches attributes and visibility onto an item. Visibility is kept so that
/// semantic analysis can refuse a cross-module reference to a private item.
fn apply_attrs(item: &mut Item, attrs: Vec<Attribute>, pub_keyword: bool, p: &mut Parser) {
    // Implemented attributes are silent; everything else still warns so builds
    // stay honest instead of silently dropping unknown attributes.
    for attr in &attrs {
        if recognized_derive(attr) {
            continue;
        }
        p.diagnostics.push(
            Diagnostic::warning(
                "W0010",
                format!("attribute `#[{}]` is not implemented yet and will be ignored", attr.name),
            )
            .at(attr.span),
        );
    }
    match item {
        Item::Fn(f) => {
            f.attrs = attrs;
            f.is_pub = pub_keyword;
        }
        Item::Struct(s) => {
            let wants_json = attrs
                .iter()
                .any(|a| a.name == "derive" && a.args.iter().any(|x| x == "Json"));
            let wants_default = attrs
                .iter()
                .any(|a| a.name == "derive" && a.args.iter().any(|x| x == "Default"));
            let wants_eq = attrs
                .iter()
                .any(|a| a.name == "derive" && a.args.iter().any(|x| x == "PartialEq"));
            let wants_clone = attrs
                .iter()
                .any(|a| a.name == "derive" && a.args.iter().any(|x| x == "Clone"));
            let wants_hash = attrs
                .iter()
                .any(|a| a.name == "derive" && a.args.iter().any(|x| x == "Hash"));
            let wants_debug = attrs
                .iter()
                .any(|a| a.name == "derive" && a.args.iter().any(|x| x == "Debug"));
            s.attrs = attrs;
            s.is_pub = pub_keyword;
            if wants_json {
                if let Some(impl_item) = synthesize_derive_json(s, p) {
                    p.pending_items.push(impl_item);
                }
            }
            if wants_default {
                if let Some(impl_item) = synthesize_derive_default(s, p) {
                    p.pending_items.push(impl_item);
                }
            }
            if wants_eq {
                if let Some(impl_item) = synthesize_derive_partial_eq(s, p) {
                    p.pending_items.push(impl_item);
                }
            }
            if wants_clone {
                if let Some(impl_item) = synthesize_derive_clone(s, p) {
                    p.pending_items.push(impl_item);
                }
            }
            if wants_hash {
                if let Some(impl_item) = synthesize_derive_hash(s, p) {
                    p.pending_items.push(impl_item);
                }
            }
            if wants_debug {
                if let Some(impl_item) = synthesize_derive_debug(s, p) {
                    p.pending_items.push(impl_item);
                }
            }
        }
        Item::Enum(e) => {
            e.attrs = attrs;
            e.is_pub = pub_keyword;
        }
        Item::Const(c) => {
            c.attrs = attrs;
            c.is_pub = pub_keyword;
        }
        _ => {}
    }
}

/// Desugars default parameter values and named arguments (`name = expr`) into
/// normal positional call arguments evaluated at each call site.
fn desugar_default_and_named_calls(p: &mut Parser, items: &mut [Item]) {
    let defaults = p.fn_defaults.clone();
    let mut errors = Vec::new();
    for item in items {
        match item {
            Item::Fn(f) => {
                if let Some(body) = &mut f.body {
                    rewrite_defaults_in_block(body, &defaults, &mut errors);
                }
            }
            Item::Impl(imp) => {
                for m in &mut imp.methods {
                    if let Some(body) = &mut m.body {
                        rewrite_defaults_in_block(body, &defaults, &mut errors);
                    }
                }
            }
            _ => {}
        }
    }
    p.diagnostics.extend(errors);
}

fn rewrite_defaults_in_block(
    block: &mut Block,
    defaults: &std::collections::HashMap<String, Vec<(String, Option<Expr>)>>,
    errors: &mut Vec<Diagnostic>,
) {
    for stmt in &mut block.stmts {
        match &mut stmt.kind {
            StmtKind::Let(l) => {
                if let Some(init) = &mut l.init {
                    rewrite_defaults_in_expr(init, defaults, errors);
                }
            }
            StmtKind::Expr(e) => rewrite_defaults_in_expr(e, defaults, errors),
            StmtKind::Item(_) => {}
        }
    }
    if let Some(tail) = &mut block.tail {
        rewrite_defaults_in_expr(tail, defaults, errors);
    }
}

fn rewrite_call_args_for_defaults(
    callee_name: &str,
    args: &mut Vec<Expr>,
    call_span: Span,
    defaults: &std::collections::HashMap<String, Vec<(String, Option<Expr>)>>,
    errors: &mut Vec<Diagnostic>,
) {
    let Some(sig) = defaults.get(callee_name) else {
        return;
    };
    let has_named = args.iter().any(|a| {
        matches!(&a.kind, ExprKind::Assign { place, .. } if matches!(&place.kind, ExprKind::Ident(_)))
    });
    if !has_named && args.len() >= sig.len() {
        return;
    }

    let mut slots: Vec<Option<Expr>> = vec![None; sig.len()];
    let mut seen_named = false;
    let mut pos = 0usize;
    let old_args = std::mem::take(args);
    for arg in old_args {
        if let ExprKind::Assign { place, value } = arg.kind {
            if let ExprKind::Ident(name) = place.kind {
                seen_named = true;
                let Some(idx) = sig.iter().position(|(pn, _)| pn == &name) else {
                    errors.push(
                        Diagnostic::error(
                            "E0117",
                            format!("unknown parameter name `{name}` in call to `{callee_name}`"),
                        )
                        .at(place.span),
                    );
                    continue;
                };
                if slots[idx].is_some() {
                    errors.push(
                        Diagnostic::error(
                            "E0117",
                            format!("argument for parameter `{name}` specified more than once in call to `{callee_name}`"),
                        )
                        .at(place.span),
                    );
                    continue;
                }
                slots[idx] = Some(*value);
                continue;
            }
            if seen_named {
                errors.push(
                    Diagnostic::error(
                        "E0117",
                        format!("positional argument cannot follow named argument in call to `{callee_name}`"),
                    )
                    .at(arg.span),
                );
                continue;
            }
            if pos < slots.len() {
                slots[pos] = Some(Expr {
                    kind: ExprKind::Assign { place, value },
                    span: arg.span,
                });
                pos += 1;
            }
        } else {
            if seen_named {
                errors.push(
                    Diagnostic::error(
                        "E0117",
                        format!("positional argument cannot follow named argument in call to `{callee_name}`"),
                    )
                    .at(arg.span),
                );
                continue;
            }
            if pos < slots.len() {
                slots[pos] = Some(arg);
                pos += 1;
            } else {
                args.push(arg);
            }
        }
    }

    let mut out = Vec::with_capacity(sig.len());
    for (idx, (pname, def)) in sig.iter().enumerate() {
        match slots[idx].take() {
            Some(expr) => out.push(expr),
            None => match def {
                Some(def_expr) => out.push(def_expr.clone()),
                None => {
                    errors.push(
                        Diagnostic::error(
                            "E0117",
                            format!("missing required argument `{pname}` in call to `{callee_name}`"),
                        )
                        .at(call_span),
                    );
                }
            },
        }
    }
    *args = out;
}

fn rewrite_defaults_in_expr(
    expr: &mut Expr,
    defaults: &std::collections::HashMap<String, Vec<(String, Option<Expr>)>>,
    errors: &mut Vec<Diagnostic>,
) {
    match &mut expr.kind {
        ExprKind::Call { callee, args, .. } => {
            rewrite_defaults_in_expr(callee, defaults, errors);
            for a in args.iter_mut() {
                rewrite_defaults_in_expr(a, defaults, errors);
            }
            let fname = match &callee.kind {
                ExprKind::Ident(n) => Some(n.clone()),
                ExprKind::Path(path) if path.segments.len() == 1 => {
                    Some(path.segments[0].name.clone())
                }
                _ => None,
            };
            if let Some(name) = fname {
                rewrite_call_args_for_defaults(&name, args, expr.span, defaults, errors);
            }
        }
        ExprKind::MethodCall { receiver, method, args, .. } => {
            rewrite_defaults_in_expr(receiver, defaults, errors);
            for a in args.iter_mut() {
                rewrite_defaults_in_expr(a, defaults, errors);
            }
            rewrite_call_args_for_defaults(method, args, expr.span, defaults, errors);
        }
        ExprKind::Block(b) | ExprKind::Unsafe(b) | ExprKind::Defer(b) => {
            rewrite_defaults_in_block(b, defaults, errors);
        }
        ExprKind::If { cond, then_block, else_branch } => {
            rewrite_defaults_in_expr(cond, defaults, errors);
            rewrite_defaults_in_block(then_block, defaults, errors);
            if let Some(eb) = else_branch {
                rewrite_defaults_in_expr(eb, defaults, errors);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            rewrite_defaults_in_expr(scrutinee, defaults, errors);
            for arm in arms {
                if let Some(g) = &mut arm.guard {
                    rewrite_defaults_in_expr(g, defaults, errors);
                }
                rewrite_defaults_in_expr(&mut arm.body, defaults, errors);
            }
        }
        ExprKind::While { cond, body } => {
            rewrite_defaults_in_expr(cond, defaults, errors);
            rewrite_defaults_in_block(body, defaults, errors);
        }
        ExprKind::Loop { body } => rewrite_defaults_in_block(body, defaults, errors),
        ExprKind::For { iter, body, .. } => {
            rewrite_defaults_in_expr(iter, defaults, errors);
            rewrite_defaults_in_block(body, defaults, errors);
        }
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Assign { place: lhs, value: rhs }
        | ExprKind::AssignOp { place: lhs, value: rhs, .. }
        | ExprKind::Index { base: lhs, index: rhs } => {
            rewrite_defaults_in_expr(lhs, defaults, errors);
            rewrite_defaults_in_expr(rhs, defaults, errors);
        }
        ExprKind::Unary { operand, .. }
        | ExprKind::Ref { operand, .. }
        | ExprKind::Cast { expr: operand, .. }
        | ExprKind::Try(operand)
        | ExprKind::Move(operand)
        | ExprKind::Await { base: operand, .. }
        | ExprKind::FieldAccess { base: operand, .. } => {
            rewrite_defaults_in_expr(operand, defaults, errors);
        }
        ExprKind::Return(Some(v)) | ExprKind::Break(Some(v)) => {
            rewrite_defaults_in_expr(v, defaults, errors);
        }
        ExprKind::ArrayLit { elems } | ExprKind::Tuple { elems } => {
            for e in elems {
                rewrite_defaults_in_expr(e, defaults, errors);
            }
        }
        ExprKind::Closure { body, .. } => rewrite_defaults_in_expr(body, defaults, errors),
        _ => {}
    }
}

/// Returns true if `expr` is trivially constant `false` (`false`, `!true`, or nested block).
fn is_const_false_expr(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::BoolLit(false) => true,
        ExprKind::Unary { op: UnaryOp::Not, operand } => {
            matches!(&operand.kind, ExprKind::BoolLit(true))
        }
        ExprKind::Block(b) if b.stmts.is_empty() => {
            b.tail.as_deref().is_some_and(is_const_false_expr)
        }
        _ => false,
    }
}

pub(super) fn warn_if_const_false_contract(p: &mut Parser, block: &Block, kind: &str, fn_name: &str) {
    let is_false = block.stmts.is_empty() && block.tail.as_deref().is_some_and(is_const_false_expr);
    if is_false {
        let msg = if fn_name.is_empty() {
            format!("`{kind}` contract condition is statically `false`")
        } else {
            format!("`{kind}` contract condition in `{fn_name}` is statically `false`")
        };
        p.diagnostics.push(
            Diagnostic::warning("W0104", msg)
                .at(block.span)
                .with_cause("this contract will always panic when reached at runtime"),
        );
    }
}

#[derive(Clone, Copy)]
enum ConstVal {
    Int(i128),
    Bool(bool),
}

fn eval_const_val(expr: &Expr, env: &std::collections::HashMap<&str, ConstVal>) -> Option<ConstVal> {
    match &expr.kind {
        ExprKind::IntLit { value, .. } => Some(ConstVal::Int(*value as i128)),
        ExprKind::BoolLit(b) => Some(ConstVal::Bool(*b)),
        ExprKind::Ident(name) => env.get(name.as_str()).copied(),
        ExprKind::Unary { op: UnaryOp::Neg, operand } => match eval_const_val(operand, env)? {
            ConstVal::Int(n) => Some(ConstVal::Int(-n)),
            _ => None,
        },
        ExprKind::Unary { op: UnaryOp::Not, operand } => match eval_const_val(operand, env)? {
            ConstVal::Bool(b) => Some(ConstVal::Bool(!b)),
            _ => None,
        },
        ExprKind::Block(b) if b.stmts.is_empty() => eval_const_val(b.tail.as_deref()?, env),
        ExprKind::Binary { op, lhs, rhs } => {
            let l = eval_const_val(lhs, env)?;
            let r = eval_const_val(rhs, env)?;
            match (op, l, r) {
                (BinaryOp::Eq, ConstVal::Int(a), ConstVal::Int(b)) => Some(ConstVal::Bool(a == b)),
                (BinaryOp::Ne, ConstVal::Int(a), ConstVal::Int(b)) => Some(ConstVal::Bool(a != b)),
                (BinaryOp::Lt, ConstVal::Int(a), ConstVal::Int(b)) => Some(ConstVal::Bool(a < b)),
                (BinaryOp::Le, ConstVal::Int(a), ConstVal::Int(b)) => Some(ConstVal::Bool(a <= b)),
                (BinaryOp::Gt, ConstVal::Int(a), ConstVal::Int(b)) => Some(ConstVal::Bool(a > b)),
                (BinaryOp::Ge, ConstVal::Int(a), ConstVal::Int(b)) => Some(ConstVal::Bool(a >= b)),
                (BinaryOp::Eq, ConstVal::Bool(a), ConstVal::Bool(b)) => Some(ConstVal::Bool(a == b)),
                (BinaryOp::Ne, ConstVal::Bool(a), ConstVal::Bool(b)) => Some(ConstVal::Bool(a != b)),
                (BinaryOp::And, ConstVal::Bool(a), ConstVal::Bool(b)) => Some(ConstVal::Bool(a && b)),
                (BinaryOp::Or, ConstVal::Bool(a), ConstVal::Bool(b)) => Some(ConstVal::Bool(a || b)),
                (BinaryOp::Add, ConstVal::Int(a), ConstVal::Int(b)) => Some(ConstVal::Int(a.checked_add(b)?)),
                (BinaryOp::Sub, ConstVal::Int(a), ConstVal::Int(b)) => Some(ConstVal::Int(a.checked_sub(b)?)),
                (BinaryOp::Mul, ConstVal::Int(a), ConstVal::Int(b)) => Some(ConstVal::Int(a.checked_mul(b)?)),
                _ => None,
            }
        }
        _ => None,
    }
}

fn check_static_contract_calls(p: &mut Parser, items: &[Item]) {
    let contracts = p.fn_contracts.clone();
    let mut consts: std::collections::HashMap<String, ConstVal> = std::collections::HashMap::new();
    let empty_env: std::collections::HashMap<&str, ConstVal> = std::collections::HashMap::new();
    for item in items {
        if let Item::Const(c) = item {
            if let Some(v) = eval_const_val(&c.value, &empty_env) {
                consts.insert(c.name.clone(), v);
            }
        }
    }
    let mut warnings = Vec::new();
    for item in items {
        match item {
            Item::Fn(f) => {
                if let Some(body) = &f.body {
                    let mut scope = consts.clone();
                    scan_block_contracts(body, &contracts, &mut scope, &mut warnings);
                }
            }
            Item::Impl(imp) => {
                for m in &imp.methods {
                    if let Some(body) = &m.body {
                        let mut scope = consts.clone();
                        scan_block_contracts(body, &contracts, &mut scope, &mut warnings);
                    }
                }
            }
            _ => {}
        }
    }
    p.diagnostics.extend(warnings);
}

fn scan_block_contracts(
    block: &Block,
    contracts: &std::collections::HashMap<String, (Vec<String>, Vec<Block>)>,
    scope: &mut std::collections::HashMap<String, ConstVal>,
    out: &mut Vec<Diagnostic>,
) {
    let saved = scope.clone();
    for stmt in &block.stmts {
        match &stmt.kind {
            StmtKind::Let(l) => {
                if let Some(init) = &l.init {
                    scan_expr_contracts(init, contracts, scope, out);
                    if !l.mutable {
                        if let PatternKind::Binding { name, mutable: false, .. } = &l.pattern.kind {
                            let ref_env: std::collections::HashMap<&str, ConstVal> =
                                scope.iter().map(|(k, v)| (k.as_str(), *v)).collect();
                            if let Some(v) = eval_const_val(init, &ref_env) {
                                scope.insert(name.clone(), v);
                            } else {
                                scope.remove(name);
                            }
                        }
                    } else if let PatternKind::Binding { name, .. } = &l.pattern.kind {
                        scope.remove(name);
                    }
                }
            }
            StmtKind::Expr(e) => scan_expr_contracts(e, contracts, scope, out),
            StmtKind::Item(_) => {}
        }
    }
    if let Some(tail) = &block.tail {
        scan_expr_contracts(tail, contracts, scope, out);
    }
    *scope = saved;
}

fn scan_expr_contracts(
    expr: &Expr,
    contracts: &std::collections::HashMap<String, (Vec<String>, Vec<Block>)>,
    scope: &mut std::collections::HashMap<String, ConstVal>,
    out: &mut Vec<Diagnostic>,
) {
    match &expr.kind {
        ExprKind::Call { callee, args, .. } => {
            let fname = match &callee.kind {
                ExprKind::Ident(n) => Some(n.as_str()),
                ExprKind::Path(path) if path.segments.len() == 1 => {
                    Some(path.segments[0].name.as_str())
                }
                _ => None,
            };
            if let Some(name) = fname {
                if let Some((pnames, reqs)) = contracts.get(name) {
                    let outer_env: std::collections::HashMap<&str, ConstVal> =
                        scope.iter().map(|(k, v)| (k.as_str(), *v)).collect();
                    let mut env = std::collections::HashMap::new();
                    for (pn, arg) in pnames.iter().zip(args.iter()) {
                        if let Some(v) = eval_const_val(arg, &outer_env) {
                            env.insert(pn.as_str(), v);
                        }
                    }
                    for req in reqs {
                        if req.stmts.is_empty() {
                            if let Some(tail) = req.tail.as_deref() {
                                if matches!(eval_const_val(tail, &env), Some(ConstVal::Bool(false))) {
                                    out.push(
                                        Diagnostic::warning(
                                            "W0105",
                                            format!("call to `{name}` violates its `requires` contract at compile time"),
                                        )
                                        .at(expr.span)
                                        .with_cause("the constant arguments passed here evaluate the precondition to `false`"),
                                    );
                                }
                            }
                        }
                    }
                }
            }
            scan_expr_contracts(callee, contracts, scope, out);
            for a in args {
                scan_expr_contracts(a, contracts, scope, out);
            }
        }
        ExprKind::Block(b) | ExprKind::Unsafe(b) | ExprKind::Defer(b) => {
            scan_block_contracts(b, contracts, scope, out);
        }
        ExprKind::If { cond, then_block, else_branch } => {
            scan_expr_contracts(cond, contracts, scope, out);
            scan_block_contracts(then_block, contracts, scope, out);
            if let Some(eb) = else_branch {
                scan_expr_contracts(eb, contracts, scope, out);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            scan_expr_contracts(scrutinee, contracts, scope, out);
            for arm in arms {
                let saved = scope.clone();
                if let Some(g) = &arm.guard {
                    scan_expr_contracts(g, contracts, scope, out);
                }
                scan_expr_contracts(&arm.body, contracts, scope, out);
                *scope = saved;
            }
        }
        ExprKind::While { cond, body } => {
            scan_expr_contracts(cond, contracts, scope, out);
            scan_block_contracts(body, contracts, scope, out);
        }
        ExprKind::Loop { body } => scan_block_contracts(body, contracts, scope, out),
        ExprKind::For { iter, body, .. } => {
            scan_expr_contracts(iter, contracts, scope, out);
            scan_block_contracts(body, contracts, scope, out);
        }
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Assign { place: lhs, value: rhs }
        | ExprKind::AssignOp { place: lhs, value: rhs, .. }
        | ExprKind::Index { base: lhs, index: rhs } => {
            scan_expr_contracts(lhs, contracts, scope, out);
            scan_expr_contracts(rhs, contracts, scope, out);
        }
        ExprKind::Unary { operand, .. }
        | ExprKind::Ref { operand, .. }
        | ExprKind::Cast { expr: operand, .. }
        | ExprKind::Try(operand)
        | ExprKind::Move(operand)
        | ExprKind::Await { base: operand, .. }
        | ExprKind::FieldAccess { base: operand, .. } => {
            scan_expr_contracts(operand, contracts, scope, out);
        }
        ExprKind::Return(Some(v)) | ExprKind::Break(Some(v)) => {
            scan_expr_contracts(v, contracts, scope, out);
        }
        ExprKind::MethodCall { receiver, method, args, .. } => {
            if let Some((pnames, reqs)) = contracts.get(method) {
                let outer_env: std::collections::HashMap<&str, ConstVal> =
                    scope.iter().map(|(k, v)| (k.as_str(), *v)).collect();
                let mut env = std::collections::HashMap::new();
                for (pn, arg) in pnames.iter().zip(args.iter()) {
                    if let Some(v) = eval_const_val(arg, &outer_env) {
                        env.insert(pn.as_str(), v);
                    }
                }
                for req in reqs {
                    if req.stmts.is_empty() {
                        if let Some(tail) = req.tail.as_deref() {
                            if matches!(eval_const_val(tail, &env), Some(ConstVal::Bool(false))) {
                                out.push(
                                    Diagnostic::warning(
                                        "W0105",
                                        format!("call to `{method}` violates its `requires` contract at compile time"),
                                    )
                                    .at(expr.span)
                                    .with_cause("the constant arguments passed here evaluate the precondition to `false`"),
                                );
                            }
                        }
                    }
                }
            }
            scan_expr_contracts(receiver, contracts, scope, out);
            for a in args {
                scan_expr_contracts(a, contracts, scope, out);
            }
        }
        ExprKind::ArrayLit { elems } | ExprKind::Tuple { elems } => {
            for e in elems {
                scan_expr_contracts(e, contracts, scope, out);
            }
        }
        ExprKind::Closure { body, .. } => {
            let mut inner = scope.clone();
            scan_expr_contracts(body, contracts, &mut inner, out);
        }
        _ => {}
    }
}

/// Builds `if !(<cond_block>) { panic(<msg>) }` as a statement.
pub(super) fn contract_check_stmt(cond_block: Block, msg: String) -> Stmt {
    let sp = cond_block.span;
    let cond = Expr {
        kind: ExprKind::Unary {
            op: UnaryOp::Not,
            operand: Box::new(Expr { kind: ExprKind::Block(cond_block), span: sp }),
        },
        span: sp,
    };
    let panic_call = Expr {
        kind: ExprKind::Call {
            callee: Box::new(Expr { kind: ExprKind::Ident("panic".into()), span: sp }),
            args: vec![Expr { kind: ExprKind::StrLit(msg), span: sp }],
            trailing_comma: false,
        },
        span: sp,
    };
    let then_block = Block {
        stmts: vec![Stmt { kind: StmtKind::Expr(panic_call), span: sp }],
        tail: None,
        span: sp,
    };
    Stmt {
        kind: StmtKind::Expr(Expr {
            kind: ExprKind::If {
                cond: Box::new(cond),
                then_block,
                else_branch: None,
            },
            span: sp,
        }),
        span: sp,
    }
}

fn ensures_check_stmts(fn_name: &str, ensures: &[Block]) -> Vec<Stmt> {
    ensures
        .iter()
        .cloned()
        .map(|b| contract_check_stmt(b, format!("contract violation: ensures failed in `{fn_name}`")))
        .collect()
}

fn wrap_expr_with_ensures(val: Expr, fn_name: &str, ensures: &[Block], is_return: bool) -> Expr {
    let sp = val.span;
    let mut stmts = Vec::with_capacity(ensures.len() + 1);
    stmts.push(Stmt {
        kind: StmtKind::Let(LetStmt {
            mutable: false,
            pattern: Pattern {
                kind: PatternKind::Binding { name: "result".into(), mutable: false, by_ref: None },
                span: sp,
            },
            ty: None,
            init: Some(val),
            else_block: None,
            span: sp,
        }),
        span: sp,
    });
    stmts.extend(ensures_check_stmts(fn_name, ensures));
    let res_ident = Expr { kind: ExprKind::Ident("result".into()), span: sp };
    let tail = if is_return {
        Expr { kind: ExprKind::Return(Some(Box::new(res_ident))), span: sp }
    } else {
        res_ident
    };
    Expr {
        kind: ExprKind::Block(Block { stmts, tail: Some(Box::new(tail)), span: sp }),
        span: sp,
    }
}

fn rewrite_returns_in_block(block: &mut Block, fn_name: &str, ensures: &[Block]) {
    for stmt in &mut block.stmts {
        match &mut stmt.kind {
            StmtKind::Let(l) => {
                if let Some(init) = &mut l.init {
                    rewrite_returns_in_expr(init, fn_name, ensures);
                }
            }
            StmtKind::Expr(e) => rewrite_returns_in_expr(e, fn_name, ensures),
            StmtKind::Item(_) => {}
        }
    }
    if let Some(tail) = &mut block.tail {
        rewrite_returns_in_expr(tail, fn_name, ensures);
    }
}

fn rewrite_returns_in_expr(expr: &mut Expr, fn_name: &str, ensures: &[Block]) {
    match &mut expr.kind {
        ExprKind::Return(Some(val)) => {
            let mut inner = *val.clone();
            rewrite_returns_in_expr(&mut inner, fn_name, ensures);
            *expr = wrap_expr_with_ensures(inner, fn_name, ensures, true);
        }
        ExprKind::Return(None) => {
            let sp = expr.span;
            let mut stmts = ensures_check_stmts(fn_name, ensures);
            stmts.push(Stmt {
                kind: StmtKind::Expr(Expr { kind: ExprKind::Return(None), span: sp }),
                span: sp,
            });
            *expr = Expr {
                kind: ExprKind::Block(Block { stmts, tail: None, span: sp }),
                span: sp,
            };
        }
        ExprKind::Block(b) | ExprKind::Unsafe(b) | ExprKind::Defer(b) => {
            rewrite_returns_in_block(b, fn_name, ensures);
        }
        ExprKind::If { cond, then_block, else_branch } => {
            rewrite_returns_in_expr(cond, fn_name, ensures);
            rewrite_returns_in_block(then_block, fn_name, ensures);
            if let Some(eb) = else_branch {
                rewrite_returns_in_expr(eb, fn_name, ensures);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            rewrite_returns_in_expr(scrutinee, fn_name, ensures);
            for arm in arms {
                if let Some(g) = &mut arm.guard {
                    rewrite_returns_in_expr(g, fn_name, ensures);
                }
                rewrite_returns_in_expr(&mut arm.body, fn_name, ensures);
            }
        }
        ExprKind::While { cond, body } => {
            rewrite_returns_in_expr(cond, fn_name, ensures);
            rewrite_returns_in_block(body, fn_name, ensures);
        }
        ExprKind::Loop { body } => rewrite_returns_in_block(body, fn_name, ensures),
        ExprKind::For { iter, body, .. } => {
            rewrite_returns_in_expr(iter, fn_name, ensures);
            rewrite_returns_in_block(body, fn_name, ensures);
        }
        ExprKind::Unary { operand, .. }
        | ExprKind::Ref { operand, .. }
        | ExprKind::Cast { expr: operand, .. }
        | ExprKind::Try(operand)
        | ExprKind::Move(operand)
        | ExprKind::Await { base: operand, .. }
        | ExprKind::FieldAccess { base: operand, .. } => {
            rewrite_returns_in_expr(operand, fn_name, ensures);
        }
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Assign { place: lhs, value: rhs }
        | ExprKind::AssignOp { place: lhs, value: rhs, .. }
        | ExprKind::Index { base: lhs, index: rhs } => {
            rewrite_returns_in_expr(lhs, fn_name, ensures);
            rewrite_returns_in_expr(rhs, fn_name, ensures);
        }
        ExprKind::Call { callee, args, .. } => {
            rewrite_returns_in_expr(callee, fn_name, ensures);
            for a in args {
                rewrite_returns_in_expr(a, fn_name, ensures);
            }
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            rewrite_returns_in_expr(receiver, fn_name, ensures);
            for a in args {
                rewrite_returns_in_expr(a, fn_name, ensures);
            }
        }
        ExprKind::ArrayLit { elems } | ExprKind::Tuple { elems } => {
            for e in elems {
                rewrite_returns_in_expr(e, fn_name, ensures);
            }
        }
        ExprKind::ArrayRepeat { value, count } => {
            rewrite_returns_in_expr(value, fn_name, ensures);
            rewrite_returns_in_expr(count, fn_name, ensures);
        }
        ExprKind::StructLit { fields, base, .. } => {
            for f in fields {
                if let Some(v) = &mut f.value {
                    rewrite_returns_in_expr(v, fn_name, ensures);
                }
            }
            if let Some(b) = base {
                rewrite_returns_in_expr(b, fn_name, ensures);
            }
        }
        ExprKind::Break(Some(v)) => rewrite_returns_in_expr(v, fn_name, ensures),
        ExprKind::Range { start, end, .. } => {
            if let Some(s) = start {
                rewrite_returns_in_expr(s, fn_name, ensures);
            }
            if let Some(e) = end {
                rewrite_returns_in_expr(e, fn_name, ensures);
            }
        }
        // Do not descend into closures: their `return` belongs to the closure.
        ExprKind::Closure { .. }
        | ExprKind::IntLit { .. }
        | ExprKind::FloatLit { .. }
        | ExprKind::StrLit(_)
        | ExprKind::StrInterp(_)
        | ExprKind::CharLit(_)
        | ExprKind::BoolLit(_)
        | ExprKind::Ident(_)
        | ExprKind::Path(_)
        | ExprKind::Sizeof { .. }
        | ExprKind::Break(None)
        | ExprKind::Continue
        | ExprKind::Infer => {}
    }
}

/// Extracts `old(expr)` calls inside `ensures` blocks into pre-body `let`
/// bindings (`__umay_old_0`, ...), enabling postconditions that compare the
/// return value or mutated fields against entry-state values.
fn extract_old_in_block(block: &mut Block, captures: &mut Vec<Stmt>) {
    for stmt in &mut block.stmts {
        match &mut stmt.kind {
            StmtKind::Let(l) => {
                if let Some(init) = &mut l.init {
                    extract_old_in_expr(init, captures);
                }
            }
            StmtKind::Expr(e) => extract_old_in_expr(e, captures),
            StmtKind::Item(_) => {}
        }
    }
    if let Some(tail) = &mut block.tail {
        extract_old_in_expr(tail, captures);
    }
}

fn extract_old_in_expr(expr: &mut Expr, captures: &mut Vec<Stmt>) {
    if let ExprKind::Call { callee, args, .. } = &mut expr.kind {
        if matches!(&callee.kind, ExprKind::Ident(name) if name == "old") && args.len() == 1 {
            let inner = args.remove(0);
            let sp = expr.span;
            let name = format!("__umay_old_{}", captures.len());
            captures.push(Stmt {
                kind: StmtKind::Let(LetStmt {
                    mutable: false,
                    pattern: Pattern {
                        kind: PatternKind::Binding {
                            name: name.clone(),
                            mutable: false,
                            by_ref: None,
                        },
                        span: sp,
                    },
                    ty: None,
                    init: Some(inner),
                    else_block: None,
                    span: sp,
                }),
                span: sp,
            });
            *expr = Expr { kind: ExprKind::Ident(name), span: sp };
            return;
        }
    }
    match &mut expr.kind {
        ExprKind::Block(b) | ExprKind::Unsafe(b) | ExprKind::Defer(b) => {
            extract_old_in_block(b, captures);
        }
        ExprKind::If { cond, then_block, else_branch } => {
            extract_old_in_expr(cond, captures);
            extract_old_in_block(then_block, captures);
            if let Some(eb) = else_branch {
                extract_old_in_expr(eb, captures);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            extract_old_in_expr(scrutinee, captures);
            for arm in arms {
                if let Some(g) = &mut arm.guard {
                    extract_old_in_expr(g, captures);
                }
                extract_old_in_expr(&mut arm.body, captures);
            }
        }
        ExprKind::Unary { operand, .. }
        | ExprKind::Ref { operand, .. }
        | ExprKind::Cast { expr: operand, .. }
        | ExprKind::Try(operand)
        | ExprKind::Move(operand)
        | ExprKind::Await { base: operand, .. }
        | ExprKind::FieldAccess { base: operand, .. } => {
            extract_old_in_expr(operand, captures);
        }
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Index { base: lhs, index: rhs } => {
            extract_old_in_expr(lhs, captures);
            extract_old_in_expr(rhs, captures);
        }
        ExprKind::Call { callee, args, .. } => {
            extract_old_in_expr(callee, captures);
            for a in args {
                extract_old_in_expr(a, captures);
            }
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            extract_old_in_expr(receiver, captures);
            for a in args {
                extract_old_in_expr(a, captures);
            }
        }
        ExprKind::ArrayLit { elems } | ExprKind::Tuple { elems } => {
            for e in elems {
                extract_old_in_expr(e, captures);
            }
        }
        _ => {}
    }
}

/// Desugars Rattle-inspired `requires { ... }` / `ensures { ... }` contracts
/// directly into checked preconditions and postconditions on the function body.
fn wrap_body_with_contracts(
    fn_name: &str,
    mut body: Block,
    requires: Vec<Block>,
    mut ensures: Vec<Block>,
    has_ret: bool,
) -> Block {
    let mut old_captures = Vec::new();
    for b in &mut ensures {
        extract_old_in_block(b, &mut old_captures);
    }
    if !ensures.is_empty() {
        let tail_is_return = matches!(
            body.tail.as_deref().map(|e| &e.kind),
            Some(ExprKind::Return(_))
        );
        rewrite_returns_in_block(&mut body, fn_name, &ensures);
        if !tail_is_return {
            if let Some(tail) = body.tail.take() {
                body.tail = Some(Box::new(wrap_expr_with_ensures(*tail, fn_name, &ensures, false)));
            } else if !has_ret {
                body.stmts.extend(ensures_check_stmts(fn_name, &ensures));
            }
        }
    }
    if !requires.is_empty() || !old_captures.is_empty() {
        let mut prefix: Vec<Stmt> = requires
            .into_iter()
            .map(|b| contract_check_stmt(b, format!("contract violation: requires failed in `{fn_name}`")))
            .collect();
        prefix.extend(old_captures);
        prefix.extend(body.stmts);
        body.stmts = prefix;
    }
    body
}
