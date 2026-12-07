//! Expressions, by precedence.

use super::{PResult, Parser, Restriction};
use crate::ast::*;
use crate::token::TokenKind;
use burdin_diag::{Code, Span};

impl Parser<'_> {
    pub fn expr(&mut self) -> PResult<Expr> {
        self.expr_r(Restriction::None)
    }

    pub(super) fn expr_r(&mut self, r: Restriction) -> PResult<Expr> {
        let lhs = self.orelse(r)?;
        if self.at(&TokenKind::Eq) && !self.nl() {
            self.bump();
            let rhs = self.expr_r(r)?;
            let span = lhs.span.to(rhs.span);
            return Ok(Expr { kind: ExprKind::Assign(Box::new(lhs), Box::new(rhs)), span });
        }
        if let Some(op) = self.compound_op()
            && !self.nl()
        {
            self.bump();
            let rhs = self.expr_r(r)?;
            let span = lhs.span.to(rhs.span);
            return Ok(Expr { kind: ExprKind::CompoundAssign(op, Box::new(lhs), Box::new(rhs)), span });
        }
        Ok(lhs)
    }

    /// The binary operator of the compound assignment token at the current position, if there is one
    /// (`spec/compound-assignment.md`, CA1).
    fn compound_op(&self) -> Option<BinOp> {
        use TokenKind as T;
        Some(match self.kind() {
            T::PlusEq => BinOp::Add,
            T::MinusEq => BinOp::Sub,
            T::StarEq => BinOp::Mul,
            T::SlashEq => BinOp::Div,
            T::PercentEq => BinOp::Rem,
            T::AmpEq => BinOp::BitAnd,
            T::PipeEq => BinOp::BitOr,
            T::CaretEq => BinOp::BitXor,
            T::ShlEq => BinOp::Shl,
            T::ShrEq => BinOp::Shr,
            _ => return None,
        })
    }

    pub(super) fn orelse(&mut self, r: Restriction) -> PResult<Expr> {
        let mut lhs = self.range(r)?;
        while self.at(&TokenKind::Orelse) {
            self.bump();
            let rhs = self.range(r)?;
            let span = lhs.span.to(rhs.span);
            lhs = Expr { kind: ExprKind::OrElse(Box::new(lhs), Box::new(rhs)), span };
        }
        Ok(lhs)
    }

    pub(super) fn range(&mut self, r: Restriction) -> PResult<Expr> {
        let lo = self.binary(LEVEL_OR, r)?;
        let inclusive = match self.kind() {
            TokenKind::DotDot => false,
            TokenKind::DotDotEq => true,
            _ => return Ok(lo),
        };
        if self.nl() {
            return Ok(lo);
        }
        self.bump();
        let hi = self.binary(LEVEL_OR, r)?;
        let span = lo.span.to(hi.span);
        if matches!(self.kind(), TokenKind::DotDot | TokenKind::DotDotEq) && !self.nl() {
            return Err(self.error_here("range operators cannot be chained".into()));
        }
        Ok(Expr { kind: ExprKind::Range { lo: Box::new(lo), hi: Box::new(hi), inclusive }, span })
    }

    /// The binary operator at the current position and its level, if it continues the expression.
    pub(super) fn binop(&self) -> Option<(BinOp, u8)> {
        use TokenKind as T;
        let (op, level) = match self.kind() {
            T::OrOr => (BinOp::Or, LEVEL_OR),
            T::AndAnd => (BinOp::And, 5),
            T::EqEq => (BinOp::Eq, LEVEL_CMP),
            T::NotEq => (BinOp::Ne, LEVEL_CMP),
            T::Lt => (BinOp::Lt, LEVEL_CMP),
            T::Gt => (BinOp::Gt, LEVEL_CMP),
            T::Le => (BinOp::Le, LEVEL_CMP),
            T::Ge => (BinOp::Ge, LEVEL_CMP),
            T::Pipe => (BinOp::BitOr, 7),
            T::Caret => (BinOp::BitXor, 8),
            T::Amp => (BinOp::BitAnd, 9),
            T::Shl => (BinOp::Shl, 10),
            T::Shr => (BinOp::Shr, 10),
            T::Plus => (BinOp::Add, 11),
            T::Minus => (BinOp::Sub, 11),
            T::Star => (BinOp::Mul, 12),
            T::Slash => (BinOp::Div, 12),
            T::Percent => (BinOp::Rem, 12),
            _ => return None,
        };
        // Only `&&` and `||` may start a continuation line.
        if self.nl() && !matches!(op, BinOp::And | BinOp::Or) {
            return None;
        }
        Some((op, level))
    }

    pub(super) fn binary(&mut self, min: u8, r: Restriction) -> PResult<Expr> {
        let mut lhs = self.cast(r)?;
        while let Some((op, level)) = self.binop() {
            if level < min {
                break;
            }
            self.bump();
            let rhs = self.binary(level + 1, r)?;
            let span = lhs.span.to(rhs.span);
            lhs = Expr { kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span };
            if level == LEVEL_CMP && matches!(self.binop(), Some((_, LEVEL_CMP))) {
                return Err(self.error_here("comparison operators cannot be chained; use `&&`".into()));
            }
        }
        Ok(lhs)
    }

    pub(super) fn cast(&mut self, r: Restriction) -> PResult<Expr> {
        let mut e = self.unary(r)?;
        while self.at(&TokenKind::As) {
            self.bump();
            let ty = self.ty()?;
            let span = e.span.to(ty.span);
            e = Expr { kind: ExprKind::Cast(Box::new(e), ty), span };
        }
        Ok(e)
    }

    pub(super) fn unary(&mut self, r: Restriction) -> PResult<Expr> {
        let start = self.span();
        let op = match self.kind() {
            TokenKind::Minus => UnOp::Neg,
            TokenKind::Bang => UnOp::Not,
            TokenKind::Star => UnOp::Deref,
            TokenKind::Amp => UnOp::Ref,
            TokenKind::AndAnd => {
                return Err(
                    self.error_here("`&&` is not a prefix operator; write `& &` for a reference to a reference".into())
                );
            }
            _ => return self.postfix(r),
        };
        self.bump();
        let op = if op == UnOp::Ref && self.eat(&TokenKind::Mut) { UnOp::RefMut } else { op };
        let operand = self.unary(r)?;
        let span = start.to(operand.span);
        Ok(Expr { kind: ExprKind::Unary(op, Box::new(operand)), span })
    }

    pub(super) fn postfix(&mut self, r: Restriction) -> PResult<Expr> {
        let mut e = self.primary(r)?;
        loop {
            match self.kind().clone() {
                TokenKind::Question => {
                    let span = e.span.to(self.bump().span);
                    e = Expr { kind: ExprKind::Try(Box::new(e)), span };
                }
                // A `.Variant ... =>` on a new line is the next match arm, not a member access (TT13).
                TokenKind::Dot if self.nl() && self.dot_starts_arm() => break,
                TokenKind::Dot => {
                    self.bump();
                    match self.kind().clone() {
                        TokenKind::Ident(name) => {
                            let t = self.bump();
                            let span = e.span.to(t.span);
                            let member = name.clone();
                            e = Expr { kind: ExprKind::Field(Box::new(e), Ident { name, span: t.span }), span };
                            // `x.downcast<Circle>()`: type arguments on a member name (spec/existentials.md, AN6).
                            if self.at(&TokenKind::Lt) && self.member_type_args_ahead(&member) {
                                let args = self.expr_generic_args()?;
                                let span = e.span.to(self.prev_span());
                                e = Expr { kind: ExprKind::TypeArgs(Box::new(e), args), span };
                                // `sh.Wrapper<i32> { ... }`: the arguments on a module-qualified type head a literal.
                                if self.at_struct_literal(r)
                                    && let Some((path, type_args)) = struct_head(&e)
                                {
                                    let start = e.span;
                                    e = self.struct_literal(path, type_args, start)?;
                                }
                            } else if self.at_struct_literal(r)
                                && let Some((path, type_args)) = struct_head(&e)
                            {
                                let start = e.span;
                                e = self.struct_literal(path, type_args, start)?;
                            }
                        }
                        TokenKind::Int(n) => {
                            let t = self.bump();
                            let span = e.span.to(t.span);
                            let index = u32::try_from(n).unwrap_or(u32::MAX);
                            e = Expr { kind: ExprKind::TupleField(Box::new(e), index, t.span), span };
                        }
                        // `x.{field.name}`: a field chosen at compile time (`spec/reflection.md`, RFL5).
                        TokenKind::LBrace => {
                            self.open(&TokenKind::LBrace, false)?;
                            let name = self.expr()?;
                            let close = self.close(&TokenKind::RBrace)?;
                            let span = e.span.to(close.span);
                            // `Type.{v.name} { ... }`: a literal of the variant chosen at compile time (RFL13).
                            if self.at_struct_literal(r) && struct_head(&e).is_some() {
                                let (fields, _, end) = self.struct_body()?;
                                let span = e.span.to(end);
                                e = Expr {
                                    kind: ExprKind::ReflectLit { ty: Box::new(e), name: Box::new(name), fields },
                                    span,
                                };
                                continue;
                            }
                            e = Expr { kind: ExprKind::DynField(Box::new(e), Box::new(name)), span };
                        }
                        _ => {
                            // A dangling dot (`p.`) keeps its receiver when the statement ends here anyway, so a
                            // tool still sees `p` typed; anything else drops the statement as before.
                            let reported = self.unexpected("a field name");
                            if self.ends_statement() {
                                break;
                            }
                            return Err(reported);
                        }
                    }
                }
                TokenKind::LParen if !self.nl() => {
                    if matches!(&e.kind, ExprKind::Name { name, args } if name.name == "assert_matches" && args.is_empty())
                    {
                        self.open(&TokenKind::LParen, false)?;
                        let value = self.expr()?;
                        self.expect(&TokenKind::Comma)?;
                        let pattern = self.pattern()?;
                        let guard = if self.eat(&TokenKind::If) { Some(Box::new(self.expr()?)) } else { None };
                        self.eat(&TokenKind::Comma);
                        let close = self.close(&TokenKind::RParen)?;
                        let span = e.span.to(close.span);
                        e = Expr { kind: ExprKind::AssertMatches { value: Box::new(value), pattern, guard }, span };
                        continue;
                    }
                    self.open(&TokenKind::LParen, false)?;
                    let mut args = Vec::new();
                    // Set when the list stops at the end of a statement: the call is kept with the arguments read.
                    let mut unclosed = false;
                    while !self.at(&TokenKind::RParen) {
                        if self.starts_statement_only() && self.ends_line_inside_call() {
                            unclosed = true;
                            self.unexpected("an argument or `)`");
                            break;
                        }
                        let mut_span = self.at(&TokenKind::Mut).then(|| self.bump().span);
                        // `name: value` names the parameter this argument fills (spec/arguments.md, AG4).
                        // Inside an argument list, an identifier followed by `:` cannot start any other
                        // expression, so the look-ahead is unambiguous.
                        let name = match self.kind().clone() {
                            TokenKind::Ident(name) if self.nth_kind(1) == &TokenKind::Colon => {
                                let t = self.bump();
                                self.bump(); // `:`
                                Some(Ident { name, span: t.span })
                            }
                            _ => None,
                        };
                        let expr = self.expr()?;
                        args.push(Arg { name, mut_marker: mut_span.is_some(), synthetic: false, mut_span, expr });
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    // An unfinished call that ends its statement is kept with the arguments read (`foo(a,` and a line
                    // break), so the callee still resolves and its signature is known.
                    if !unclosed
                        && !self.at(&TokenKind::RParen)
                        && self.starts_statement_only()
                        && self.ends_line_inside_call()
                    {
                        unclosed = true;
                        self.unexpected("`)`");
                    }
                    let span = if unclosed {
                        self.nl_stack.pop();
                        e.span.to(self.prev_span())
                    } else {
                        e.span.to(self.close(&TokenKind::RParen)?.span)
                    };
                    e = Expr { kind: ExprKind::Call(Box::new(e), args), span };
                }
                TokenKind::LBracket if !self.nl() => {
                    self.open(&TokenKind::LBracket, false)?;
                    let index = self.expr()?;
                    let close = self.close(&TokenKind::RBracket)?;
                    let span = e.span.to(close.span);
                    e = Expr { kind: ExprKind::Index(Box::new(e), Box::new(index)), span };
                }
                _ => break,
            }
        }
        Ok(e)
    }

    /// Whether an unfinished argument list stops here: at the first token of a later line that is not a `}`. A `}`
    /// ends the call's block, and that recovery (the call is dropped, the block survives) is the older, simpler one.
    fn ends_line_inside_call(&self) -> bool {
        self.tok().nl_before && !self.at(&TokenKind::RBrace)
    }

    /// Whether the current `<` (right after a member name) starts a type-argument list rather than a comparison
    /// (`crate::lookahead::member_type_args_ahead`).
    fn member_type_args_ahead(&self, member: &str) -> bool {
        crate::lookahead::member_type_args_ahead(&self.toks, self.pos, member)
    }

    pub(super) fn can_start_expr(kind: &TokenKind) -> bool {
        crate::lookahead::can_start_expr(kind)
    }

    /// `|a, b| body`, `|(a, b)| body`, `|| body`, or `|a: i32|: bool body`. The body is one expression, so a block
    /// after the closing `|` is the body.
    pub(super) fn closure_expr(&mut self) -> PResult<Expr> {
        let start = self.span();
        let mut params = Vec::new();
        if !self.eat(&TokenKind::OrOr) {
            self.open(&TokenKind::Pipe, false)?;
            while !self.at(&TokenKind::Pipe) {
                if self.at_eof() {
                    return Err(self.unexpected("`|`"));
                }
                let pattern = self.closure_param_pattern()?;
                let ty = if self.eat(&TokenKind::Colon) { Some(self.ty()?) } else { None };
                params.push(ClosureParam { pattern, ty });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.close(&TokenKind::Pipe)?;
        }
        let ret = if self.eat(&TokenKind::Colon) { Some(self.ty()?) } else { None };
        let body = self.expr()?;
        let span = start.to(body.span);
        Ok(Expr { kind: ExprKind::Closure { params, ret, body: Box::new(body) }, span })
    }

    /// A closure parameter pattern: an identifier, `_`, `mut ident`, or a (possibly nested) tuple pattern.
    fn closure_param_pattern(&mut self) -> PResult<Pattern> {
        let start = self.span();
        match self.kind() {
            TokenKind::Underscore => {
                self.bump();
                Ok(Pattern { kind: PatternKind::Wild, span: start })
            }
            TokenKind::Mut => {
                self.bump();
                let name = self.ident("a closure parameter")?;
                let span = start.to(name.span);
                Ok(Pattern { kind: PatternKind::Binding { name, mutable: true }, span })
            }
            TokenKind::LParen => {
                self.open(&TokenKind::LParen, false)?;
                let mut elems = Vec::new();
                let mut trailing_comma = false;
                let mut rest_seen: Option<Span> = None;
                while !self.at(&TokenKind::RParen) {
                    if self.at(&TokenKind::DotDot) {
                        let rest_span = self.span();
                        self.bump();
                        if let Some(prev) = rest_seen {
                            self.diags
                                .error(Code::REST_REPEATED, rest_span, "a pattern may have only one `..`")
                                .note(prev, "first `..` was here");
                        } else {
                            rest_seen = Some(rest_span);
                        }
                        elems.push(Pattern { kind: PatternKind::Rest(None), span: rest_span });
                    } else {
                        elems.push(self.closure_param_pattern()?);
                    }
                    trailing_comma = self.eat(&TokenKind::Comma);
                    if !trailing_comma {
                        break;
                    }
                }
                self.close(&TokenKind::RParen)?;
                let span = start.to(self.prev_span());
                if elems.len() == 1 && !trailing_comma && !matches!(elems[0].kind, PatternKind::Rest(_)) {
                    return Ok(elems.pop().expect("one element"));
                }
                Ok(Pattern { kind: PatternKind::Tuple(elems), span })
            }
            _ => {
                let name = self.ident("a closure parameter")?;
                let span = name.span;
                Ok(Pattern { kind: PatternKind::Binding { name, mutable: false }, span })
            }
        }
    }

    pub(super) fn primary(&mut self, r: Restriction) -> PResult<Expr> {
        let start = self.span();
        let lit = |kind| Ok(Expr { kind, span: start });
        match self.kind().clone() {
            TokenKind::Int(v) => {
                self.bump();
                lit(ExprKind::Int(v))
            }
            TokenKind::Float(text) => {
                self.bump();
                lit(ExprKind::Float(text))
            }
            TokenKind::Char(c) => {
                self.bump();
                lit(ExprKind::Char(c))
            }
            TokenKind::Str(s) => {
                self.bump();
                lit(ExprKind::Str(s))
            }
            TokenKind::Interp(pieces) => {
                self.bump();
                let parts = self.interp_parts(pieces);
                lit(ExprKind::Interp(parts))
            }
            // `@"text"`: an inline snapshot (`spec/test-runner.md`, "Snapshot tests"). Its text is compared as it
            // is, so it cannot hold placeholders; `@r#"..."#` writes braces and quotes.
            TokenKind::At => match self.nth_kind(1).clone() {
                TokenKind::Str(text) => {
                    self.bump();
                    let close = self.bump();
                    Ok(Expr { kind: ExprKind::InlineSnapshot(text), span: start.to(close.span) })
                }
                TokenKind::Interp(_) => Err(self.error_at(
                    self.toks[self.pos + 1].span,
                    "an inline snapshot cannot hold placeholders; write it as a raw string, `@r#\"...\"#`".into(),
                )),
                _ => Err(self.unexpected("an expression")),
            },
            TokenKind::True => {
                self.bump();
                lit(ExprKind::Bool(true))
            }
            TokenKind::False => {
                self.bump();
                lit(ExprKind::Bool(false))
            }
            TokenKind::SelfValue => {
                self.bump();
                lit(ExprKind::SelfValue)
            }
            // `Self` in expression position: the enclosing impl's type, as the left side of `Self.new()`,
            // `Self.Variant`, or `Self { ... }`.
            TokenKind::SelfType => {
                self.bump();
                let name = Ident { name: "Self".to_string(), span: start };
                if self.at_struct_literal(r) {
                    return self.struct_literal(vec![name], None, start);
                }
                Ok(Expr { kind: ExprKind::Name { name, args: Vec::new() }, span: start })
            }
            TokenKind::Ident(_) if self.at_select(r) => self.select_expr(),
            TokenKind::Ident(_) => {
                let generic = self.generic_args_ahead();
                let name = self.ident("an expression")?;
                let args = if generic { self.expr_generic_args()? } else { Vec::new() };
                if self.at_struct_literal(r) {
                    let type_args = (!args.is_empty()).then_some((0, args));
                    return self.struct_literal(vec![name], type_args, start);
                }
                let span = if args.is_empty() { name.span } else { start.to(self.prev_span()) };
                Ok(Expr { span, kind: ExprKind::Name { name, args } })
            }
            TokenKind::LParen => {
                self.open(&TokenKind::LParen, false)?;
                if self.at(&TokenKind::RParen) {
                    let close = self.close(&TokenKind::RParen)?;
                    return Ok(Expr { kind: ExprKind::Unit, span: start.to(close.span) });
                }
                let first = self.expr()?;
                if !self.at(&TokenKind::Comma) {
                    let close = self.close(&TokenKind::RParen)?;
                    return Ok(Expr { kind: first.kind, span: start.to(close.span) });
                }
                let mut elems = vec![first];
                while self.eat(&TokenKind::Comma) {
                    if self.at(&TokenKind::RParen) {
                        break;
                    }
                    elems.push(self.expr()?);
                }
                let close = self.close(&TokenKind::RParen)?;
                Ok(Expr { kind: ExprKind::Tuple(elems), span: start.to(close.span) })
            }
            TokenKind::LBracket => {
                self.open(&TokenKind::LBracket, false)?;
                let mut elems = Vec::new();
                if !self.at(&TokenKind::RBracket) {
                    let first = self.expr()?;
                    if self.eat(&TokenKind::Semi) {
                        let count = self.expr()?;
                        let close = self.close(&TokenKind::RBracket)?;
                        let kind = ExprKind::ArrayRepeat(Box::new(first), Box::new(count));
                        return Ok(Expr { kind, span: start.to(close.span) });
                    }
                    elems.push(first);
                    while self.eat(&TokenKind::Comma) {
                        if self.at(&TokenKind::RBracket) {
                            break;
                        }
                        elems.push(self.expr()?);
                    }
                }
                let close = self.close(&TokenKind::RBracket)?;
                Ok(Expr { kind: ExprKind::Array(elems), span: start.to(close.span) })
            }
            TokenKind::LBrace => {
                let b = self.block()?;
                Ok(Expr { span: b.span, kind: ExprKind::Block(b) })
            }
            TokenKind::Unsafe => {
                self.bump();
                let b = self.block()?;
                Ok(Expr { span: start.to(b.span), kind: ExprKind::UnsafeBlock(b) })
            }
            TokenKind::If => self.if_expr(),
            TokenKind::While => {
                self.bump();
                let let_pattern = if self.eat(&TokenKind::Let) {
                    let pattern = self.pattern()?;
                    self.expect(&TokenKind::Eq)?;
                    Some(pattern)
                } else {
                    None
                };
                let cond = self.expr_r(Restriction::NoStructLiteral)?;
                let body = self.block()?;
                let span = start.to(body.span);
                let kind = match let_pattern {
                    Some(pattern) => ExprKind::WhileLet { pattern, scrutinee: Box::new(cond), body },
                    None => ExprKind::While { cond: Box::new(cond), body },
                };
                Ok(Expr { span, kind })
            }
            TokenKind::Loop => {
                self.bump();
                let body = self.block()?;
                Ok(Expr { span: start.to(body.span), kind: ExprKind::Loop(body) })
            }
            TokenKind::For => {
                self.bump();
                let pattern = self.pattern()?;
                self.expect(&TokenKind::In)?;
                // `for x in mut xs` borrows the collection exclusively and yields writable elements.
                let mutable = self.eat(&TokenKind::Mut);
                let iter = self.expr_r(Restriction::NoStructLiteral)?;
                let body = self.block()?;
                Ok(Expr {
                    span: start.to(body.span),
                    kind: ExprKind::For { pattern, iter: Box::new(iter), mutable, body },
                })
            }
            TokenKind::Return => {
                self.bump();
                let value =
                    if !self.nl() && Self::can_start_expr(self.kind()) { Some(Box::new(self.expr()?)) } else { None };
                let span = start.to(self.prev_span());
                Ok(Expr { kind: ExprKind::Return(value), span })
            }
            TokenKind::Break => {
                self.bump();
                let label = self.break_label();
                // Like `return`, a value only if one starts on the same line (rule 5).
                let value =
                    if !self.nl() && Self::can_start_expr(self.kind()) { Some(Box::new(self.expr()?)) } else { None };
                Ok(Expr { kind: ExprKind::Break { label, value }, span: start.to(self.prev_span()) })
            }
            TokenKind::Continue => {
                self.bump();
                let label = self.break_label();
                Ok(Expr { kind: ExprKind::Continue(label), span: start.to(self.prev_span()) })
            }
            TokenKind::Label(name) => {
                self.bump();
                let label = Ident { name, span: start };
                self.expect(&TokenKind::Colon)?;
                let body = self.primary(r)?;
                if matches!(
                    body.kind,
                    ExprKind::While { .. } | ExprKind::WhileLet { .. } | ExprKind::Loop(_) | ExprKind::For { .. }
                ) {
                    Ok(Expr { span: start.to(body.span), kind: ExprKind::Labeled { label, body: Box::new(body) } })
                } else {
                    // The label is dropped and the expression parsed on, so the rest of the file is still checked.
                    self.error_at(body.span, "a loop label must name a `while`, `loop`, or `for` loop".into());
                    Ok(body)
                }
            }
            TokenKind::Match => self.match_expr(),
            TokenKind::Pipe | TokenKind::OrOr => self.closure_expr(),
            // `.name` and `.{ fields }`: a value whose type is the expected type (spec/target-typing.md).
            TokenKind::Dot => self.target_expr(r),
            TokenKind::Reserved(_) => {
                self.ident("an expression")?;
                unreachable!()
            }
            _ => Err(self.unexpected("an expression")),
        }
    }

    /// The label after `break` or `continue`, if one is written on the same line (`break 'outer`).
    fn break_label(&mut self) -> Option<Ident> {
        if self.nl() {
            return None;
        }
        let TokenKind::Label(name) = self.kind().clone() else { return None };
        let span = self.bump().span;
        Some(Ident { name, span })
    }

    /// `for f in Type.fields { .{f.name}: value }` inside a struct literal (`spec/reflection.md`, RFL14).
    fn each_field(&mut self) -> PResult<FieldInit> {
        let start = self.expect(&TokenKind::For)?.span;
        let var = self.ident("a loop variable")?;
        self.expect(&TokenKind::In)?;
        let iter = self.expr_r(Restriction::NoStructLiteral)?;
        self.open(&TokenKind::LBrace, true)?;
        self.expect(&TokenKind::Dot)?;
        self.open(&TokenKind::LBrace, false)?;
        let name = self.expr()?;
        self.close(&TokenKind::RBrace)?;
        self.expect(&TokenKind::Colon)?;
        let value = self.expr()?;
        self.eat(&TokenKind::Comma);
        let close = self.close(&TokenKind::RBrace)?;
        let span = start.to(close.span);
        Ok(FieldInit { name: var, value: Some(value), each: Some(Box::new(EachField { iter, name, span })) })
    }

    pub(super) fn at_struct_literal(&self, r: Restriction) -> bool {
        self.at(&TokenKind::LBrace) && !self.nl() && r == Restriction::None && looks_like_struct_literal(self)
    }

    /// A struct literal after its head: `Wrapper { ... }`, `Shape.Rect { ... }`, `Shape<i32>.Rect { ... }`, or
    /// `sh.Shape<i32>.Rect { ... }`. The type arguments are the segment they follow (`type_args`, `None` when none;
    /// `spec/arguments.md`, SL1).
    pub(super) fn struct_literal(
        &mut self,
        path: Vec<Ident>,
        type_args: Option<(usize, Vec<Type>)>,
        start: Span,
    ) -> PResult<Expr> {
        let (fields, base, close) = self.struct_body()?;
        Ok(Expr { kind: ExprKind::StructLit(path, type_args, fields, base), span: start.to(close) })
    }

    /// The `{ field: value, ..base }` of a struct literal, its base if any, and the span of its closing brace.
    /// `..base` takes the last item (`spec/struct-update.md`, SU1): a second base is E0013, and a field or a separator
    /// after the base is E0014. Both are reported and the literal still parses, so the rest of the file is checked.
    fn struct_body(&mut self) -> PResult<(Vec<FieldInit>, Option<Box<Expr>>, Span)> {
        self.open(&TokenKind::LBrace, true)?;
        let mut fields = Vec::new();
        let mut base: Option<Box<Expr>> = None;
        let mut base_span: Option<Span> = None;
        if !self.at(&TokenKind::RBrace) {
            loop {
                if self.at(&TokenKind::DotDot) {
                    let dots = self.span();
                    self.bump();
                    let value = self.expr()?;
                    if let Some(first) = base_span {
                        let d =
                            self.diags.error(Code::BASE_REPEATED, dots, "a struct literal may have only one `..base`");
                        d.label(dots, "second `..base` here");
                        d.label(first, "first `..base` here");
                    } else {
                        base_span = Some(dots);
                        base = Some(Box::new(value));
                    }
                } else if self.at(&TokenKind::For) {
                    fields.push(self.each_field()?);
                } else {
                    let name = self.ident("a field name")?;
                    let value = if self.eat(&TokenKind::Colon) { Some(self.expr()?) } else { None };
                    if let Some(first) = base_span {
                        let d = self.diags.error(
                            Code::BASE_POSITION,
                            name.span,
                            "`..base` must be the last item of a struct literal",
                        );
                        d.label(name.span, "field after `..base`");
                        d.label(first, "`..base` appears here");
                    }
                    fields.push(FieldInit { name, value, each: None });
                }
                if let Some(first) = base_span
                    && self.at(&TokenKind::Comma)
                    && *self.nth_kind(1) == TokenKind::RBrace
                {
                    let comma = self.span();
                    let d = self.diags.error(Code::BASE_POSITION, comma, "no separator may follow `..base`");
                    d.label(comma, "trailing comma after `..base`");
                    d.label(first, "`..base` appears here");
                }
                if !self.brace_list_sep("field")? {
                    break;
                }
            }
        }
        let close = self.close(&TokenKind::RBrace)?;
        Ok((fields, base, close.span))
    }

    /// Whether the `.` at the current position, which starts a line, begins a match arm's pattern: a `=>` follows
    /// on the same line outside any bracket. A member access never contains one.
    fn dot_starts_arm(&self) -> bool {
        let mut depth = 0usize;
        for (i, t) in self.toks[self.pos..].iter().enumerate() {
            if i > 0 && t.nl_before && depth == 0 {
                return false;
            }
            match t.kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    if depth == 0 {
                        return false;
                    }
                    depth -= 1;
                }
                TokenKind::FatArrow if depth == 0 => return true,
                TokenKind::Eof => return false,
                _ => {}
            }
        }
        false
    }

    /// `.name` or `.{ fields }` at the start of an expression (spec/target-typing.md, TT1). A `.` anywhere else is
    /// member access, which the postfix loop reads; here nothing before the dot is an expression.
    fn target_expr(&mut self, r: Restriction) -> PResult<Expr> {
        let start = self.expect(&TokenKind::Dot)?.span;
        if self.at(&TokenKind::LBrace) {
            let (fields, base, close) = self.struct_body()?;
            return Ok(Expr { kind: ExprKind::TargetStruct(fields, base), span: start.to(close) });
        }
        match self.kind().clone() {
            TokenKind::Ident(name) => {
                let t = self.bump();
                let name = Ident { name, span: t.span };
                // `.Variant { fields }`: the struct literal of an inferred variant, a path with an empty first
                // segment (spec/target-typing.md, TT13).
                if self.at_struct_literal(r) {
                    return self.struct_literal(vec![Ident::inferred(start), name], None, start);
                }
                Ok(Expr { kind: ExprKind::Target(name), span: start.to(t.span) })
            }
            _ => Err(self.unexpected("a name or `{` after `.`")),
        }
    }

    pub(super) fn match_expr(&mut self) -> PResult<Expr> {
        let start = self.expect(&TokenKind::Match)?.span;
        let scrutinee = self.expr_r(Restriction::NoStructLiteral)?;
        self.open(&TokenKind::LBrace, true)?;
        let mut arms = Vec::new();
        while !self.at(&TokenKind::RBrace) {
            if self.at_eof() {
                return Err(self.unexpected("`}`"));
            }
            let arm_start = self.span();
            let pattern = if self.eat(&TokenKind::Else) { None } else { Some(self.arm_pattern()?) };
            let guard = if pattern.is_some() && self.eat(&TokenKind::If) { Some(self.expr()?) } else { None };
            self.expect(&TokenKind::FatArrow)?;
            let body = self.expr()?;
            let span = arm_start.to(body.span);
            let block_body = body.is_block_like();
            arms.push(MatchArm { pattern, guard, body, span });
            // Arms are separated by `,` or a line break; none is needed after a block body.
            if !(self.eat(&TokenKind::Comma) || self.at(&TokenKind::RBrace) || self.tok().nl_before || block_body) {
                return Err(self.unexpected("`,`, a line break, or `}` after the match arm"));
            }
        }
        let close = self.close(&TokenKind::RBrace)?;
        Ok(Expr { kind: ExprKind::Match(Box::new(scrutinee), arms), span: start.to(close.span) })
    }

    pub(super) fn if_expr(&mut self) -> PResult<Expr> {
        let start = self.expect(&TokenKind::If)?.span;
        let let_pattern = if self.eat(&TokenKind::Let) {
            let pattern = self.pattern()?;
            self.expect(&TokenKind::Eq)?;
            Some(pattern)
        } else {
            None
        };
        let cond = self.expr_r(Restriction::NoStructLiteral)?;
        let then_block = self.block()?;
        let mut span = start.to(then_block.span);
        let else_expr = if self.at(&TokenKind::Else) {
            self.bump();
            let e = if self.at(&TokenKind::If) {
                self.if_expr()?
            } else {
                let b = self.block()?;
                Expr { span: b.span, kind: ExprKind::Block(b) }
            };
            span = span.to(e.span);
            Some(Box::new(e))
        } else {
            None
        };
        let kind = match let_pattern {
            Some(pattern) => ExprKind::IfLet { pattern, scrutinee: Box::new(cond), then_block, else_expr },
            None => ExprKind::If { cond: Box::new(cond), then_block, else_expr },
        };
        Ok(Expr { kind, span })
    }
}

const LEVEL_OR: u8 = 4;
const LEVEL_CMP: u8 = 6;

/// A struct literal's path and the arguments on one of its segments (`StructLit`'s `type_args`).
type StructHead = (Vec<Ident>, Option<(usize, Vec<Type>)>);

/// The identifiers of a path expression such as `Shape.Rect`, and the generic arguments written on one of its
/// segments, or `None` if `e` is not a plain path. Arguments stand on a segment that a `.` or the end of the path
/// follows: `Shape<i32>.Rect` has them on `Shape`, and `sh.Shape<i32>.Rect` on `Shape` too. At most one segment
/// carries arguments.
fn struct_head(e: &Expr) -> Option<StructHead> {
    match &e.kind {
        ExprKind::Name { name, args } => {
            let type_args = (!args.is_empty()).then_some((0, args.clone()));
            Some((vec![name.clone()], type_args))
        }
        ExprKind::Field(base, id) => {
            let (mut path, type_args) = struct_head(base)?;
            path.push(id.clone());
            Some((path, type_args))
        }
        // `sh.Shape<i32>`: the arguments belong to the segment just before them.
        ExprKind::TypeArgs(base, args) => {
            let (path, none) = struct_head(base)?;
            if none.is_some() {
                return None;
            }
            let index = path.len() - 1;
            Some((path, Some((index, args.clone()))))
        }
        _ => None,
    }
}

/// `Name {` starts a struct literal (`crate::lookahead::looks_like_struct_literal`).
fn looks_like_struct_literal(p: &Parser<'_>) -> bool {
    crate::lookahead::looks_like_struct_literal(&p.toks, p.pos)
}
