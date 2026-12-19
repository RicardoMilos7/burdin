//! Items: functions, structs, enums, interfaces, impl blocks, and the rest of a file (spec/grammar.md, section 3).

use crate::cursor::{D, Fmt, R};
use crate::doc::{Doc, concat, group, space};
use crate::layout::{Delimited, Elem, Member};
use crate::trivia::Comment;
use crate::uses::UseEntry;
use carrot_syntax::lookahead;
use carrot_syntax::token::TokenKind;

/// One top-level item, `use` declaration, or test with the source range it came from.
pub struct Unit {
    /// The byte range of the item and its comments in the source.
    #[allow(dead_code)]
    pub start: usize,
    #[allow(dead_code)]
    pub end: usize,
    pub doc: D,
    /// The source had a blank line before it.
    pub blank_before: bool,
    /// Set for a `use` declaration.
    pub use_entry: Option<UseEntry>,
}

impl Fmt<'_> {
    /// DC3 headers belong to the module, not to whichever import happened to be first (#1566).
    /// Give the header its own unit before FM9 sorts or merges declarations. Range formatting
    /// does not reorder imports, and an explicitly skipped or disabled unit stays verbatim.
    fn module_header(&mut self, units: &mut Vec<Unit>) {
        if self.range.is_some()
            || !self.at_use()
            || self.tok().lead.is_empty()
            || self.lead_turns_off()
            || self.lead_has_skip()
        {
            return;
        }
        let Some(header) = carrot_syntax::docs::module_docs(carrot_diag::FileId(0), self.src) else {
            return;
        };
        let start = header.span.lo as usize;
        let end = header.span.hi as usize;
        let first = &mut self.toks[self.pos];
        let count = first.lead.partition_point(|comment| comment.lo < end);
        let lines = first.lead.drain(..count).map(|comment| comment.text).collect::<Vec<_>>();
        first.start = first.lead.first().map_or(first.lo, |comment| comment.lo);
        self.comments += count;
        let doc = Doc::Verbatim(lines.join("\n"));
        units.push(Unit { start, end, doc, blank_before: false, use_entry: None });
    }

    /// Reads the whole file: its units and the comments after the last token.
    pub fn file(&mut self) -> R<(Vec<Unit>, Vec<Comment>)> {
        let mut units = Vec::new();
        self.module_header(&mut units);
        while !self.at_eof() {
            self.nl_stack.clear();
            self.stmt_start = usize::MAX;
            let start = self.tok().start;
            let blank_before = self.blank_before();
            let patches_before = self.patches.len();
            let subranged_before = self.subranged;
            if self.lead_turns_off() {
                let mut end = self.parse_unit_tokens()?;
                while !self.at_eof() {
                    if let Some(on_hi) = self.take_lead_until_on() {
                        end = on_hi;
                        break;
                    }
                    end = self.parse_unit_tokens()?;
                }
                if self.at_eof() {
                    if let Some(on_hi) = self.take_lead_until_on() {
                        end = on_hi;
                    } else if !self.tok().lead.is_empty() {
                        let eof = std::mem::take(&mut self.toks[self.pos].lead);
                        if let Some(last) = eof.last() {
                            end = last.hi;
                        }
                    }
                }
                let doc = Doc::Verbatim(self.src[start..end].to_string());
                let had_inner = self.patches.len() > patches_before || self.subranged != subranged_before;
                if !had_inner && self.overlaps_range(start, end) {
                    self.patches.push(crate::cursor::RangePatch { start, end, doc: doc.clone(), indent: 0 });
                }
                units.push(Unit { start, end, doc, blank_before, use_entry: None });
                continue;
            }
            if self.lead_has_skip() {
                let end = self.parse_unit_tokens()?;
                let doc = Doc::Verbatim(self.src[start..end].to_string());
                let had_inner = self.patches.len() > patches_before || self.subranged != subranged_before;
                if !had_inner && self.overlaps_range(start, end) {
                    self.patches.push(crate::cursor::RangePatch { start, end, doc: doc.clone(), indent: 0 });
                }
                units.push(Unit { start, end, doc, blank_before, use_entry: None });
                continue;
            }
            let (doc, use_entry) = if self.at_use() {
                let entry = self.use_entry()?;
                (Doc::Nil, Some(entry))
            } else {
                (self.item()?, None)
            };
            let end = self.toks[self.pos - 1].end;
            let had_inner = self.patches.len() > patches_before || self.subranged != subranged_before;
            if !had_inner && self.overlaps_range(start, end) {
                let patch_doc = match &use_entry {
                    Some(entry) => concat(vec![entry.lead.clone(), entry.info.doc(), entry.suffix.clone()]),
                    None => doc.clone(),
                };
                self.patches.push(crate::cursor::RangePatch { start, end, doc: patch_doc, indent: 0 });
            }
            units.push(Unit { start, end, doc, blank_before, use_entry });
        }
        let eof_comments = std::mem::take(&mut self.toks[self.pos].lead);
        Ok((units, eof_comments))
    }

    fn parse_unit_tokens(&mut self) -> R<usize> {
        self.nl_stack.clear();
        self.stmt_start = usize::MAX;
        if self.at_use() {
            let _ = self.use_entry()?;
        } else {
            let _ = self.item()?;
        }
        Ok(self.toks[self.pos - 1].end)
    }

    /// Reads a file that may contain syntax errors: each top-level item that parses cleanly (and whose range does not
    /// overlap `error_spans`) is laid out normally, while broken items are kept verbatim up to the next top-level
    /// recovery point (issue #778).
    pub fn file_partial(&mut self, error_spans: &[(usize, usize)]) -> (Vec<Unit>, Vec<Comment>) {
        let mut units = Vec::new();
        self.module_header(&mut units);
        while !self.at_eof() {
            self.nl_stack.clear();
            self.stmt_start = usize::MAX;
            let start = self.tok().start;
            let blank_before = self.blank_before();
            let saved_pos = self.pos;
            let saved_comments = self.comments;
            let saved_toks = self.toks[saved_pos..].to_vec();
            let saved_raw = self.raw[saved_pos..].to_vec();
            let parsed = if self.at_use() {
                self.use_entry().map(|entry| (Doc::Nil, Some(entry)))
            } else {
                self.item().map(|doc| (doc, None))
            };
            if let Ok((doc, use_entry)) = parsed {
                let end = self.toks[self.pos - 1].end;
                let has_err = error_spans.iter().any(|&(elo, ehi)| elo < end && ehi.max(elo + 1) > start);
                if !has_err {
                    units.push(Unit { start, end, doc, blank_before, use_entry });
                    continue;
                }
            }
            // Restore the token stream for this item and skip to the next top-level recovery point.
            self.toks[saved_pos..].clone_from_slice(&saved_toks);
            self.raw[saved_pos..].clone_from_slice(&saved_raw);
            self.pos = saved_pos;
            self.comments = saved_comments;
            self.recover_to_next_item();
            let end = self.toks[self.pos - 1].end;
            let doc = Doc::Verbatim(self.src[start..end].to_string());
            units.push(Unit { start, end, doc, blank_before, use_entry: None });
        }
        let eof_comments = std::mem::take(&mut self.toks[self.pos].lead);
        (units, eof_comments)
    }

    fn recover_to_next_item(&mut self) {
        let mut depth = 0usize;
        if !self.at_eof() {
            match self.kind() {
                TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => depth += 1,
                _ => {}
            }
            self.pos += 1;
        }
        while !self.at_eof() {
            let at_col0 = self.tok().lo == 0 || self.src.as_bytes().get(self.tok().lo - 1) == Some(&b'\n');
            if self.at_top_level_start() && (depth == 0 || (self.tok().nl_before && at_col0)) {
                break;
            }
            match self.kind() {
                TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => depth += 1,
                TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => depth = depth.saturating_sub(1),
                _ => {}
            }
            self.pos += 1;
        }
    }

    fn at_top_level_start(&self) -> bool {
        if self.at_use()
            || self.at_test_item()
            || self.at_bench_item()
            || self.at_fuzz_item()
            || self.at(&TokenKind::Hash)
            || self.at_annotation_decl()
        {
            return true;
        }
        matches!(
            self.kind(),
            TokenKind::Priv
                | TokenKind::Fn
                | TokenKind::Unsafe
                | TokenKind::Struct
                | TokenKind::Enum
                | TokenKind::Error
                | TokenKind::Interface
                | TokenKind::Type
                | TokenKind::Const
                | TokenKind::Extern
        ) || matches!(self.kind(), TokenKind::Ident(w) if w == "static" || w == "union" || w == "c")
    }

    fn at_test_item(&self) -> bool {
        self.at_word("test") && matches!(self.nth(1), TokenKind::Str(_))
    }

    fn at_group_item(&self) -> bool {
        self.at_word("group") && matches!(self.nth(1), TokenKind::Str(_))
    }

    fn at_bench_item(&self) -> bool {
        self.at_word("bench") && matches!(self.nth(1), TokenKind::Str(_))
    }

    /// `fuzz name(data: [u8]) { ... }` (`spec/fuzz.md`, FZ1).
    fn at_fuzz_item(&self) -> bool {
        self.at_word("fuzz")
            && matches!(self.nth(1), TokenKind::Ident(_))
            && matches!(self.nth(2), TokenKind::LParen | TokenKind::Lt)
    }

    fn at_annotation_decl(&self) -> bool {
        self.at_word("annotation") && matches!(self.nth(1), TokenKind::Ident(_))
    }

    fn item(&mut self) -> R<D> {
        let lead = self.start_of_line();
        if self.at(&TokenKind::Hash) && matches!(self.nth(1), TokenKind::Bang) {
            let hash = self.take(&TokenKind::Hash)?;
            let bang = self.take(&TokenKind::Bang)?;
            let list = self.delimited(&TokenKind::LBracket, &TokenKind::RBracket, |f| f.annotation_entry())?;
            return Ok(concat(vec![lead, hash, bang, self.list_doc(list, false)]));
        }
        if self.at_bench_item() {
            let body = self.bench_item()?;
            return Ok(concat(vec![lead, body]));
        }
        if self.at_fuzz_item() {
            let body = self.fuzz_item()?;
            return Ok(concat(vec![lead, body]));
        }
        let mut parts = vec![lead];
        if self.at(&TokenKind::Hash) {
            parts.push(self.annotation_lists()?);
            parts.push(Doc::Hard);
        }
        if self.at_test_item() {
            parts.push(self.test_item()?);
            return Ok(concat(parts));
        }
        if self.at_group_item() {
            parts.push(self.group_item()?);
            return Ok(concat(parts));
        }
        let is_priv = self.at(&TokenKind::Priv);
        if is_priv {
            parts.push(self.tok_doc());
            parts.push(space());
        }
        let body = match self.kind().clone() {
            TokenKind::Unsafe if !is_priv && matches!(self.nth(1), TokenKind::Ident(_) | TokenKind::SelfType) => {
                let kw = self.tok_doc();
                let block = self.impl_block()?;
                concat(vec![kw, space(), block])
            }
            TokenKind::Fn | TokenKind::Unsafe => self.fn_decl(true, false)?,
            TokenKind::Struct => self.struct_decl()?,
            TokenKind::Ident(word) if word == "union" => self.struct_decl()?,
            TokenKind::Enum => self.enum_decl(false)?,
            TokenKind::Error => self.enum_decl(true)?,
            TokenKind::Interface => self.interface_decl()?,
            TokenKind::Type => self.type_alias()?,
            TokenKind::Const => self.const_decl()?,
            TokenKind::Ident(word)
                if word == "static" && matches!(self.nth(1), TokenKind::Mut | TokenKind::Ident(_)) =>
            {
                self.static_decl()?
            }
            TokenKind::Ident(word) if word == "c" && matches!(self.nth(1), TokenKind::LBrace | TokenKind::Fn | TokenKind::Priv | TokenKind::Unsafe | TokenKind::Ident(_)) => self.c_item()?,
            TokenKind::Ident(word) if word == "annotation" && matches!(self.nth(1), TokenKind::Ident(_)) => {
                self.annotation_decl()?
            }
            TokenKind::Ident(_) | TokenKind::SelfType if !is_priv => self.impl_block()?,
            // `[T]: Interface { ... }` and `(A, B): Interface { ... }` (`spec/impls.md`, IM10).
            TokenKind::LBracket | TokenKind::LParen if !is_priv => self.impl_block()?,
            _ => return Err(self.error("expected an item")),
        };
        parts.push(body);
        Ok(concat(parts))
    }

    // ----- functions -------------------------------------------------------------------------------------------

    /// `[unsafe] fn name<T>(params): Type where ... { body }`, and the extension form `fn Type.name(...)`. With
    /// `body_optional`, an interface or `extern` signature may have no body. With `member`, the name is a method's
    /// name in an impl block, an interface, or a derive body, which may be a member name (issue #933).
    pub fn fn_decl(&mut self, body_optional: bool, member: bool) -> R<D> {
        let extension = lookahead::extension_ahead(&self.raw, self.pos);
        let mut parts = Vec::new();
        if self.at(&TokenKind::Unsafe) {
            parts.push(self.tok_doc());
            parts.push(space());
        }
        parts.push(self.take(&TokenKind::Fn)?);
        parts.push(space());
        if extension {
            if self.at(&TokenKind::LBracket) {
                parts.push(self.ty()?);
                parts.push(self.take(&TokenKind::Dot)?);
                parts.push(self.ident()?);
            } else {
                loop {
                    let name = self.ident()?;
                    if self.at(&TokenKind::Lt) {
                        let receiver_args = lookahead::generic_list_end(&self.raw, self.pos)
                            .is_some_and(|end| matches!(self.raw.get(end).map(|t| &t.kind), Some(TokenKind::Dot)));
                        if receiver_args {
                            parts.push(name);
                            parts.push(self.angle_args()?);
                            parts.push(self.take(&TokenKind::Dot)?);
                            continue;
                        }
                        parts.push(name);
                        break;
                    }
                    parts.push(name);
                    if self.at(&TokenKind::Dot) {
                        parts.push(self.tok_doc());
                        continue;
                    }
                    break;
                }
            }
        } else if member {
            parts.push(self.member_name()?);
        } else {
            parts.push(self.ident()?);
        }
        parts.push(self.fn_rest(body_optional)?);
        Ok(concat(parts))
    }

    /// The rest of a function after its name: generics, parameters, the return type, bounds, and the body.
    fn fn_rest(&mut self, body_optional: bool) -> R<D> {
        let mut parts = Vec::new();
        if self.at(&TokenKind::Lt) {
            parts.push(self.generic_params()?);
        }
        let params = self.delimited(&TokenKind::LParen, &TokenKind::RParen, |f| f.param())?;
        parts.push(self.list_doc(params, false));
        if self.at(&TokenKind::Colon) {
            parts.push(self.tok_doc());
            parts.push(space());
            parts.push(self.ty()?);
        }
        let has_where = self.at(&TokenKind::Where);
        if has_where {
            parts.push(self.where_clause()?);
        }
        let has_body = self.at(&TokenKind::LBrace);
        if !has_body && !body_optional {
            return Err(self.error("expected a function body"));
        }
        if has_body && !has_where {
            parts.push(space());
        }
        if has_body {
            let block = self.block_parts()?;
            parts.push(self.block_doc(block, false));
        }
        Ok(concat(parts))
    }

    fn param(&mut self) -> R<D> {
        if self.at(&TokenKind::DotDotDot) {
            return Ok(self.tok_doc());
        }
        let mut parts = Vec::new();
        if self.at(&TokenKind::Hash) {
            parts.push(self.annotation_lists()?);
            parts.push(space());
        }
        // `&self` and `&mut self`: the `&` touches what follows.
        if self.at(&TokenKind::Amp)
            && (matches!(self.nth(1), TokenKind::SelfValue)
                || (matches!(self.nth(1), TokenKind::Mut) && matches!(self.nth(2), TokenKind::SelfValue)))
        {
            parts.push(self.tok_doc());
            if self.at(&TokenKind::Mut) {
                parts.push(self.tok_doc());
                parts.push(space());
            }
        } else if matches!(self.kind(), TokenKind::Mut | TokenKind::Own) {
            parts.push(self.tok_doc());
            parts.push(space());
        }
        if self.at(&TokenKind::SelfValue) {
            parts.push(self.tok_doc());
            return Ok(concat(parts));
        }
        parts.push(self.ident()?);
        parts.push(self.take(&TokenKind::Colon)?);
        parts.push(space());
        parts.push(self.ty()?);
        if self.at(&TokenKind::Eq) {
            let eq = self.tok_doc();
            let default = self.expr()?;
            parts.push(space());
            parts.push(eq);
            parts.push(self.after_operator(default));
        }
        Ok(concat(parts))
    }

    // ----- data ------------------------------------------------------------------------------------------------

    /// `{ [priv] name: Type, ... }`: fields, one per line.
    fn field_list(&mut self) -> R<D> {
        let open = self.open(&TokenKind::LBrace, true)?;
        self.depth += 1;
        let (members, close) = self.brace_entries(|f| {
            let lead = f.start_of_line();
            let annotations = f.member_annotations()?;
            let mut parts = Vec::new();
            if f.at(&TokenKind::Priv) {
                parts.push(f.tok_doc());
                parts.push(space());
            }
            parts.push(f.ident()?);
            parts.push(f.take(&TokenKind::Colon)?);
            parts.push(space());
            parts.push(f.ty()?);
            Ok(concat(vec![lead, annotated(annotations, parts)]))
        })?;
        self.depth -= 1;
        Ok(self.members_doc(open, members, close, ","))
    }

    /// ` : A, B` after a struct or enum name, when the next token is `:`: the interfaces the declaration implements.
    fn derives(&mut self) -> R<D> {
        if !self.at(&TokenKind::Colon) {
            return Ok(Doc::Nil);
        }
        let mut parts = vec![space(), self.tok_doc(), space(), self.ty()?];
        while self.at(&TokenKind::Comma) {
            parts.push(self.tok_doc());
            parts.push(space());
            parts.push(self.ty()?);
        }
        Ok(concat(parts))
    }

    fn struct_decl(&mut self) -> R<D> {
        let mut parts = vec![self.tok_doc(), space(), self.ident()?];
        if self.at(&TokenKind::Lt) {
            parts.push(self.generic_params()?);
        }
        parts.push(self.derives()?);
        if self.at_word("repr") {
            let kw = self.tok_doc();
            let list = self.delimited(&TokenKind::LParen, &TokenKind::RParen, |f| {
                let name = f.ident()?;
                if f.at(&TokenKind::LParen) {
                    let args = f.delimited(&TokenKind::LParen, &TokenKind::RParen, |g| Ok(g.expr()?.doc))?;
                    Ok(concat(vec![name, f.list_doc(args, false)]))
                } else {
                    Ok(name)
                }
            })?;
            parts.push(space());
            parts.push(kw);
            parts.push(self.list_doc(list, false));
        }
        parts.push(space());
        parts.push(self.field_list()?);
        Ok(concat(parts))
    }

    /// `enum Name { Variant, Variant(A, B), Variant { a: A } }`, and the `error enum` form whose variants carry a
    /// message.
    fn enum_decl(&mut self, is_error: bool) -> R<D> {
        let mut parts = vec![self.tok_doc(), space()];
        if is_error {
            parts.push(self.take(&TokenKind::Enum)?);
            parts.push(space());
        }
        parts.push(self.ident()?);
        if self.at(&TokenKind::Lt) {
            parts.push(self.generic_params()?);
        }
        parts.push(self.derives()?);
        parts.push(space());
        let open = self.open(&TokenKind::LBrace, true)?;
        self.depth += 1;
        let (members, close) = self.brace_entries(|f| {
            let lead = f.start_of_line();
            let annotations = if is_error { None } else { f.member_annotations()? };
            let mut parts = Vec::new();
            if !is_error
                && f.at_word("default")
                && f.toks.get(f.pos + 1).is_some_and(|t| matches!(t.kind, TokenKind::Ident(_)) && !t.nl_before)
            {
                parts.push(f.tok_doc());
                parts.push(space());
            }
            parts.push(f.ident()?);
            if f.at(&TokenKind::LParen) {
                let list = f.delimited(&TokenKind::LParen, &TokenKind::RParen, |f| f.ty())?;
                parts.push(f.list_doc(list, false));
            } else if f.at(&TokenKind::LBrace) && !f.tok().nl_before {
                parts.push(space());
                parts.push(f.variant_fields()?);
            }
            if is_error {
                if f.at_word("from") {
                    parts.push(space());
                    parts.push(f.tok_doc());
                }
                parts.push(space());
                if !matches!(f.kind(), TokenKind::Str(_) | TokenKind::Interp(_)) {
                    return Err(f.error("expected a message string"));
                }
                parts.push(f.tok_doc());
            }
            Ok(concat(vec![lead, annotated(annotations, parts)]))
        })?;
        self.depth -= 1;
        parts.push(self.members_doc(open, members, close, ","));
        Ok(concat(parts))
    }

    /// `{ a: A, b: B }` after a variant name, on one line when it fits.
    fn variant_fields(&mut self) -> R<D> {
        let open = self.open(&TokenKind::LBrace, true)?;
        let mut elems = Vec::new();
        let mut trailing_comma = false;
        while !self.at(&TokenKind::RBrace) {
            if self.at_eof() {
                return Err(self.error("expected `}`"));
            }
            let annotations = self.member_annotations()?;
            let mut parts = Vec::new();
            if self.at(&TokenKind::Priv) {
                parts.push(self.tok_doc());
                parts.push(space());
            }
            parts.push(self.ident()?);
            parts.push(self.take(&TokenKind::Colon)?);
            parts.push(space());
            parts.push(self.ty()?);
            let doc = annotated(annotations, parts);
            if self.at(&TokenKind::Comma) {
                let after = self.dropped();
                elems.push(Elem { doc, after });
                trailing_comma = true;
            } else {
                elems.push(Elem { doc, after: Doc::Nil });
                trailing_comma = false;
                if !self.tok().nl_before && !self.at(&TokenKind::RBrace) {
                    return Err(self.error("expected `,`, a line break, or `}`"));
                }
            }
        }
        let keep_broken = trailing_comma && self.tok().nl_before;
        let close = self.close(&TokenKind::RBrace)?;
        Ok(self.inline_braces_doc(open, elems, keep_broken, close))
    }

    fn type_alias(&mut self) -> R<D> {
        let mut parts = vec![self.tok_doc(), space(), self.ident()?];
        if self.at(&TokenKind::Lt) {
            parts.push(self.generic_params()?);
        }
        parts.push(space());
        parts.push(self.take(&TokenKind::Eq)?);
        parts.push(space());
        parts.push(self.ty()?);
        Ok(concat(parts))
    }

    fn const_decl(&mut self) -> R<D> {
        if self.at_const_assert() {
            return self.const_assert();
        }
        let parts = vec![self.tok_doc(), space()];
        self.named_const(parts)
    }

    /// `const assert(`: a compile-time assertion (`spec/const-eval.md`, CE13), not a constant named `assert`.
    pub fn at_const_assert(&self) -> bool {
        self.at(&TokenKind::Const)
            && matches!(self.nth(1), TokenKind::Ident(w) if w == "assert")
            && matches!(self.nth(2), TokenKind::LParen)
    }

    /// `const assert(cond, "message")`: the keyword, then the rest laid out as a call.
    pub fn const_assert(&mut self) -> R<D> {
        let kw = self.tok_doc();
        let call = self.expr()?;
        Ok(concat(vec![kw, space(), call.doc]))
    }

    /// `static [mut] name: Type = value` (`spec/globals.md`, GL1): the constant's layout after the keyword and an
    /// optional `mut`.
    fn static_decl(&mut self) -> R<D> {
        let mut parts = vec![self.tok_doc(), space()];
        if self.at(&TokenKind::Mut) {
            parts.push(self.tok_doc());
            parts.push(space());
        }
        self.named_const(parts)
    }

    /// `name: Type = value`, the rest of a constant or static after its keyword (and its `mut`).
    fn named_const(&mut self, mut parts: Vec<D>) -> R<D> {
        parts.push(self.ident()?);
        parts.push(self.take(&TokenKind::Colon)?);
        parts.push(space());
        parts.push(self.ty()?);
        let eq = self.take(&TokenKind::Eq)?;
        let value = self.expr()?;
        parts.push(space());
        parts.push(eq);
        parts.push(self.after_operator(value));
        Ok(concat(parts))
    }

    // ----- interfaces, impls, extern ---------------------------------------------------------------------------

    /// `{ [priv] [blocking] fn ... }`: methods, one per line, blank lines kept. With `body_optional` a method may be
    /// a bare signature; with `blocking_ok` the contextual `blocking` marker is accepted, as it is inside
    /// `extern "C" { ... }` (`spec/io.md`, IO4). With `member_names` a method name may be a member name (issue #933);
    /// an `extern` block's names may not.
    fn method_list(&mut self, body_optional: bool, blocking_ok: bool, member_names: bool) -> R<D> {
        let open_end = self.tok().end;
        let open = self.open(&TokenKind::LBrace, true)?;
        self.depth += 1;
        let mut members = Vec::new();
        let mut member_spans: Vec<(usize, usize, bool)> = Vec::new();
        while !self.at(&TokenKind::RBrace) {
            if self.at_eof() {
                return Err(self.error("expected `}`"));
            }
            let blank_before = self.blank_before();
            let m_start = self.tok().start;
            let patches_before = self.patches.len();
            let subranged_before = self.subranged;
            let lead = self.start_of_line();
            let mut parts = vec![lead];
            // An associated type: `type Name` or `type Name: Bound` in an interface, `type Name = Ty` in an
            // implementation (`spec/associated-types.md`, AT1-AT2).
            if self.at(&TokenKind::Type) {
                parts.push(self.tok_doc());
                parts.push(space());
                parts.push(self.ident()?);
                if self.at(&TokenKind::Colon) {
                    parts.push(self.tok_doc());
                    parts.push(space());
                    parts.push(self.bounds()?);
                }
                if self.at(&TokenKind::Eq) {
                    parts.push(space());
                    parts.push(self.tok_doc());
                    parts.push(space());
                    parts.push(self.ty()?);
                }
                let m_end = self.toks[self.pos - 1].end;
                member_spans.push((
                    m_start,
                    m_end,
                    self.patches.len() > patches_before || self.subranged != subranged_before,
                ));
                members.push(Member { doc: concat(parts), after: Doc::Nil, blank_before });
                continue;
            }
            if self.at(&TokenKind::Hash) {
                parts.push(self.annotation_lists()?);
                parts.push(Doc::Hard);
            }
            if self.at(&TokenKind::Priv) {
                parts.push(self.tok_doc());
                parts.push(space());
            }
            if blocking_ok && self.at_word("blocking") {
                parts.push(self.tok_doc());
                parts.push(space());
            }
            if self.at(&TokenKind::Const) {
                // An associated constant: `const NAME: Ty = value`, or `const NAME: Ty` in an interface (AT8).
                parts.push(self.tok_doc());
                parts.push(space());
                parts.push(self.ident()?);
                parts.push(self.take(&TokenKind::Colon)?);
                parts.push(space());
                parts.push(self.ty()?);
                if self.at(&TokenKind::Eq) {
                    parts.push(space());
                    parts.push(self.tok_doc());
                    parts.push(space());
                    parts.push(self.expr()?.doc);
                }
            } else if !matches!(self.kind(), TokenKind::Fn | TokenKind::Unsafe) {
                return Err(self.error("expected a method"));
            } else {
                parts.push(self.fn_decl(body_optional, member_names)?);
            }
            let m_end = self.toks[self.pos - 1].end;
            member_spans.push((
                m_start,
                m_end,
                self.patches.len() > patches_before || self.subranged != subranged_before,
            ));
            members.push(Member { doc: concat(parts), after: Doc::Nil, blank_before });
        }
        let close_start = self.tok().lo;
        if self.strictly_inside_range(open_end, close_start) {
            self.subranged = true;
            let indent = self.current_indent();
            for (member, (start, end, had_inner)) in members.iter().zip(member_spans) {
                if !had_inner && self.overlaps_range(self.line_start_of(start), end) {
                    self.patches.push(crate::cursor::RangePatch { start, end, doc: member.doc.clone(), indent });
                }
            }
        }
        self.depth -= 1;
        let close = self.close(&TokenKind::RBrace)?;
        Ok(self.members_doc(open, members, close, ""))
    }

    fn interface_decl(&mut self) -> R<D> {
        let mut parts = vec![self.tok_doc(), space(), self.ident()?];
        if self.at(&TokenKind::Lt) {
            parts.push(self.generic_params()?);
        }
        if self.at_word("requires") {
            parts.push(space());
            parts.push(self.tok_doc());
            parts.push(space());
            parts.push(self.bounds()?);
        }
        parts.push(space());
        parts.push(self.method_list(true, false, true)?);
        Ok(concat(parts))
    }

    /// `Type { methods }` and `Type : Interface where ... { methods }`; the cursor is at the type.
    fn impl_block(&mut self) -> R<D> {
        let mut parts = vec![self.ty()?];
        if self.at(&TokenKind::Colon) {
            parts.push(space());
            parts.push(self.tok_doc());
            parts.push(space());
            parts.push(self.ty()?);
        }
        if self.at(&TokenKind::Where) {
            parts.push(self.where_clause()?);
        } else {
            parts.push(space());
        }
        parts.push(self.method_list(false, false, true)?);
        Ok(concat(parts))
    }

    /// `c { fn ... }`, `c fn ...`, and `c fn ... { }`.
    fn c_item(&mut self) -> R<D> {
        let mut parts = vec![self.tok_doc(), space()];
        if self.at(&TokenKind::LBrace) {
            parts.push(self.method_list(true, true, false)?);
        } else {
            if self.at(&TokenKind::Priv) {
                parts.push(self.tok_doc());
                parts.push(space());
            }
            if self.at_word("blocking") {
                parts.push(self.tok_doc());
                parts.push(space());
            }
            parts.push(self.fn_decl(true, false)?);
        }
        Ok(concat(parts))
    }

    /// `test "name" [attributes] [(params)] { ... }`.
    fn test_item(&mut self) -> R<D> {
        let kw = self.tok_doc();
        let name = self.tok_doc();
        let mut parts = vec![kw, space(), name];
        if self.at(&TokenKind::LBracket) {
            let attrs = self.delimited(&TokenKind::LBracket, &TokenKind::RBracket, |f| {
                let mut parts = vec![f.ident()?];
                if f.at(&TokenKind::LParen) {
                    parts.push(f.tok_doc());
                    parts.push(f.tok_doc());
                    parts.push(f.take(&TokenKind::RParen)?);
                }
                Ok(concat(parts))
            })?;
            parts.push(space());
            parts.push(self.list_doc(attrs, false));
        }
        if self.at(&TokenKind::LParen) {
            parts.push(space());
            let params = self.delimited(&TokenKind::LParen, &TokenKind::RParen, |f| f.param())?;
            parts.push(self.list_doc(params, false));
        }
        parts.push(space());
        let block = self.block_parts()?;
        parts.push(self.block_doc(block, false));
        Ok(concat(parts))
    }

    /// `group "name" { ... }` (issue #1228).
    fn group_item(&mut self) -> R<D> {
        let kw = self.tok_doc();
        let name = self.tok_doc();
        let open = self.open(&TokenKind::LBrace, true)?;
        self.depth += 1;
        let (members, close) = self.brace_entries(|f| f.item())?;
        self.depth -= 1;
        Ok(concat(vec![kw, space(), name, space(), self.members_doc(open, members, close, "")]))
    }

    /// `bench "name" { ... }` (`spec/bench.md`, BN1): the keyword, the name, and the block. A benchmark takes no
    /// attributes in this stage.
    /// `fuzz name(params) { ... }`: the keyword, the name, and the rest of a function.
    fn fuzz_item(&mut self) -> R<D> {
        let kw = self.tok_doc();
        let name = self.ident()?;
        let rest = self.fn_rest(false)?;
        Ok(concat(vec![kw, space(), name, rest]))
    }

    /// The annotations before a field or a variant, when it has any.
    fn member_annotations(&mut self) -> R<Option<D>> {
        if self.at(&TokenKind::Hash) { self.annotation_lists().map(Some) } else { Ok(None) }
    }

    /// `#[A, B] #[C]` merged into one `#[A, B, C]` list. A list of one annotation keeps its brackets against it, so
    /// only the annotation's arguments break: `#[A(` ... `)]` (FM5).
    fn annotation_lists(&mut self) -> R<D> {
        let hash = self.take(&TokenKind::Hash)?;
        let mut merged = self.delimited(&TokenKind::LBracket, &TokenKind::RBracket, |f| f.annotation_entry())?;
        while self.at(&TokenKind::Hash) {
            self.expect_kind(&TokenKind::Hash)?;
            let next_hash = self.dropped();
            let next = self.delimited(&TokenKind::LBracket, &TokenKind::RBracket, |f| f.annotation_entry())?;
            if !next_hash.is_nil() {
                merged.close.trail = concat(vec![merged.close.trail, next_hash]);
            }
            if !next.open.lead.is_nil() {
                merged.open.lead = concat(vec![merged.open.lead, next.open.lead]);
            }
            if !next.open.trail.is_nil() {
                merged.open.trail = concat(vec![merged.open.trail, next.open.trail]);
            }
            merged.elems.extend(next.elems);
            merged.close.lead.extend(next.close.lead);
            if !next.close.trail.is_nil() {
                merged.close.trail = concat(vec![merged.close.trail, next.close.trail]);
            }
            merged.keep_broken |= next.keep_broken;
        }
        let lone = merged.elems.len() == 1
            && merged.elems[0].after.is_nil()
            && merged.open.trail.is_nil()
            && merged.close.lead.is_empty();
        if lone {
            let Delimited { open, elems, close, .. } = merged;
            let entry = concat(elems.into_iter().map(|e| e.doc).collect());
            return Ok(concat(vec![hash, open.lead, open.text, entry, close.text, close.trail]));
        }
        Ok(concat(vec![hash, self.list_doc(merged, false)]))
    }

    fn annotation_entry(&mut self) -> R<D> {
        let mut parts = vec![self.ident()?];
        if self.at(&TokenKind::LParen) {
            parts.push(self.call_args()?);
        }
        Ok(concat(parts))
    }

    fn annotation_decl(&mut self) -> R<D> {
        let mut parts = vec![self.tok_doc(), space(), self.ident()?];
        while self.at_word("repeatable") || self.at_word("on") || self.at_word("requires") || self.at_word("conflicts")
        {
            if self.at_word("repeatable") {
                parts.push(space());
                parts.push(self.tok_doc());
                continue;
            }
            parts.push(space());
            parts.push(self.tok_doc());
            parts.push(space());
            parts.push(self.annotation_clause_name()?);
            while self.at(&TokenKind::Comma) {
                parts.push(self.tok_doc());
                parts.push(space());
                parts.push(self.annotation_clause_name()?);
            }
        }
        if self.at(&TokenKind::LBrace) && !self.tok().nl_before {
            parts.push(space());
            let open = self.open(&TokenKind::LBrace, true)?;
            self.depth += 1;
            let (members, close) = self.brace_entries(|f| {
                let lead = f.start_of_line();
                let mut parts = vec![lead, f.ident()?, f.take(&TokenKind::Colon)?, space(), f.ty()?];
                if f.at(&TokenKind::Eq) {
                    let eq = f.tok_doc();
                    let default = f.expr()?;
                    parts.push(space());
                    parts.push(eq);
                    parts.push(f.after_operator(default));
                }
                Ok(concat(parts))
            })?;
            self.depth -= 1;
            parts.push(self.members_doc(open, members, close, ","));
        }
        Ok(concat(parts))
    }

    fn annotation_clause_name(&mut self) -> R<D> {
        match self.kind() {
            TokenKind::Struct | TokenKind::Enum | TokenKind::Fn | TokenKind::Interface | TokenKind::Ident(_) => {
                Ok(self.tok_doc())
            }
            _ => Err(self.error("expected a name")),
        }
    }

    fn bench_item(&mut self) -> R<D> {
        let kw = self.tok_doc();
        let name = self.tok_doc();
        let block = self.block_parts()?;
        Ok(concat(vec![kw, space(), name, space(), self.block_doc(block, false)]))
    }
}

/// A field or variant with its annotations: on one line when they fit, otherwise the annotations on a line of their own
/// above it (FM5).
fn annotated(annotations: Option<D>, member: Vec<D>) -> D {
    match annotations {
        Some(annotations) => group(concat(vec![annotations, Doc::Line, concat(member)])),
        None => concat(member),
    }
}
