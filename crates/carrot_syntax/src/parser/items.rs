//! Items: structs, enums, aliases, functions, constants, interfaces, and impl blocks.

use super::{PResult, Parser, Reported};
use crate::ast::*;
use crate::token::TokenKind;
use carrot_diag::{Code, Span};

impl Parser<'_> {
    pub(super) fn file(&mut self) -> File {
        let mut file = File::default();
        // Leading `#![...]` module-level annotations (e.g. `#![tag("slow")]`, `#![serial]`, `#![no_mutate]`).
        while self.at(&TokenKind::Hash) && matches!(self.nth_kind(1), TokenKind::Bang) {
            let start = self.pos;
            match self.inner_annotation_list() {
                Ok(mut list) => file.annotations.append(&mut list),
                Err(Reported) => self.recover_unparsed_item(start, &mut file.unparsed),
            }
        }
        while !self.at_eof() {
            self.nl_stack.clear();
            let start = self.pos;
            if self.at_pub_marker() {
                self.reject_pub();
            }
            if self.at(&TokenKind::Use) || self.at_priv_use() {
                let is_priv = self.at_priv_use();
                match self.use_decl(is_priv) {
                    Ok(use_decl) => file.uses.push(use_decl),
                    Err(Reported) => self.recover_unparsed_item(start, &mut file.unparsed),
                }
                continue;
            }
            if self.at_bench_item() {
                match self.bench_decl() {
                    Ok(bench) => file.benches.push(bench),
                    Err(Reported) => self.recover_unparsed_item(start, &mut file.unparsed),
                }
                continue;
            }
            if self.at_fuzz_item() {
                match self.fuzz_decl() {
                    Ok(fuzz) => file.fuzzes.push(fuzz),
                    Err(Reported) => self.recover_unparsed_item(start, &mut file.unparsed),
                }
                continue;
            }
            let item_start = self.span();
            let annotations = match self.annotation_lists() {
                Ok(list) => list,
                Err(Reported) => {
                    self.recover_unparsed_item(start, &mut file.unparsed);
                    continue;
                }
            };
            if self.at_test_item() {
                match self.test_decl(annotations) {
                    Ok(test) => file.tests.push(test),
                    Err(Reported) => self.recover_unparsed_item(start, &mut file.unparsed),
                }
                continue;
            }
            if self.at_group_item() {
                match self.group_decl(annotations) {
                    Ok(group) => file.groups.push(group),
                    Err(Reported) => self.recover_unparsed_item(start, &mut file.unparsed),
                }
                continue;
            }
            match self.item_with_annotations(item_start, annotations) {
                Ok(Some(item)) => file.items.push(item),
                Ok(None) => {}
                Err(Reported) => self.recover_unparsed_item(start, &mut file.unparsed),
            }
        }
        file.bodies = std::mem::take(&mut self.bodies);
        file
    }

    /// `priv use`: an import that a package's root module does not re-export (`spec/grammar.md`).
    fn at_priv_use(&self) -> bool {
        self.at(&TokenKind::Priv) && matches!(self.nth_kind(1), TokenKind::Use)
    }

    /// `pub` written before an item. Carrot has no `pub`: every item is public unless it is `priv`. `pub` is not a
    /// keyword, so it is recognized only here, as a word directly before something that starts an item.
    fn at_pub_marker(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(name) if name == "pub")
            && match self.nth_kind(1) {
                TokenKind::Use
                | TokenKind::Priv
                | TokenKind::Fn
                | TokenKind::Unsafe
                | TokenKind::Struct
                | TokenKind::Enum
                | TokenKind::Error
                | TokenKind::Interface
                | TokenKind::Type
                | TokenKind::Const
                | TokenKind::Extern => true,
                TokenKind::Ident(word) => word == "static" || crate::lookahead::c_item_ahead(&self.toks, self.pos + 1),
                _ => false,
            }
    }

    /// Reports a `pub` marker as E0001 with an edit that deletes it, then skips it so the item still parses.
    fn reject_pub(&mut self) {
        let span = self.span();
        self.bump();
        let before_use = self.at(&TokenKind::Use);
        let delete = Span::new(span.file, span.lo, self.span().lo);
        let d =
            self.diags.error(Code::SYNTAX, span, "Carrot has no `pub`: an item is public unless it is marked `priv`");
        d.label(span, "not a keyword");
        if before_use {
            d.help("a `use` in a package's root module re-exports what it imports; `priv use` does not");
        }
        d.suggest_with(delete, "remove `pub`", "", carrot_diag::Applicability::MachineApplicable);
    }

    /// A `test` item: `test`, the contextual keyword, followed by a string. This is the only position where `test`
    /// is not an ordinary identifier.
    fn at_test_item(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(name) if name == "test") && matches!(self.nth_kind(1), TokenKind::Str(_))
    }

    /// A `group` item: `group`, the contextual keyword, followed by a string (issue #1228).
    fn at_group_item(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(name) if name == "group")
            && matches!(self.nth_kind(1), TokenKind::Str(_))
    }

    /// A `bench` item: like `test`, the contextual keyword followed by a string (`spec/bench.md`, BN1).
    fn at_bench_item(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(name) if name == "bench")
            && matches!(self.nth_kind(1), TokenKind::Str(_))
    }

    /// A `fuzz` item: the contextual keyword followed by the target's name and its parameter list
    /// (`spec/fuzz.md`, FZ1). `fuzz` stays an ordinary identifier everywhere else.
    fn at_fuzz_item(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(name) if name == "fuzz")
            && matches!(self.nth_kind(1), TokenKind::Ident(_))
            && matches!(self.nth_kind(2), TokenKind::LParen | TokenKind::Lt)
    }

    /// The contextual `blocking` marker: `blocking fn` or `blocking unsafe fn`. It is a marker only there, so a
    /// name `blocking` stays usable everywhere else (`spec/io.md`, IO4).
    fn at_blocking(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(name) if name == "blocking")
            && matches!(self.nth_kind(1), TokenKind::Fn | TokenKind::Unsafe)
    }

    fn item_with_annotations(&mut self, start: Span, annotations: Vec<Annotation>) -> PResult<Option<Item>> {
        let mut item = self.item_after_annotations(start)?;
        if annotations.is_empty() {
            return Ok(item);
        }
        match &mut item {
            Some(Item::Struct(s)) => s.annotations = annotations,
            Some(Item::Enum(e)) => e.annotations = annotations,
            Some(Item::Fn(f)) => f.annotations = annotations,
            Some(Item::Extension(e)) => e.func.annotations = annotations,
            Some(Item::Interface(i)) => i.annotations = annotations,
            _ => {
                self.diags.error(
                    Code::INVALID_ANNOTATION,
                    annotations[0].span,
                    "annotations are written on a struct, an enum, a field, a variant, a function, an \
                     interface, a test, or a group (spec/reflection.md, RFL17)",
                );
            }
        }
        Ok(item)
    }

    /// `#![A, B(x: 1)]`: a module-level inner annotation list at the top of a file.
    fn inner_annotation_list(&mut self) -> PResult<Vec<Annotation>> {
        self.expect(&TokenKind::Hash)?;
        self.expect(&TokenKind::Bang)?;
        self.annotation_bracket_body()
    }

    /// `#[A, B(x: 1)]`, any number of times: the annotations written before a declaration (`spec/reflection.md`,
    /// RFL17). `#[A] #[B]` is the same as `#[A, B]`. Empty when the next token is not `#`.
    pub(super) fn annotation_lists(&mut self) -> PResult<Vec<Annotation>> {
        let mut out = Vec::new();
        while self.at(&TokenKind::Hash) && !matches!(self.nth_kind(1), TokenKind::Bang) {
            self.bump();
            out.extend(self.annotation_bracket_body()?);
        }
        Ok(out)
    }

    fn annotation_bracket_body(&mut self) -> PResult<Vec<Annotation>> {
        let mut out = Vec::new();
        self.open(&TokenKind::LBracket, false)?;
        while !self.at(&TokenKind::RBracket) {
            let name = self.ident("an annotation name")?;
            let mut args = Vec::new();
            if self.at(&TokenKind::LParen) {
                self.open(&TokenKind::LParen, false)?;
                while !self.at(&TokenKind::RParen) {
                    let arg_name = match self.kind().clone() {
                        TokenKind::Ident(text) if self.nth_kind(1) == &TokenKind::Colon => {
                            let t = self.bump();
                            self.bump();
                            Some(Ident { name: text, span: t.span })
                        }
                        _ => None,
                    };
                    let expr = self.expr()?;
                    args.push(Arg { name: arg_name, mut_marker: false, synthetic: false, mut_span: None, expr });
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.close(&TokenKind::RParen)?;
            }
            out.push(Annotation { span: name.span.to(self.prev_span()), name, args });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.close(&TokenKind::RBracket)?;
        Ok(out)
    }

    /// `annotation Name on t1, t2 requires A conflicts B { field: Ty = default }` (`spec/reflection.md`, RFL16).
    /// `annotation` is contextual: it starts an item only when a name follows it.
    fn at_annotation_decl(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(word) if word == "annotation")
            && matches!(self.nth_kind(1), TokenKind::Ident(_))
    }

    fn annotation_decl(&mut self, is_priv: bool, start: Span) -> PResult<AnnotationDecl> {
        self.bump();
        let name = self.ident("an annotation name")?;
        let mut is_repeatable = false;
        let mut targets = Vec::new();
        let mut requires = Vec::new();
        let mut conflicts = Vec::new();
        loop {
            let word = match self.kind() {
                TokenKind::Ident(w) if matches!(w.as_str(), "repeatable" | "on" | "requires" | "conflicts") => {
                    w.clone()
                }
                _ => break,
            };
            self.bump();
            if word == "repeatable" {
                is_repeatable = true;
                continue;
            }
            loop {
                let span = self.span();
                let entry = match self.kind().clone() {
                    TokenKind::Struct => "struct".to_string(),
                    TokenKind::Enum => "enum".to_string(),
                    TokenKind::Fn => "fn".to_string(),
                    TokenKind::Interface => "interface".to_string(),
                    TokenKind::Ident(text) => text,
                    _ => return Err(self.unexpected("a name")),
                };
                self.bump();
                let ident = Ident { name: entry, span };
                match word.as_str() {
                    "on" => targets.push(ident),
                    "requires" => requires.push(ident),
                    _ => conflicts.push(ident),
                }
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
        }
        let mut fields = Vec::new();
        let mut defaults = Vec::new();
        if self.at(&TokenKind::LBrace) && !self.tok().nl_before {
            self.open(&TokenKind::LBrace, true)?;
            if !self.at(&TokenKind::RBrace) {
                loop {
                    let field = self.ident("a field name")?;
                    self.expect(&TokenKind::Colon)?;
                    let ty = self.ty()?;
                    let default = if self.eat(&TokenKind::Eq) { Some(self.expr()?) } else { None };
                    fields.push(FieldDecl { is_priv: false, name: field, ty, annotations: Vec::new() });
                    defaults.push(default);
                    if !self.brace_list_sep("field")? {
                        break;
                    }
                }
            }
            self.close(&TokenKind::RBrace)?;
        }
        let span = start.to(self.prev_span());
        let value = StructDecl {
            is_priv,
            annotations: Vec::new(),
            name: name.clone(),
            generics: Vec::new(),
            repr_c: false,
            is_union: false,
            packed: None,
            derives: Vec::new(),
            fields,
            span,
        };
        Ok(AnnotationDecl { is_priv, is_repeatable, name, targets, requires, conflicts, value, defaults, span })
    }

    fn item_after_annotations(&mut self, start: Span) -> PResult<Option<Item>> {
        let is_priv = self.eat(&TokenKind::Priv);
        // `blocking fn` is contextual: it is only a marker on a C declaration, so at item level
        // it is reported and then read as the function it precedes (`spec/io.md`, IO4).
        if self.at_blocking() {
            let span = self.span();
            self.diags.error(
                Code::INVALID_BLOCKING,
                span,
                "`blocking` is allowed only on a `c` function declaration (`spec/io.md`, IO4)",
            );
            self.bump();
        }
        // `static NAME: T = e` and `static mut NAME: T = e` are module items (`spec/globals.md`, GL1).
        if self.at_static_decl() {
            let kind = self.static_keyword();
            return Ok(Some(Item::Const(self.named_const(is_priv, start, kind)?)));
        }
        match self.kind() {
            // `unsafe Type: Send { }`: an `unsafe` followed by a type name is an impl block, not a function.
            TokenKind::Unsafe if !is_priv && matches!(self.nth_kind(1), TokenKind::Ident(_) | TokenKind::SelfType) => {
                self.bump();
                let mut block = self.impl_block(start)?;
                block.is_unsafe = true;
                Ok(Some(Item::Impl(block)))
            }
            TokenKind::Fn | TokenKind::Unsafe if self.extension_ahead() => {
                Ok(Some(Item::Extension(self.extension_decl(is_priv, start)?)))
            }
            TokenKind::Fn | TokenKind::Unsafe => Ok(Some(Item::Fn(self.fn_decl(is_priv, start)?))),
            TokenKind::Struct => Ok(Some(Item::Struct(self.struct_decl(is_priv, start)?))),
            TokenKind::Ident(word) if word == "union" => Ok(Some(Item::Struct(self.struct_decl(is_priv, start)?))),
            TokenKind::Enum => Ok(Some(Item::Enum(self.enum_decl(is_priv, start)?))),
            TokenKind::Error => Ok(Some(Item::ErrorEnum(self.error_enum_decl(is_priv, start)?))),
            TokenKind::Interface => Ok(Some(Item::Interface(self.interface_decl(is_priv, start)?))),
            TokenKind::Type => Ok(Some(Item::TypeAlias(self.type_alias(is_priv, start)?))),
            TokenKind::Const if !is_priv && self.at_const_assert() => Ok(Some(Item::ConstAssert(self.const_assert()?))),
            TokenKind::Const => Ok(Some(Item::Const(self.const_decl(is_priv, start)?))),
            TokenKind::Ident(_) if crate::lookahead::c_item_ahead(&self.toks, self.pos) => {
                Ok(Some(self.c_item(is_priv, start)?))
            }
            TokenKind::Extern => {
                self.diags.error(
                    Code::SYNTAX,
                    self.span(),
                    "`extern` ABI syntax has been replaced by `c`; write `c { ... }` or `c fn ...` instead",
                );
                Err(Reported)
            }
            TokenKind::Ident(_) if self.at_annotation_decl() => {
                Ok(Some(Item::Annotation(self.annotation_decl(is_priv, start)?)))
            }
            TokenKind::Ident(_) | TokenKind::SelfType if !is_priv => Ok(Some(Item::Impl(self.impl_block(start)?))),
            // `[T]: Interface { ... }` and `(A, B): Interface { ... }`: an impl block on a built-in slice, array, or
            // tuple type (`spec/impls.md`, IM10).
            TokenKind::LBracket | TokenKind::LParen if !is_priv => Ok(Some(Item::Impl(self.impl_block(start)?))),
            _ => Err(self.unexpected("an item")),
        }
    }

    /// `use path`, `use path as name`, or `use path.{item, item}`. Uses are collected separately from items,
    /// because they declare no item of their own. A `use` in a package's root module re-exports what it imports
    /// unless it is `priv use` (issue #79).
    pub(super) fn use_decl(&mut self, is_priv: bool) -> PResult<UseDecl> {
        let start = self.span();
        if is_priv {
            self.bump();
        }
        self.expect(&TokenKind::Use)?;
        let mut path = vec![self.ident("a module or item name")?];
        let mut items = Vec::new();
        while self.eat(&TokenKind::Dot) {
            if self.at(&TokenKind::LBrace) {
                let brace_span = self.span();
                self.open(&TokenKind::LBrace, false)?;
                while !self.at(&TokenKind::RBrace) {
                    items.push(self.ident("an imported name")?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.close(&TokenKind::RBrace)?;
                if items.is_empty() {
                    self.diags.error(Code::SYNTAX, brace_span, "a `use` name list cannot be empty");
                }
                break;
            }
            path.push(self.ident("a module or item name")?);
        }
        let alias = if self.eat(&TokenKind::As) {
            let alias = self.ident("a name")?;
            if !items.is_empty() {
                self.diags.error(Code::SYNTAX, alias.span, "an imported name list cannot be combined with `as`");
            }
            Some(alias)
        } else {
            None
        };
        Ok(UseDecl { is_priv, path, alias, items, span: start.to(self.prev_span()) })
    }

    /// `c { [priv] [blocking] [unsafe] fn ... }` declares C functions. A single `c fn` may have a body,
    /// in which case it exports a Carrot implementation with the C ABI.
    fn c_item(&mut self, is_priv: bool, start: Span) -> PResult<Item> {
        let abi_span = self.bump().span;
        let abi = "C".to_owned();
        if self.at(&TokenKind::LBrace) {
            self.open(&TokenKind::LBrace, true)?;
            let mut decls = Vec::new();
            while !self.at(&TokenKind::RBrace) {
                if self.at_eof() {
                    return Err(self.unexpected("`}`"));
                }
                let fn_start = self.span();
                let fn_priv = self.eat(&TokenKind::Priv);
                let blocking = self.eat_blocking();
                if !matches!(self.kind(), TokenKind::Fn | TokenKind::Unsafe) {
                    return Err(self.unexpected("a function signature"));
                }
                let (decl, has_body) = self.fn_decl_opt(fn_priv, fn_start, true, blocking, false)?;
                if has_body {
                    self.diags.error(Code::SYNTAX, decl.body.span, "a declaration in a `c` block has no body; write a top-level `c fn` to export an implementation");
                }
                decls.push(decl);
            }
            self.close(&TokenKind::RBrace)?;
            return Ok(Item::Extern(ExternBlock { abi, abi_span, is_priv, decls, span: start.to(self.prev_span()) }));
        }
        let fn_start = self.span();
        let fn_priv = self.eat(&TokenKind::Priv);
        let blocking_span = self.blocking_span();
        let blocking = self.eat_blocking();
        if !matches!(self.kind(), TokenKind::Fn | TokenKind::Unsafe) {
            return Err(self.unexpected("`{` or a function signature"));
        }
        let (mut decl, has_body) = self.fn_decl_opt(fn_priv, fn_start, true, blocking, false)?;
        if has_body {
            if let Some(span) = blocking_span {
                self.diags.error(Code::INVALID_BLOCKING, span,
                    "`blocking` is allowed only on a C function declaration, not an exported implementation (`spec/io.md`, IO4)");
            }
            decl.is_priv |= is_priv;
            Ok(Item::ExternFn(ExternFnDecl { abi, abi_span, decl }))
        } else {
            Ok(Item::Extern(ExternBlock {
                abi,
                abi_span,
                is_priv,
                decls: vec![decl],
                span: start.to(self.prev_span()),
            }))
        }
    }

    /// The span of the contextual `blocking` marker when one is written here.
    fn blocking_span(&self) -> Option<Span> {
        self.at_blocking().then(|| self.span())
    }

    /// Eats the contextual `blocking` marker, returning whether it was there.
    fn eat_blocking(&mut self) -> bool {
        if self.at_blocking() {
            self.bump();
            true
        } else {
            false
        }
    }

    /// Ends one entry of a list inside braces: a `,` or a line break separates entries (grammar section 2,
    /// rule 4). Returns `false` at the closing brace.
    pub(super) fn brace_list_sep(&mut self, what: &str) -> PResult<bool> {
        if self.eat(&TokenKind::Comma) {
            return Ok(!self.at(&TokenKind::RBrace));
        }
        if self.at(&TokenKind::RBrace) {
            return Ok(false);
        }
        if self.tok().nl_before && !self.at_eof() {
            return Ok(true);
        }
        Err(self.unexpected(&format!("`,`, a line break, or `}}` after the {what}")))
    }

    /// `: A, B` after a struct or enum name and its generic parameters: the interfaces the declaration implements
    /// with their derived or default methods (`spec/derives.md`). There is no trailing comma: the list ends at the
    /// first name not followed by `,`.
    pub(super) fn derives(&mut self) -> PResult<Vec<Type>> {
        let mut derives = Vec::new();
        if self.eat(&TokenKind::Colon) {
            loop {
                derives.push(self.ty()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
        }
        Ok(derives)
    }

    pub(super) fn field_list(&mut self) -> PResult<Vec<FieldDecl>> {
        self.open(&TokenKind::LBrace, true)?;
        let mut fields = Vec::new();
        if !self.at(&TokenKind::RBrace) {
            loop {
                let annotations = self.annotation_lists()?;
                let is_priv = self.eat(&TokenKind::Priv);
                let name = self.ident("a field name")?;
                self.expect(&TokenKind::Colon)?;
                let ty = self.ty()?;
                fields.push(FieldDecl { is_priv, name, ty, annotations });
                if !self.brace_list_sep("field")? {
                    break;
                }
            }
        }
        self.close(&TokenKind::RBrace)?;
        Ok(fields)
    }

    pub(super) fn struct_decl(&mut self, is_priv: bool, start: Span) -> PResult<StructDecl> {
        let is_union = matches!(self.kind(), TokenKind::Ident(word) if word == "union");
        if is_union {
            self.bump();
        } else {
            self.expect(&TokenKind::Struct)?;
        }
        let name = self.ident("a struct name")?;
        let generics = if self.at(&TokenKind::Lt) { self.generic_params()? } else { Vec::new() };
        let mut derives = self.derives()?;
        // `C` is a declaration layout marker, not a derived interface or a generic bound.
        // Lower it into the existing layout bit so all ABI checks and serialized ASTs stay unchanged.
        let mut repr_c = false;
        derives.retain(|ty| {
            let is_c = matches!(&ty.kind, TypeKind::Path(path)
                if path.len() == 1 && path[0].name.name == "C" && path[0].args.is_empty());
            if is_c {
                if repr_c {
                    self.diags.error(Code::UNSUPPORTED_REPR, ty.span, "duplicate `C` layout marker");
                }
                repr_c = true;
            }
            !is_c
        });
        let packed = self.record_packing(repr_c)?;
        if is_union && !repr_c {
            self.diags
                .error(Code::C_ABI, start, "a union requires the `: C` layout marker (CU1)")
                .label(start, "C representation is required");
        }
        if is_union && (!generics.is_empty() || !derives.is_empty() || packed.is_some()) {
            self.diags
                .error(Code::C_ABI, start, "a union has no type parameters, derives, or packed layout (CU1)")
                .label(start, "unsupported union declaration");
        }
        let fields = self.field_list()?;
        Ok(StructDecl {
            is_priv,
            annotations: Vec::new(),
            name,
            generics,
            repr_c,
            is_union,
            packed,
            derives,
            fields,
            span: start.to(self.prev_span()),
        })
    }

    /// Optional packing after the declaration's `C` marker (issue #1779).
    fn record_packing(&mut self, repr_c: bool) -> PResult<Option<u64>> {
        if !matches!(self.kind(), TokenKind::Ident(name) if name == "repr") {
            return Ok(None);
        }
        let start = self.bump().span;
        self.open(&TokenKind::LParen, false)?;
        let marker = self.ident("`packed`")?;
        // Consume legacy forms for one precise migration diagnostic instead of cascading syntax errors.
        let legacy = marker.name == "C";
        let packed_marker = if legacy && self.eat(&TokenKind::Comma) {
            Some(self.ident("`packed`")?)
        } else if legacy {
            None
        } else {
            Some(marker.clone())
        };
        let mut packed = None;
        if let Some(marker) = packed_marker {
            if marker.name != "packed" {
                self.diags.error(
                    Code::UNSUPPORTED_REPR,
                    marker.span,
                    "only `repr(packed)` or `repr(packed(N))` is supported",
                );
            }
            let mut n = 1;
            if self.eat(&TokenKind::LParen) {
                let TokenKind::Int(value) = self.kind().clone() else {
                    return Err(self.unexpected("a packing alignment"));
                };
                self.bump();
                n = u64::try_from(value).unwrap_or(0);
                self.expect(&TokenKind::RParen)?;
            }
            if n == 0 || !n.is_power_of_two() || n > 16 {
                self.diags
                    .error(Code::UNSUPPORTED_REPR, marker.span, "packed alignment must be 1, 2, 4, 8, or 16 (CU2)")
                    .label(marker.span, "invalid packing cap");
                n = 1;
            }
            if marker.name == "packed" {
                packed = Some(n);
            }
        }
        self.close(&TokenKind::RParen)?;
        if legacy {
            self.diags.error(Code::UNSUPPORTED_REPR, start, "`repr(C...)` was replaced by the `: C` layout marker; use `: C repr(packed)` or `: C repr(packed(N))` for packed records");
        } else if !repr_c && packed.is_some() {
            self.diags.error(Code::UNSUPPORTED_REPR, start, "record packing requires the `: C` layout marker");
        }
        Ok(packed)
    }

    pub(super) fn enum_decl(&mut self, is_priv: bool, start: Span) -> PResult<EnumDecl> {
        self.expect(&TokenKind::Enum)?;
        let name = self.ident("an enum name")?;
        let generics = if self.at(&TokenKind::Lt) { self.generic_params()? } else { Vec::new() };
        let derives = self.derives()?;
        self.open(&TokenKind::LBrace, true)?;
        let mut variants = Vec::new();
        if !self.at(&TokenKind::RBrace) {
            loop {
                let annotations = self.annotation_lists()?;
                let default_span = if matches!(self.kind(), TokenKind::Ident(w) if w == "default")
                    && self
                        .toks
                        .get(self.pos + 1)
                        .is_some_and(|t| matches!(t.kind, TokenKind::Ident(_)) && !t.nl_before)
                {
                    let span = self.span();
                    self.bump();
                    Some(span)
                } else {
                    None
                };
                let vname = self.ident("a variant name")?;
                let kind = self.variant_kind()?;
                variants.push(Variant { annotations, default_span, name: vname, kind });
                if !self.brace_list_sep("variant")? {
                    break;
                }
            }
        }
        self.close(&TokenKind::RBrace)?;
        Ok(EnumDecl {
            is_priv,
            annotations: Vec::new(),
            name,
            generics,
            derives,
            variants,
            span: start.to(self.prev_span()),
        })
    }

    /// The optional payload of a variant: `(Type, ...)` or `{ field: Type, ... }`. A `{` on a new line starts the
    /// next variant rather than a struct payload.
    fn variant_kind(&mut self) -> PResult<VariantKind> {
        if self.at(&TokenKind::LParen) {
            self.open(&TokenKind::LParen, false)?;
            let mut tys = Vec::new();
            while !self.at(&TokenKind::RParen) {
                tys.push(self.ty()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.close(&TokenKind::RParen)?;
            Ok(VariantKind::Tuple(tys))
        } else if self.at(&TokenKind::LBrace) && !self.tok().nl_before {
            Ok(VariantKind::Struct(self.field_list()?))
        } else {
            Ok(VariantKind::Unit)
        }
    }

    /// `error enum Name [generics] [: Iface, ...] { [Variant [from] "message", ...] }` (spec/errors.md, ERR1). The
    /// variant layout is the ordinary enum's; the message is a required string literal that may be interpolated
    /// and the optional contextual `from` comes between the payload and the message. Everything is lowered to an
    /// ordinary enum in `crate::error_item`, after this parser is done.
    pub(super) fn error_enum_decl(&mut self, is_priv: bool, start: Span) -> PResult<ErrorEnumDecl> {
        self.expect(&TokenKind::Error)?;
        self.expect(&TokenKind::Enum)?;
        let name = self.ident("an error enum name")?;
        let generics = if self.at(&TokenKind::Lt) { self.generic_params()? } else { Vec::new() };
        let derives = self.derives()?;
        self.open(&TokenKind::LBrace, true)?;
        let mut variants = Vec::new();
        if !self.at(&TokenKind::RBrace) {
            loop {
                let vname = self.ident("a variant name")?;
                let kind = self.variant_kind()?;
                let from = if matches!(self.kind(), TokenKind::Ident(word) if word == "from") {
                    let span = self.span();
                    self.bump();
                    Some(span)
                } else {
                    None
                };
                let (message, message_span) = match self.kind().clone() {
                    TokenKind::Str(text) => {
                        let span = self.span();
                        self.bump();
                        (vec![InterpPart::Lit(text)], span)
                    }
                    TokenKind::Interp(pieces) => {
                        let span = self.span();
                        self.bump();
                        (self.interp_parts(pieces), span)
                    }
                    _ => return Err(self.unexpected("a message string")),
                };
                variants.push(ErrorVariant { name: vname, kind, from, message, message_span });
                if !self.brace_list_sep("error variant")? {
                    break;
                }
            }
        }
        self.close(&TokenKind::RBrace)?;
        Ok(ErrorEnumDecl { is_priv, name, generics, derives, variants, span: start.to(self.prev_span()) })
    }

    pub(super) fn type_alias(&mut self, is_priv: bool, start: Span) -> PResult<TypeAliasDecl> {
        self.expect(&TokenKind::Type)?;
        let name = self.ident("a type name")?;
        let generics = if self.at(&TokenKind::Lt) { self.generic_params()? } else { Vec::new() };
        self.expect(&TokenKind::Eq)?;
        let ty = self.ty()?;
        Ok(TypeAliasDecl { is_priv, name, generics, ty, span: start.to(self.prev_span()) })
    }

    /// `type Name = Type`: the binding of an interface's associated type (`spec/associated-types.md`, AT2).
    fn assoc_binding(&mut self) -> PResult<AssocBinding> {
        let at = self.span();
        self.bump(); // `type`
        let name = self.ident("an associated type name")?;
        self.expect(&TokenKind::Eq)?;
        let ty = self.ty()?;
        Ok(AssocBinding { name, ty, span: at.to(self.prev_span()) })
    }

    /// `const NAME: Type = expr`, or `const NAME: Type` in an interface (`body_optional`): an associated constant
    /// (`spec/associated-types.md`, AT8), held as a function with no parameters whose body is the initializer.
    fn assoc_const(&mut self, is_priv: bool, start: Span, body_optional: bool) -> PResult<(FnDecl, bool)> {
        self.expect(&TokenKind::Const)?;
        let name = self.member_name("a constant name")?;
        self.expect(&TokenKind::Colon)?;
        let ret = Some(self.ty()?);
        let (body, has_body) = if self.eat(&TokenKind::Eq) {
            let value = self.expr()?;
            let span = value.span;
            (Block { stmts: vec![Stmt::Expr(value)], span }, true)
        } else if body_optional {
            (Block { stmts: Vec::new(), span: start.to(self.prev_span()) }, false)
        } else {
            return Err(self.unexpected("`=` and the constant's value"));
        };
        let decl = FnDecl {
            is_priv,
            is_unsafe: false,
            is_blocking: false,
            name,
            generics: Vec::new(),
            params: Vec::new(),
            is_vararg: false,
            ret,
            where_clause: Vec::new(),
            body: body.into(),
            has_body,
            is_const: true,
            preds: Vec::new(),
            annotations: Vec::new(),
            span: start.to(self.prev_span()),
        };
        Ok((decl, has_body))
    }

    pub(super) fn impl_block(&mut self, start: Span) -> PResult<ImplBlock> {
        let ty = self.ty()?;
        let interface = if self.eat(&TokenKind::Colon) { Some(self.ty()?) } else { None };
        let where_clause = if self.at(&TokenKind::Where) { self.where_clause()? } else { Vec::new() };
        self.open(&TokenKind::LBrace, true)?;
        let mut assoc = Vec::new();
        let mut methods = Vec::new();
        while !self.at(&TokenKind::RBrace) {
            if self.at_eof() {
                return Err(self.unexpected("`}`"));
            }
            // `type Name = Type`: the binding of an interface's associated type
            // (`spec/associated-types.md`, AT2).
            if self.at(&TokenKind::Type) {
                assoc.push(self.assoc_binding()?);
                continue;
            }
            let fn_start = self.span();
            let method_annotations = self.annotation_lists()?;
            let is_priv = self.eat(&TokenKind::Priv);
            if self.at(&TokenKind::Const) {
                methods.push(self.assoc_const(is_priv, fn_start, false)?.0);
                continue;
            }
            if !matches!(self.kind(), TokenKind::Fn | TokenKind::Unsafe) {
                return Err(self.unexpected("a method, an associated constant, or an associated type binding"));
            }
            let mut m = self.member_fn_decl(is_priv, fn_start)?;
            m.annotations = method_annotations;
            methods.push(m);
        }
        self.close(&TokenKind::RBrace)?;
        Ok(ImplBlock {
            is_unsafe: false,
            ty,
            interface,
            where_clause,
            assoc,
            methods,
            span: start.to(self.prev_span()),
        })
    }

    /// `#[...] test "name" [(params)] { ... }` or deprecated `test "name" [attrs] { ... }`.
    pub(super) fn test_decl(&mut self, annotations: Vec<Annotation>) -> PResult<TestDecl> {
        let start = annotations.first().map(|a| a.span).unwrap_or_else(|| self.span());
        self.bump(); // `test`
        let name = match self.kind().clone() {
            TokenKind::Str(name) => {
                self.bump();
                name
            }
            _ => return Err(self.unexpected("a test name string")),
        };
        let name_span = self.prev_span();
        let (attrs, legacy_attrs_span) = self.test_attrs()?;
        let mut params = Vec::new();
        if self.at(&TokenKind::LParen) {
            self.open(&TokenKind::LParen, false)?;
            while !self.at(&TokenKind::RParen) {
                params.push(self.param()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.close(&TokenKind::RParen)?;
        }
        let body = self.block()?;
        let body_span = body.span;
        self.bodies.push(body_span);
        let index = self.test_count;
        self.test_count += 1;
        let span = start.to(body_span);

        let path = |name: &str, args: Vec<Type>| Type {
            kind: TypeKind::Path(vec![PathSegment { name: Ident { name: name.to_string(), span }, args }]),
            span,
        };
        let ret = path("Result", vec![Type { kind: TypeKind::Unit, span }]);
        let unit = Expr { kind: ExprKind::Unit, span };
        let result =
            Expr { kind: ExprKind::Name { name: Ident { name: "Result".to_string(), span }, args: Vec::new() }, span };
        let ok = Expr { kind: ExprKind::Field(Box::new(result), Ident { name: "Ok".to_string(), span }), span };
        let tail = Expr {
            kind: ExprKind::Call(
                Box::new(ok),
                vec![Arg { name: None, mut_marker: false, synthetic: true, mut_span: None, expr: unit }],
            ),
            span: body_span,
        };
        let mut stmts = body.stmts;
        stmts.push(Stmt::Expr(tail));
        let func = FnDecl {
            is_priv: true,
            is_unsafe: false,
            is_blocking: false,
            name: Ident { name: format!("__carrot_test_{index}"), span: name_span },
            generics: Vec::new(),
            params: params.clone(),
            is_vararg: false,
            ret: Some(ret),
            where_clause: Vec::new(),
            body: Block { stmts, span: body_span }.into(),
            has_body: true,
            is_const: false,
            preds: Vec::new(),
            annotations: Vec::new(),
            span,
        };
        // `crate::error_item::wrap_test_failures` splits the function above into the body
        // (`__carrot_test_N_body`) and the wrapper that prints the error, so this second declaration is filled in
        // there; the parser has only one block and cannot duplicate it.
        let body_func = FnDecl {
            is_priv: true,
            is_unsafe: false,
            is_blocking: false,
            name: Ident { name: format!("__carrot_test_{index}_body"), span: name_span },
            generics: Vec::new(),
            params: Vec::new(),
            is_vararg: false,
            ret: None,
            where_clause: Vec::new(),
            body: Block { stmts: Vec::new(), span: body_span }.into(),
            has_body: true,
            is_const: false,
            preds: Vec::new(),
            annotations: Vec::new(),
            span,
        };
        Ok(TestDecl { name, name_span, annotations, attrs, legacy_attrs_span, params, func, body_func, span })
    }

    /// `#[...] group "name" { ... }`: a nested test group (issue #1228).
    pub(super) fn group_decl(&mut self, annotations: Vec<Annotation>) -> PResult<TestGroupDecl> {
        let start = annotations.first().map(|a| a.span).unwrap_or_else(|| self.span());
        self.bump(); // `group`
        let name = match self.kind().clone() {
            TokenKind::Str(name) => {
                self.bump();
                name
            }
            _ => return Err(self.unexpected("a group name string")),
        };
        let name_span = self.prev_span();
        self.open(&TokenKind::LBrace, true)?;
        let mut tests = Vec::new();
        let mut groups = Vec::new();
        let mut items = Vec::new();
        let mut uses = Vec::new();
        while !self.at(&TokenKind::RBrace) {
            if self.at_eof() {
                return Err(self.unexpected("`}`"));
            }
            if self.at(&TokenKind::Use) || self.at_priv_use() {
                let is_priv = self.at_priv_use();
                uses.push(self.use_decl(is_priv)?);
                continue;
            }
            let item_start = self.span();
            let member_annotations = self.annotation_lists()?;
            if self.at_test_item() {
                tests.push(self.test_decl(member_annotations)?);
                continue;
            }
            if self.at_group_item() {
                groups.push(self.group_decl(member_annotations)?);
                continue;
            }
            if let Some(item) = self.item_with_annotations(item_start, member_annotations)? {
                items.push(item);
            }
        }
        let close = self.close(&TokenKind::RBrace)?;
        Ok(TestGroupDecl { name, name_span, annotations, tests, groups, items, uses, span: start.to(close.span) })
    }

    /// The optional legacy attribute list of a test item: `[ignore, timeout(500), should_panic("boom")]`.
    fn test_attrs(&mut self) -> PResult<(Vec<TestAttr>, Option<Span>)> {
        let mut attrs = Vec::new();
        if !self.at(&TokenKind::LBracket) {
            return Ok((attrs, None));
        }
        let open_span = self.span();
        self.open(&TokenKind::LBracket, true)?;
        while !self.at(&TokenKind::RBracket) {
            let name = self.ident("a test attribute")?;
            let value = if self.eat(&TokenKind::LParen) {
                let value = match self.kind().clone() {
                    TokenKind::Int(n) => {
                        self.bump();
                        TestAttrValue::Int(n)
                    }
                    TokenKind::Str(s) => {
                        self.bump();
                        TestAttrValue::Str(s)
                    }
                    _ => return Err(self.unexpected("an integer or a string")),
                };
                self.close(&TokenKind::RParen)?;
                Some(value)
            } else {
                None
            };
            attrs.push(TestAttr { name, value });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        let close = self.close(&TokenKind::RBracket)?;
        Ok((attrs, Some(open_span.to(close.span))))
    }

    /// `bench "name" { ... }` (`spec/bench.md`, BN1). The bench is compiled as a private function with no parameters
    /// that returns nothing; one call of that function is one iteration of the measurement. Benchmarks take no
    /// attributes in this stage, so the block must follow the name directly. Like a test, a bench is kept out of
    /// `File.items` and only `carrot bench` declares and checks it.
    pub(super) fn bench_decl(&mut self) -> PResult<BenchDecl> {
        let start = self.span();
        self.bump(); // `bench`
        let name = match self.kind().clone() {
            TokenKind::Str(name) => {
                self.bump();
                name
            }
            _ => return Err(self.unexpected("a bench name string")),
        };
        let name_span = self.prev_span();
        let body = self.block()?;
        let body_span = body.span;
        self.bodies.push(body_span);
        let index = self.bench_count;
        self.bench_count += 1;
        let span = start.to(body_span);
        // The function returns nothing, so a unit tail is appended: the body's last expression statement may be
        // any value (the natural place for `black_box(x)` to end a measurement), and the block still returns `()`
        // the way a test's block returns `Ok(())`.
        let mut stmts = body.stmts;
        stmts.push(Stmt::Expr(Expr { kind: ExprKind::Unit, span: body_span }));
        let func = FnDecl {
            is_priv: true,
            is_unsafe: false,
            is_blocking: false,
            name: Ident { name: format!("__carrot_bench_{index}"), span: name_span },
            generics: Vec::new(),
            params: Vec::new(),
            is_vararg: false,
            ret: None,
            where_clause: Vec::new(),
            body: Block { stmts, span: body_span }.into(),
            has_body: true,
            is_const: false,
            preds: Vec::new(),
            annotations: Vec::new(),
            span,
        };
        Ok(BenchDecl { name, name_span, func, span })
    }

    /// `fuzz name(data: [u8]) { ... }` (`spec/fuzz.md`, FZ1): a fuzz target, parsed like a function after the
    /// keyword and compiled as the private function `__carrot_fuzz_<name>`. The parser accepts any signature so
    /// that sema can say what is wrong with it (E0173). Like a test, a fuzz target is kept out of `File.items`:
    /// `carrot fuzz` and `carrot test` declare it, and every other build strips it.
    pub(super) fn fuzz_decl(&mut self) -> PResult<FuzzDecl> {
        let start = self.span();
        self.bump(); // `fuzz`
        let name = self.ident("a fuzz target name")?;
        let generics = if self.at(&TokenKind::Lt) { self.generic_params()? } else { Vec::new() };
        let target = Ident { name: format!("__carrot_fuzz_{}", name.name), span: name.span };
        let (func, _) = self.fn_rest(true, false, false, start, target, generics, false)?;
        let span = func.span;
        Ok(FuzzDecl { name: name.name, name_span: name.span, func, span })
    }

    pub(super) fn interface_decl(&mut self, is_priv: bool, start: Span) -> PResult<InterfaceDecl> {
        self.expect(&TokenKind::Interface)?;
        let name = self.ident("an interface name")?;
        let generics = if self.at(&TokenKind::Lt) { self.generic_params()? } else { Vec::new() };
        let requires = if matches!(self.kind(), TokenKind::Ident(n) if n == "requires") {
            self.bump();
            self.bounds()?
        } else {
            Vec::new()
        };
        self.open(&TokenKind::LBrace, true)?;
        let mut associated = Vec::new();
        let mut methods = Vec::new();
        while !self.at(&TokenKind::RBrace) {
            if self.at_eof() {
                return Err(self.unexpected("`}`"));
            }
            // `type Name` or `type Name: Bound + Bound`: an associated type (`spec/associated-types.md`, AT1). It
            // takes no default, so `type Name = Ty` is rejected here.
            if self.at(&TokenKind::Type) {
                let at = self.span();
                self.bump();
                let name = self.ident("an associated type name")?;
                let bounds = if self.eat(&TokenKind::Colon) { self.bounds()? } else { Vec::new() };
                if self.at(&TokenKind::Eq) {
                    let bad = self.span();
                    self.bump();
                    let _ = self.ty()?;
                    self.diags.error(
                        Code::SYNTAX,
                        bad,
                        "an associated type takes no default; write `type Name` (or `type Name: Bound`) and bind it \
                         in each implementation (`type Name = Type`)",
                    );
                    continue;
                }
                associated.push(AssocTypeDecl { span: at.to(self.prev_span()), name, bounds });
                continue;
            }
            let fn_start = self.span();
            let is_priv = self.eat(&TokenKind::Priv);
            if self.at(&TokenKind::Const) {
                let (decl, has_body) = self.assoc_const(is_priv, fn_start, true)?;
                methods.push(InterfaceFn { decl, has_body });
                continue;
            }
            if !matches!(self.kind(), TokenKind::Fn | TokenKind::Unsafe) {
                return Err(self.unexpected("a method, an associated constant, or an associated type"));
            }
            let (decl, has_body) = self.fn_decl_opt(is_priv, fn_start, true, false, true)?;
            methods.push(InterfaceFn { decl, has_body });
        }
        self.close(&TokenKind::RBrace)?;
        Ok(InterfaceDecl {
            is_priv,
            annotations: Vec::new(),
            name,
            generics,
            requires,
            associated,
            methods,
            span: start.to(self.prev_span()),
        })
    }

    /// Whether the `fn` (or `unsafe fn`) at the current position is an extension method (`crate::lookahead`).
    fn extension_ahead(&self) -> bool {
        crate::lookahead::extension_ahead(&self.toks, self.pos)
    }

    /// The token index just past the `>` that closes the generic list opening at `start`.
    fn generic_list_end(&self, start: usize) -> Option<usize> {
        crate::lookahead::generic_list_end(&self.toks, start)
    }

    /// `fn Type.name(self, ...) { ... }`: the receiver type, then the method name and an ordinary function
    /// signature. The receiver declares the type parameters it needs (`fn List<T>.sum(self)`); a `<...>` after
    /// the method name is the method's own generic parameter list. A slice receiver is written as a type:
    /// `fn [T].first(self)`.
    pub(super) fn extension_decl(&mut self, is_priv: bool, start: Span) -> PResult<ExtensionDecl> {
        let is_unsafe = self.eat(&TokenKind::Unsafe);
        self.expect(&TokenKind::Fn)?;
        let recv_start = self.span();
        // A slice receiver: `fn [T].name(...)`.
        if self.at(&TokenKind::LBracket) {
            let recv = self.ty()?;
            self.expect(&TokenKind::Dot)?;
            let name = self.ident("a method name")?;
            let generics = if self.at(&TokenKind::Lt) { self.generic_params()? } else { Vec::new() };
            let (func, _) = self.fn_rest(is_priv, is_unsafe, false, start, name, generics, true)?;
            return Ok(ExtensionDecl { recv, func });
        }
        let mut segments: Vec<PathSegment> = Vec::new();
        let (name, generics) = loop {
            let name = self.ident("a type name")?;
            if self.at(&TokenKind::Lt) {
                let receiver_args = self
                    .generic_list_end(self.pos)
                    .is_some_and(|end| matches!(self.toks.get(end).map(|t| &t.kind), Some(TokenKind::Dot)));
                if receiver_args {
                    segments.push(self.path_segment_args(name)?);
                    self.expect(&TokenKind::Dot)?;
                    continue;
                }
                break (name, self.generic_params()?);
            }
            if self.eat(&TokenKind::Dot) {
                segments.push(PathSegment { name, args: Vec::new() });
                continue;
            }
            break (name, Vec::new());
        };
        let recv_span = {
            let last = segments.last().expect("an extension method has a receiver type");
            recv_start.to(last.name.span)
        };
        let recv = Type { kind: TypeKind::Path(segments), span: recv_span };
        let (func, _) = self.fn_rest(is_priv, is_unsafe, false, start, name, generics, true)?;
        Ok(ExtensionDecl { recv, func })
    }

    pub(super) fn fn_decl(&mut self, is_priv: bool, start: Span) -> PResult<FnDecl> {
        Ok(self.fn_decl_opt(is_priv, start, true, false, false)?.0)
    }

    /// A method of an `impl` block or a `derive` body: a function whose name may be a member name (issue #933).
    pub(super) fn member_fn_decl(&mut self, is_priv: bool, start: Span) -> PResult<FnDecl> {
        Ok(self.fn_decl_opt(is_priv, start, false, false, true)?.0)
    }

    /// A function. With `body_optional`, a signature without a body is accepted (an interface method); the flag
    /// says whether a body was present. `is_blocking` carries the `blocking` marker of an `extern` declaration.
    /// With `member`, the name may be a member name (`member_name`), as a method of an impl block or an interface.
    pub(super) fn fn_decl_opt(
        &mut self,
        is_priv: bool,
        start: Span,
        body_optional: bool,
        is_blocking: bool,
        member: bool,
    ) -> PResult<(FnDecl, bool)> {
        let is_unsafe = self.eat(&TokenKind::Unsafe);
        self.expect(&TokenKind::Fn)?;
        let name = if member { self.member_name("a method name")? } else { self.ident("a function name")? };
        let generics = if self.at(&TokenKind::Lt) { self.generic_params()? } else { Vec::new() };
        self.fn_rest(is_priv, is_unsafe, is_blocking, start, name, generics, body_optional)
    }

    /// The rest of a function after `fn name [generics]`: parameters, return type, bounds, and body. An
    /// extension method shares it with an ordinary function.
    #[allow(clippy::too_many_arguments)]
    fn fn_rest(
        &mut self,
        is_priv: bool,
        is_unsafe: bool,
        is_blocking: bool,
        start: Span,
        name: Ident,
        mut generics: Vec<GenericParam>,
        body_optional: bool,
    ) -> PResult<(FnDecl, bool)> {
        self.open(&TokenKind::LParen, false)?;
        let mut params = Vec::new();
        let mut is_vararg = false;
        while !self.at(&TokenKind::RParen) {
            if self.at(&TokenKind::DotDotDot) {
                self.bump();
                is_vararg = true;
                break;
            }
            params.push(self.param()?);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.close(&TokenKind::RParen)?;
        generics = self.desugar_impl_params(generics, &mut params);
        let ret = if self.eat(&TokenKind::Colon) { Some(self.ty()?) } else { None };
        let (where_clause, preds) =
            if self.at(&TokenKind::Where) { self.where_clause_with_preds(true)? } else { (Vec::new(), Vec::new()) };
        if body_optional && !self.at(&TokenKind::LBrace) {
            let span = start.to(self.prev_span());
            let body = Block { stmts: Vec::new(), span };
            return Ok((
                FnDecl {
                    is_priv,
                    is_unsafe,
                    is_blocking,
                    name,
                    generics,
                    params,
                    is_vararg,
                    ret,
                    where_clause,
                    body: body.into(),
                    has_body: false,
                    is_const: false,
                    preds,
                    annotations: Vec::new(),
                    span,
                },
                false,
            ));
        }
        let body = self.block()?;
        self.bodies.push(body.span);
        let span = start.to(body.span);
        Ok((
            FnDecl {
                is_priv,
                is_unsafe,
                is_blocking,
                name,
                generics,
                params,
                is_vararg,
                ret,
                where_clause,
                body: body.into(),
                has_body: true,
                is_const: false,
                preds,
                annotations: Vec::new(),
                span,
            },
            true,
        ))
    }

    /// Whether the next tokens are `static` followed by `mut` or a name, which is a static declaration (GL2). A
    /// `static` followed by anything else is an ordinary name, so `static: Interface { }` is still an impl block.
    pub(super) fn at_static_decl(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(word) if word == "static")
            && matches!(self.nth_kind(1), TokenKind::Mut | TokenKind::Ident(_))
    }

    /// A `static` in a function body is E0302: statics are module items (`spec/globals.md`, GL1). It is read as a
    /// `let`, so the rest of the body still parses.
    pub(super) fn static_in_body(&mut self) -> Span {
        let span = self.span();
        self.diags.error(
            Code::STATIC_ITEM,
            span,
            "a `static` is a module item: declare it at module scope, not in a function body (`spec/globals.md`, GL1)",
        );
        self.static_keyword();
        span
    }

    /// Consumes the `static` keyword and an optional `mut`, and says which declaration follows (`spec/globals.md`).
    pub(super) fn static_keyword(&mut self) -> ConstKind {
        self.bump();
        if self.eat(&TokenKind::Mut) { ConstKind::StaticMut } else { ConstKind::Static }
    }

    /// `const assert(`: a compile-time assertion, not a constant named `assert` (`spec/const-eval.md`, CE13).
    pub(super) fn at_const_assert(&self) -> bool {
        self.at(&TokenKind::Const)
            && matches!(self.nth_kind(1), TokenKind::Ident(name) if name == "assert")
            && matches!(self.nth_kind(2), TokenKind::LParen)
    }

    /// `const assert(cond)` or `const assert(cond, "message")`, as an item or a statement.
    pub(super) fn const_assert(&mut self) -> PResult<ConstAssert> {
        let start = self.expect(&TokenKind::Const)?.span;
        self.bump();
        self.open(&TokenKind::LParen, false)?;
        let cond = self.expr()?;
        let mut message = None;
        if self.eat(&TokenKind::Comma) && !self.at(&TokenKind::RParen) {
            let span = self.span();
            match self.kind().clone() {
                TokenKind::Str(text) => {
                    self.bump();
                    message = Some((text, span));
                }
                _ => {
                    self.diags.error(
                        Code::SYNTAX,
                        span,
                        "the message of `const assert` is a string literal (`spec/const-eval.md`, CE13)",
                    );
                    self.expr()?;
                }
            }
            self.eat(&TokenKind::Comma);
        }
        let close = self.close(&TokenKind::RParen)?;
        Ok(ConstAssert { cond, message, span: start.to(close.span) })
    }

    pub(super) fn const_decl(&mut self, is_priv: bool, start: Span) -> PResult<ConstDecl> {
        self.expect(&TokenKind::Const)?;
        self.named_const(is_priv, start, ConstKind::Const)
    }

    /// `name: Type = value`, the rest of a constant or static declaration after its keyword.
    fn named_const(&mut self, is_priv: bool, start: Span, kind: ConstKind) -> PResult<ConstDecl> {
        let name = self.ident("a constant name")?;
        self.expect(&TokenKind::Colon)?;
        let ty = self.ty()?;
        self.expect(&TokenKind::Eq)?;
        let value = self.expr()?;
        let span = start.to(value.span);
        Ok(ConstDecl { is_priv, kind, name, ty, value, span })
    }

    /// Whether the `&` at the cursor starts `&self` or `&mut self`.
    fn receiver_ref_ahead(&self) -> bool {
        match self.nth_kind(1) {
            TokenKind::SelfValue => true,
            TokenKind::Mut => matches!(self.nth_kind(2), TokenKind::SelfValue),
            _ => false,
        }
    }

    pub(super) fn param(&mut self) -> PResult<Param> {
        let start = self.span();
        let annotations = self.annotation_lists()?;
        // `&self` and `&mut self` (BP4): the receiver spellings of edition 2027. The parser accepts them in every
        // edition; the checker reports one where the edition does not have it.
        let convention_start = self.span();
        let convention = if self.at(&TokenKind::Amp) && self.receiver_ref_ahead() {
            self.bump();
            if self.eat(&TokenKind::Mut) { Convention::RefMut } else { Convention::Ref }
        } else if self.eat(&TokenKind::Mut) {
            Convention::Mut
        } else if self.eat(&TokenKind::Own) {
            Convention::Own
        } else {
            Convention::Read
        };
        let convention_span = if convention == Convention::Read {
            Span::new(convention_start.file, convention_start.lo, convention_start.lo)
        } else {
            convention_start.to(self.prev_span())
        };
        if self.eat(&TokenKind::SelfValue) {
            return Ok(Param {
                annotations,
                convention,
                convention_span,
                kind: ParamKind::SelfParam,
                default: None,
                span: start.to(self.prev_span()),
            });
        }
        let name = self.ident("a parameter name")?;
        self.expect(&TokenKind::Colon)?;
        let ty = self.ty()?;
        // `name: Type = expr`: a default argument (spec/arguments.md, AG1).
        let default = if self.eat(&TokenKind::Eq) { Some(self.expr()?) } else { None };
        Ok(Param {
            annotations,
            convention,
            convention_span,
            kind: ParamKind::Named { name, ty },
            default,
            span: start.to(self.prev_span()),
        })
    }

    /// `impl Interface` in a parameter is sugar for one hidden type parameter with that interface as its bound
    /// (spec/existentials.md, AN4). The parameter's type becomes a path to the hidden parameter, so inference,
    /// monomorphization, and the bound checks are the ordinary generic ones. A hidden name never collides with a
    /// written type parameter. An `impl` outside a parameter is left for the checker (E0201).
    fn desugar_impl_params(&mut self, mut generics: Vec<GenericParam>, params: &mut [Param]) -> Vec<GenericParam> {
        for p in params {
            let ParamKind::Named { ty, .. } = &mut p.kind else { continue };
            // `x: &impl Interface` (edition 2027's borrowed spelling) is the same sugar under the reference.
            let ty = match &mut ty.kind {
                TypeKind::Ref { ty: inner, .. } if matches!(inner.kind, TypeKind::Impl(_)) => &mut **inner,
                _ => ty,
            };
            if !matches!(ty.kind, TypeKind::Impl(_)) {
                continue;
            }
            let span = ty.span;
            let TypeKind::Impl(inner) = std::mem::replace(&mut ty.kind, TypeKind::Unit) else {
                unreachable!("just matched")
            };
            let mut index = 0;
            let name = loop {
                let candidate = format!("impl{index}");
                if !generics.iter().any(|g| g.name.name == candidate) {
                    break candidate;
                }
                index += 1;
            };
            let name = Ident { name, span };
            ty.kind = TypeKind::Path(vec![PathSegment { name: name.clone(), args: Vec::new() }]);
            generics.push(GenericParam { name, bounds: vec![*inner], const_ty: None, default: None, hidden: true });
        }
        generics
    }

    pub(super) fn generic_params(&mut self) -> PResult<Vec<GenericParam>> {
        self.open(&TokenKind::Lt, false)?;
        let mut params = Vec::new();
        loop {
            if self.eat_closing_angle() {
                break;
            }
            // `const N: usize`: a const generic parameter (`spec/const-generics.md`, CG1). A default parses so
            // that `const N: usize = 4` reaches the checker, which reports E0271: a const parameter takes a
            // value, not a type (`spec/allocators.md`, AL5).
            if self.at(&TokenKind::Const) {
                self.bump();
                let name = self.ident("a const generic parameter name")?;
                self.expect(&TokenKind::Colon)?;
                let ty = self.ty()?;
                let default = if self.eat(&TokenKind::Eq) { Some(self.generic_arg()?) } else { None };
                params.push(GenericParam { name, bounds: Vec::new(), const_ty: Some(ty), default, hidden: false });
            } else {
                let name = self.ident("a generic parameter name")?;
                let bounds = if self.eat(&TokenKind::Colon) { self.bounds()? } else { Vec::new() };
                // `A: Allocator = Global`: a default for an omitted type argument (`spec/allocators.md`, AL5).
                let default = if self.eat(&TokenKind::Eq) { Some(self.ty()?) } else { None };
                params.push(GenericParam { name, bounds, const_ty: None, default, hidden: false });
            }
            if !self.eat(&TokenKind::Comma) {
                if !self.eat_closing_angle() {
                    return Err(self.unexpected("`,` or `>`"));
                }
                break;
            }
        }
        self.nl_stack.pop();
        Ok(params)
    }

    pub(super) fn bounds(&mut self) -> PResult<Vec<Type>> {
        let mut bounds = vec![self.ty()?];
        while self.eat(&TokenKind::Plus) {
            bounds.push(self.ty()?);
        }
        Ok(bounds)
    }

    pub(super) fn where_clause(&mut self) -> PResult<Vec<WherePred>> {
        Ok(self.where_clause_with_preds(false)?.0)
    }

    /// A `where` clause: bounds (`T: Bound`), and, on a function (`allow_preds`), `bool` const predicates such as
    /// `valid_route(PATH)`, `!empty(S)`, or `{ N > 0 }` (`spec/const-generics.md`, CG11). A predicate starts with
    /// `{`, `!`, or a path followed by `(`, none of which can start a bound.
    fn where_clause_with_preds(&mut self, allow_preds: bool) -> PResult<(Vec<WherePred>, Vec<Expr>)> {
        self.expect(&TokenKind::Where)?;
        let mut bounds_list = Vec::new();
        let mut preds = Vec::new();
        loop {
            if crate::lookahead::where_predicate_ahead(&self.toks, self.pos) {
                let pred = self.expr_r(super::Restriction::NoStructLiteral)?;
                if allow_preds {
                    preds.push(pred);
                } else {
                    self.diags.error(
                        Code::SYNTAX,
                        pred.span,
                        "a `where` predicate is allowed only on a function: it is checked at each call",
                    );
                }
            } else {
                let ty = self.ty()?;
                self.expect(&TokenKind::Colon)?;
                let bounds = self.bounds()?;
                bounds_list.push(WherePred { ty, bounds });
            }
            if !self.eat(&TokenKind::Comma) || self.at(&TokenKind::LBrace) {
                break;
            }
        }
        Ok((bounds_list, preds))
    }
}
