//! What one file declares and how it is spelled, read from its syntax tree and its tokens (`spec/lsp.md`, LS8): the
//! items with their names and spans, the `use` declarations, and the tokens. Outlines, folding, completion, and the
//! name-based parts of navigation read this; the typed answers come from the analysis.

use carrot_diag::{Diagnostics, FileId, Span};
use carrot_syntax::ast::{self, Item as AstItem};
use carrot_syntax::docs;
use carrot_syntax::lexer;
use carrot_syntax::token::{InterpPiece, Token, TokenKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Function,
    /// A method of an inherent or interface `impl` block, or an extension method.
    Method,
    Struct,
    Enum,
    Variant,
    Field,
    Interface,
    /// A method an interface declares.
    InterfaceMethod,
    Const,
    Alias,
    Test,
    /// `Type { ... }` or `Type: Interface { ... }`.
    Impl,
    Annotation,
    /// A C function declared in a `c` block.
    ExternFn,
}

impl Kind {
    /// Whether the item names a type.
    pub fn is_type(self) -> bool {
        matches!(self, Kind::Struct | Kind::Enum | Kind::Interface | Kind::Alias)
    }

    /// Whether the item is callable.
    pub fn is_function(self) -> bool {
        matches!(self, Kind::Function | Kind::Method | Kind::InterfaceMethod | Kind::ExternFn)
    }
}

/// One declaration of the file.
#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub kind: Kind,
    /// The name as written.
    pub name_span: (u32, u32),
    /// The whole declaration.
    pub span: (u32, u32),
    /// The item this one is declared in: the struct of a field, the enum of a variant, the `impl` block or
    /// interface of a method.
    pub parent: Option<usize>,
    /// The type a method, field, or variant belongs to.
    pub owner: Option<String>,
    /// The interface an `impl` block (or a method in it) implements.
    pub interface: Option<String>,
    /// The interfaces an interface requires.
    pub requires: Vec<String>,
    /// The declaration as written, without its body: `fn add(a: i32, b: i32): i32`, `struct Rect`.
    pub detail: String,
    /// The `///` documentation above the declaration.
    pub docs: Option<String>,
    /// For a function or method: the byte range of its body block.
    pub body: Option<(u32, u32)>,
    /// An item marked `priv`, which other packages cannot name.
    pub is_priv: bool,
    /// For an annotation: what its declaration says about where it goes, with what, and its fields.
    pub annotation: Option<Box<AnnotationMeta>>,
    /// A field of an annotation's value, which a struct of the same name does not have.
    pub of_annotation: bool,
}

/// What an `annotation` declaration says (`spec/reflection.md`, RFL16).
#[derive(Clone, Debug, Default)]
pub struct AnnotationMeta {
    /// The `on` list; empty allows every position.
    pub targets: Vec<String>,
    pub requires: Vec<String>,
    pub conflicts: Vec<String>,
    /// The fields in declaration order; a required one's detail ends with ` (required)`.
    pub fields: Vec<Item>,
}

/// A generic parameter in scope, with the bounds written for it.
#[derive(Clone, Debug, PartialEq)]
pub struct GenericParam {
    pub name: String,
    /// Each bound's interface name (`Iterator` for `Iterator<i32>`, `Display` for `fmt.Display`) and the span of its
    /// spelling.
    pub bounds: Vec<(String, (u32, u32))>,
}

/// A `use` declaration.
#[derive(Clone, Debug)]
pub struct Use {
    /// The module or item path.
    pub path: Vec<(String, (u32, u32))>,
    /// The names of a `.{...}` list.
    pub items: Vec<(String, (u32, u32))>,
    pub alias: Option<(String, (u32, u32))>,
    /// `priv use`: a package's root module does not re-export the names, as it does a plain `use`'s.
    pub is_priv: bool,
    pub span: (u32, u32),
}

/// A token, reduced to what the server looks at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tk {
    Ident(String),
    Keyword(&'static str),
    /// `self`.
    SelfValue,
    /// `Self`.
    SelfType,
    Str,
    Num,
    Dot,
    Comma,
    Colon,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Lt,
    Gt,
    Hash,
    Other,
}

#[derive(Clone, Debug)]
pub struct Tok {
    pub kind: Tk,
    pub lo: u32,
    pub hi: u32,
}

impl Tok {
    pub fn ident(&self) -> Option<&str> {
        match &self.kind {
            Tk::Ident(name) => Some(name),
            _ => None,
        }
    }
}

/// Everything the server reads from one file's syntax.
#[derive(Clone, Default)]
pub struct FileIndex {
    pub items: Vec<Item>,
    pub uses: Vec<Use>,
    /// Every token in source order, the tokens inside `{...}` placeholders of strings included (after the string
    /// token itself).
    pub tokens: Vec<Tok>,
}

/// The keywords the lexer knows, as source spells them.
pub const KEYWORDS: &[&str] = &[
    "any",
    "as",
    "break",
    "const",
    "continue",
    "else",
    "enum",
    "error",
    "extern",
    "false",
    "fn",
    "for",
    "if",
    "impl",
    "in",
    "interface",
    "let",
    "loop",
    "match",
    "mut",
    "orelse",
    "own",
    "priv",
    "return",
    "self",
    "Self",
    "struct",
    "true",
    "type",
    "unsafe",
    "use",
    "where",
    "while",
];

/// Whether `name` is a valid identifier that is not a keyword: what a rename accepts.
pub fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else { return false };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name != "_"
        && !KEYWORDS.contains(&name)
}

impl FileIndex {
    pub fn new(ast: &ast::File, text: &str) -> FileIndex {
        let mut index = FileIndex { tokens: tokens(text), ..FileIndex::default() };
        let mut b = Builder { text, index: &mut index };
        for item in &ast.items {
            b.item(item);
        }
        for test in &ast.tests {
            let name_span = (test.name_span.lo, test.name_span.hi);
            b.push(Item {
                name: test.name.clone(),
                kind: Kind::Test,
                name_span,
                span: (test.span.lo, test.span.hi),
                parent: None,
                owner: None,
                interface: None,
                requires: Vec::new(),
                detail: format!("test \"{}\"", test.name),
                docs: docs::doc_before(FileId(0), text, test.span.lo).map(|d| d.text),
                body: Some((test.body_func.body.span.lo, test.body_func.body.span.hi)),
                is_priv: true,
                annotation: None,
                of_annotation: false,
            });
        }
        for u in &ast.uses {
            if docs::is_generated(text, u.span) {
                continue;
            }
            let ident = |i: &ast::Ident| (i.name.clone(), (i.span.lo, i.span.hi));
            index.uses.push(Use {
                path: u.path.iter().map(ident).collect(),
                items: u.items.iter().map(ident).collect(),
                alias: u.alias.as_ref().map(ident),
                is_priv: u.is_priv,
                span: (u.span.lo, u.span.hi),
            });
        }
        index.items.sort_by_key(|i| (i.span.0, std::cmp::Reverse(i.span.1)));
        // Sorting moved the items; parents are found again by containment.
        let spans: Vec<((u32, u32), Kind)> = index.items.iter().map(|i| (i.span, i.kind)).collect();
        for (n, item) in index.items.iter_mut().enumerate() {
            if item.parent.is_some() {
                item.parent = (0..n).rev().find(|&p| {
                    let (span, kind) = spans[p];
                    matches!(kind, Kind::Struct | Kind::Enum | Kind::Interface | Kind::Impl)
                        && span.0 <= item.span.0
                        && item.span.1 <= span.1
                });
            }
        }
        index
    }

    /// Adds, for `std`'s `iter.ct`, the `Iterator` methods the compiler sends to a generic function `iter_<name>` of
    /// `std` because an interface default cannot state their bounds (`min`, `sum`, `dedup`, `flatten`, ...;
    /// `spec/iterators.md`, IT9, IT13). Each is an `Iterator` method named `<name>` whose declaration is the
    /// function's with the iterator as `self` (`fn min<T: Ord>(self): Option<T>`), its documentation, and its
    /// location, so completion, hover, signature help, and go to definition treat it like `map` (`spec/lsp.md`, LS13).
    pub fn add_iterator_methods(&mut self) {
        let names = carrot_query::ITERATOR_ITEM_FNS
            .iter()
            .chain(carrot_query::ITERATOR_ADAPTER_FNS)
            .chain(carrot_query::ITERATOR_NUMBER_FNS);
        let mut methods = Vec::new();
        for name in names {
            let function = format!("iter_{name}");
            let Some(item) = self.items.iter().find(|i| i.kind == Kind::Function && i.name == function) else {
                continue;
            };
            let Some(detail) = iterator_method_detail(&item.detail, &function, name) else { continue };
            methods.push(Item {
                name: name.to_string(),
                kind: Kind::InterfaceMethod,
                owner: Some("Iterator".to_string()),
                interface: None,
                parent: None,
                requires: Vec::new(),
                detail,
                body: None,
                is_priv: false,
                ..item.clone()
            });
        }
        self.items.extend(methods);
    }

    /// The token that contains a byte offset, or ends at it (a cursor just after a name is on the name).
    pub fn token_at(&self, offset: u32) -> Option<usize> {
        let at = self.tokens.partition_point(|t| t.hi < offset);
        let mut best = None;
        for (i, t) in self.tokens.iter().enumerate().skip(at).take(3) {
            if t.lo <= offset && offset <= t.hi {
                // Prefer an identifier when the offset is between two tokens.
                if best.is_none() || t.ident().is_some() {
                    best = Some(i);
                }
            }
        }
        best
    }

    /// The identifier token at a byte offset.
    pub fn ident_at(&self, offset: u32) -> Option<&Tok> {
        let i = self.token_at(offset)?;
        let t = &self.tokens[i];
        if t.ident().is_some() {
            return Some(t);
        }
        // `foo|(`: the identifier ends where the next token starts.
        self.tokens.get(i.wrapping_sub(1)).filter(|p| p.hi == offset && p.ident().is_some())
    }

    /// The item declared with its name at a byte offset.
    pub fn item_named_at(&self, offset: u32) -> Option<usize> {
        self.items.iter().position(|i| i.name_span.0 <= offset && offset <= i.name_span.1 && i.kind != Kind::Impl)
    }

    /// The innermost function, method, or test whose declaration contains a byte offset.
    pub fn function_around(&self, offset: u32) -> Option<&Item> {
        self.items
            .iter()
            .filter(|i| i.body.is_some() && i.span.0 <= offset && offset <= i.span.1)
            .min_by_key(|i| i.span.1 - i.span.0)
    }

    /// The type `self` names at a byte offset (`spec/lsp.md`, LS12): the owner of the method around it, which is the
    /// type its impl block names (or an extension method's receiver). Read from the syntax, so it holds while the
    /// body does not parse.
    pub fn self_owner(&self, offset: u32) -> Option<String> {
        if let Some(owner) = self.function_around(offset).and_then(|f| f.owner.clone()) {
            return Some(owner);
        }
        self.items
            .iter()
            .filter(|i| i.kind == Kind::Impl && i.span.0 <= offset && offset <= i.span.1)
            .find_map(|i| i.owner.clone())
    }

    /// The generic parameters in scope at a byte offset, each with its bounds: those of the impl block or interface
    /// around it (`Shelf<T> where T: Heavy { ... }`, `interface Source<T: Clone>`), then those of the function around
    /// it, from its `<...>` list and its `where` clause (`fn f<S: Serializer + Clone>(...)`, `where S: Serializer`). A
    /// function's parameter hides one of the same name around it. Read from the tokens, so it holds while the body does
    /// not parse.
    pub fn generic_params(&self, offset: u32) -> Vec<GenericParam> {
        let mut out: Vec<GenericParam> = Vec::new();
        let around = |i: &&Item| i.span.0 <= offset && offset <= i.span.1;
        for container in self.items.iter().filter(|i| matches!(i.kind, Kind::Impl | Kind::Interface)).filter(around) {
            let Some(name) = self.tokens.iter().position(|t| t.lo == container.name_span.0) else { continue };
            // An impl block's type is its whole name (`Shelf<T>`), so only its `where` clause can bound a parameter.
            let after = self.tokens.iter().position(|t| t.lo >= container.name_span.1).unwrap_or(self.tokens.len());
            let Some(body) = self.tokens[after..].iter().find(|t| t.kind == Tk::LBrace) else { continue };
            let list = container.kind == Kind::Interface;
            replace_params(&mut out, self.head_params(name, list, body.lo));
        }
        if let Some(f) = self.function_around(offset)
            && let Some(body) = f.body
            && let Some(name) = self.tokens.iter().position(|t| t.lo == f.name_span.0)
        {
            replace_params(&mut out, self.head_params(name, true, body.0));
        }
        out
    }

    /// The generic parameters a declaration's head declares: the `<...>` list right after its name at token `name`
    /// (when `list`), and the `where` clause before byte `end`. A parameter bounded in both places is listed once.
    fn head_params(&self, name: usize, list: bool, end: u32) -> Vec<GenericParam> {
        let mut out = Vec::new();
        let mut i = name + 1;
        if list && self.tokens.get(i).is_some_and(|t| t.kind == Tk::Lt) {
            let mut depth = 0;
            let mut close = None;
            for (j, t) in self.tokens.iter().enumerate().skip(i) {
                match t.kind {
                    Tk::Lt => depth += 1,
                    Tk::Gt => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(j);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(close) = close {
                out.extend(parse_params(&self.tokens[i + 1..close]));
            }
            i = close.unwrap_or(i) + 1;
        }
        // The `where` clause, between the signature and the body.
        let clause: Vec<Tok> = self.tokens[i.min(self.tokens.len())..]
            .iter()
            .take_while(|t| t.lo < end)
            .skip_while(|t| t.kind != Tk::Keyword("where"))
            .skip(1)
            .cloned()
            .collect();
        for param in parse_params(&clause) {
            match out.iter_mut().find(|p| p.name == param.name) {
                Some(p) => p.bounds.extend(param.bounds),
                None => out.push(param),
            }
        }
        out
    }

    /// The generic parameter `param` in scope at a byte offset, or `None` when it is not one.
    pub fn generic_param(&self, offset: u32, param: &str) -> Option<GenericParam> {
        self.generic_params(offset).into_iter().find(|p| p.name == param)
    }

    /// The names of the bounds of a generic parameter in scope at a byte offset, or `None` when `param` is not one.
    pub fn bounds_of(&self, offset: u32, param: &str) -> Option<Vec<String>> {
        self.generic_param(offset, param).map(|p| p.bounds.into_iter().map(|(name, _)| name).collect())
    }

    /// The generic parameter the value `name` used at byte `at` is declared with, when its last binding before `at`
    /// names one as its whole type: a parameter `x: T`, or `let x: T`. A `let` or `for` binding without that
    /// annotation (`let x = ...`) says nothing, and hides an earlier one that did.
    pub fn declared_generic(&self, at: u32, name: &str) -> Option<GenericParam> {
        let function = self.function_around(at)?;
        let body = function.body?.0;
        let binding = (2..self.tokens.len()).rev().find(|&j| {
            let t = &self.tokens[j];
            if t.ident() != Some(name) || t.lo < function.span.0 || t.hi > at {
                return false;
            }
            let prev = &self.tokens[j - 1].kind;
            if t.lo < body {
                // A parameter of the signature: `(x: T`, `, mut x: T`.
                matches!(prev, Tk::LParen | Tk::Comma | Tk::Keyword("mut" | "own"))
                    && self.tokens.get(j + 1).is_some_and(|c| c.kind == Tk::Colon)
            } else {
                // `let x`, `let mut x`, `for x`.
                let introducer = |k: &Tk| matches!(k, Tk::Keyword("let" | "for"));
                introducer(prev) || (*prev == Tk::Keyword("mut") && introducer(&self.tokens[j - 2].kind))
            }
        })?;
        if self.tokens.get(binding + 1)?.kind != Tk::Colon {
            return None;
        }
        let mut at_ty = binding + 2;
        if self.tokens.get(at_ty)?.kind == Tk::Other {
            at_ty += 1;
            if self.tokens.get(at_ty)?.kind == Tk::Keyword("mut") {
                at_ty += 1;
            }
        }
        let ty = self.tokens.get(at_ty)?.ident()?;
        // `x: T` alone, not `x: T.Item` or `x: Wrapper<T>`.
        if self.tokens.get(at_ty + 1).is_some_and(|t| matches!(t.kind, Tk::Dot | Tk::Lt)) {
            return None;
        }
        self.generic_param(at, ty)
    }

    /// The type a parameter of the function around a byte offset is declared with, by its base name (`s: S` gives
    /// `S`, `list: List<i32>` gives `List`), read from the signature's tokens. `None` for a type that is not a plain
    /// name (`[u8]`, `&T`).
    pub fn parameter_type(&self, offset: u32, param: &str) -> Option<String> {
        let f = self.function_around(offset)?;
        let body = f.body?;
        let name = self.tokens.iter().position(|t| t.lo == f.name_span.0)?;
        let mut i = name + 1;
        if self.tokens.get(i)?.kind == Tk::Lt {
            let mut depth = 0;
            loop {
                match self.tokens.get(i)?.kind {
                    Tk::Lt => depth += 1,
                    Tk::Gt => depth -= 1,
                    _ => {}
                }
                i += 1;
                if depth == 0 {
                    break;
                }
            }
        }
        if self.tokens.get(i)?.kind != Tk::LParen {
            return None;
        }
        let params: Vec<&Tok> = self.tokens[i + 1..].iter().take_while(|t| t.lo < body.0).collect();
        let mut depth = 0i32;
        let mut at_start = true;
        for (k, t) in params.iter().enumerate() {
            match t.kind {
                Tk::RParen if depth == 0 => break,
                Tk::LParen | Tk::LBracket | Tk::Lt => depth += 1,
                Tk::RParen | Tk::RBracket | Tk::Gt => depth -= 1,
                Tk::Comma if depth == 0 => {
                    at_start = true;
                    continue;
                }
                _ => {}
            }
            if at_start
                && depth == 0
                && t.ident() == Some(param)
                && params.get(k + 1).is_some_and(|c| c.kind == Tk::Colon)
            {
                return match &params.get(k + 2)?.kind {
                    Tk::Ident(ty) => Some(ty.clone()),
                    Tk::SelfType => Some("Self".to_string()),
                    _ => None,
                };
            }
            if !matches!(t.kind, Tk::Keyword("mut" | "own")) {
                at_start = false;
            }
        }
        None
    }
}

/// The parameters of a generic list or a `where` clause, each with the names of its bounds: `S: Serializer + Clone,
/// T: Ord` gives `S` with `Serializer` and `Clone`, and `T` with `Ord`. Bounds are the last name of each `+`-separated
/// path; the arguments inside `<...>` are not read.
fn parse_params(tokens: &[Tok]) -> Vec<GenericParam> {
    // A comma after the last token closes the last parameter.
    let closing = Tok { kind: Tk::Comma, lo: 0, hi: 0 };
    let mut out: Vec<GenericParam> = Vec::new();
    let mut name: Option<String> = None;
    let mut bounds: Vec<(String, (u32, u32))> = Vec::new();
    // The bound being read: the last name of its path, and its span so far.
    let mut current: Option<(String, (u32, u32))> = None;
    let mut in_bounds = false;
    let mut depth = 0i32;
    for t in tokens.iter().chain(std::iter::once(&closing)) {
        match &t.kind {
            Tk::Lt => depth += 1,
            Tk::Gt => depth -= 1,
            Tk::Comma if depth == 0 => {
                bounds.extend(current.take());
                if let Some(n) = name.take() {
                    match out.iter_mut().find(|p| p.name == n) {
                        Some(p) => p.bounds.append(&mut bounds),
                        None => out.push(GenericParam { name: n, bounds: std::mem::take(&mut bounds) }),
                    }
                }
                bounds.clear();
                in_bounds = false;
                continue;
            }
            Tk::Colon if depth == 0 && !in_bounds => in_bounds = true,
            Tk::Ident(word) if depth == 0 => {
                if !in_bounds {
                    name.get_or_insert_with(|| word.clone());
                } else if let Some((last, (_, hi))) = &mut current {
                    *last = word.clone();
                    *hi = t.hi;
                } else {
                    current = Some((word.clone(), (t.lo, t.hi)));
                }
                continue;
            }
            Tk::Other if depth == 0 && in_bounds => {
                bounds.extend(current.take());
                continue;
            }
            _ => {}
        }
        // A bound's type arguments and the dots of its path belong to its spelling.
        if let Some((_, (_, hi))) = &mut current {
            *hi = t.hi;
        }
    }
    out
}

/// Adds a declaration's generic parameters to those around it; one of the same name hides the outer one.
fn replace_params(out: &mut Vec<GenericParam>, inner: Vec<GenericParam>) {
    for param in inner {
        out.retain(|p| p.name != param.name);
        out.push(param);
    }
}

struct Builder<'a> {
    text: &'a str,
    index: &'a mut FileIndex,
}

impl Builder<'_> {
    fn slice(&self, lo: u32, hi: u32) -> &str {
        self.text.get(lo as usize..hi as usize).unwrap_or("")
    }

    fn push(&mut self, item: Item) -> usize {
        self.index.items.push(item);
        self.index.items.len() - 1
    }

    fn generated(&self, span: Span) -> bool {
        docs::is_generated(self.text, span)
    }

    fn docs(&self, lo: u32) -> Option<String> {
        docs::doc_before(FileId(0), self.text, lo).map(|d| d.text)
    }

    /// Where the declaration itself starts in a span that begins at `lo`: after the `#[...]` lists written before it,
    /// whose arguments hold `:`, `{`, and words that are not the declaration's.
    fn after_annotations(&self, lo: u32) -> u32 {
        let tokens = &self.index.tokens;
        let mut i = tokens.partition_point(|t| t.lo < lo);
        let mut start = lo;
        while tokens.get(i).is_some_and(|t| t.kind == Tk::Hash)
            && tokens.get(i + 1).is_some_and(|t| t.kind == Tk::LBracket)
        {
            let mut depth = 0;
            i += 1;
            while let Some(t) = tokens.get(i) {
                match t.kind {
                    Tk::LBracket => depth += 1,
                    Tk::RBracket => depth -= 1,
                    _ => {}
                }
                i += 1;
                if depth == 0 {
                    break;
                }
            }
            start = tokens.get(i).map_or(start, |t| t.lo);
        }
        start
    }

    /// The header of a declaration: its text up to the first `{`, on one line.
    fn header(&self, span: Span) -> String {
        let text = self.slice(self.after_annotations(span.lo), span.hi);
        let head = text.split('{').next().unwrap_or(text);
        head.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn fn_detail(&self, f: &ast::FnDecl) -> String {
        let end = if f.body.span.lo > f.span.lo && f.body.span.lo <= f.span.hi { f.body.span.lo } else { f.span.hi };
        self.slice(self.after_annotations(f.span.lo), end).split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn function(
        &mut self,
        f: &ast::FnDecl,
        kind: Kind,
        parent: Option<usize>,
        owner: Option<String>,
        iface: Option<String>,
    ) {
        if self.generated(f.span) || self.slice(f.name.span.lo, f.name.span.hi) != f.name.name {
            return;
        }
        let has_body = f.body.span.lo < f.body.span.hi && f.body.span.lo >= f.span.lo;
        self.push(Item {
            name: f.name.name.clone(),
            kind,
            name_span: (f.name.span.lo, f.name.span.hi),
            span: (f.span.lo, f.span.hi),
            parent,
            owner,
            interface: iface,
            requires: Vec::new(),
            detail: self.fn_detail(f),
            docs: self.docs(f.span.lo),
            body: has_body.then_some((f.body.span.lo, f.body.span.hi)),
            is_priv: f.is_priv,
            annotation: None,
            of_annotation: false,
        });
    }

    /// A block member's source span begins after its contextual `c` prefix.
    fn c_function(&mut self, f: &ast::FnDecl, kind: Kind) {
        let at = self.index.items.len();
        self.function(f, kind, None, None, None);
        if let Some(item) = self.index.items.get_mut(at) {
            item.detail = format!("c {}", item.detail);
        }
    }

    fn simple(&mut self, name: &ast::Ident, kind: Kind, span: Span, is_priv: bool) -> Option<usize> {
        if self.generated(span) {
            return None;
        }
        Some(self.push(Item {
            name: name.name.clone(),
            kind,
            name_span: (name.span.lo, name.span.hi),
            span: (span.lo, span.hi),
            parent: None,
            owner: None,
            interface: None,
            requires: Vec::new(),
            detail: self.header(span),
            docs: self.docs(span.lo),
            body: None,
            is_priv,
            annotation: None,
            of_annotation: false,
        }))
    }

    fn field(&mut self, f: &ast::FieldDecl, parent: usize, owner: &str) {
        let span = Span::new(f.name.span.file, f.name.span.lo, f.ty.span.hi.max(f.name.span.hi));
        self.push(Item {
            name: f.name.name.clone(),
            kind: Kind::Field,
            name_span: (f.name.span.lo, f.name.span.hi),
            span: (span.lo, span.hi),
            parent: Some(parent),
            owner: Some(owner.to_string()),
            interface: None,
            requires: Vec::new(),
            detail: self.slice(span.lo, span.hi).split_whitespace().collect::<Vec<_>>().join(" "),
            docs: self.docs(span.lo),
            body: None,
            is_priv: f.is_priv,
            annotation: None,
            of_annotation: false,
        });
    }

    fn variants(&mut self, variants: &[(&ast::Ident, &ast::VariantKind)], parent: usize, owner: &str) {
        for (name, kind) in variants {
            let hi = match kind {
                ast::VariantKind::Unit => name.span.hi,
                ast::VariantKind::Tuple(types) => types.last().map_or(name.span.hi, |t| t.span.hi + 1),
                ast::VariantKind::Struct(fields) => fields.last().map_or(name.span.hi, |f| f.ty.span.hi + 2),
            };
            let hi = hi.min(self.text.len() as u32);
            let variant = self.push(Item {
                name: name.name.clone(),
                kind: Kind::Variant,
                name_span: (name.span.lo, name.span.hi),
                span: (name.span.lo, hi),
                parent: Some(parent),
                owner: Some(owner.to_string()),
                interface: None,
                requires: Vec::new(),
                detail: format!(
                    "{owner}.{}",
                    self.slice(name.span.lo, hi).split_whitespace().collect::<Vec<_>>().join(" ")
                ),
                docs: self.docs(name.span.lo),
                body: None,
                is_priv: false,
                annotation: None,
                of_annotation: false,
            });
            if let ast::VariantKind::Struct(fields) = kind {
                for f in fields {
                    self.field(f, variant, owner);
                }
            }
        }
    }

    fn item(&mut self, item: &AstItem) {
        match item {
            AstItem::Fn(f) => self.function(f, Kind::Function, None, None, None),
            AstItem::ExternFn(e) => self.c_function(&e.decl, Kind::Function),
            AstItem::Extension(e) => {
                // A slice receiver (`fn [T].first`) is owned by the type as written, without spaces: `[T]`, `[[T]]`,
                // `[u8]` (`nav::Owners` says which slices it fits).
                let owner = match &e.recv.kind {
                    ast::TypeKind::Slice(_) => Some(self.slice(e.recv.span.lo, e.recv.span.hi).replace(' ', "")),
                    // An array receiver (`fn [T; N].iter_mut`), in `std/src/builtins.ct`, keeps its spaces.
                    ast::TypeKind::Array(..) => Some(self.slice(e.recv.span.lo, e.recv.span.hi).to_string()),
                    _ => docs::type_name(&e.recv).map(str::to_string),
                };
                self.function(&e.func, Kind::Method, None, owner, None);
            }
            AstItem::Const(c) => {
                self.simple(&c.name, Kind::Const, c.span, c.is_priv);
            }
            // A `const assert` declares nothing.
            AstItem::ConstAssert(_) => {}
            AstItem::TypeAlias(a) => {
                self.simple(&a.name, Kind::Alias, a.span, a.is_priv);
            }
            // An annotation is indexed as the struct its value is, so the outline and symbol search list it and its
            // fields.
            AstItem::Annotation(a) => {
                if let Some(parent) = self.simple(&a.name, Kind::Annotation, a.span, a.is_priv) {
                    for (idx, f) in a.value.fields.iter().enumerate() {
                        self.field(f, parent, &a.name.name);
                        let suffix = match a.defaults.get(idx).and_then(|d| d.as_ref()) {
                            Some(def) => {
                                let val = self
                                    .slice(def.span.lo, def.span.hi)
                                    .split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" ");
                                format!(" = {val}")
                            }
                            None => " (required)".to_string(),
                        };
                        if let Some(last) = self.index.items.last_mut() {
                            last.detail.push_str(&suffix);
                            last.of_annotation = true;
                        }
                    }
                    let names = |list: &[ast::Ident]| list.iter().map(|i| i.name.clone()).collect();
                    let meta = AnnotationMeta {
                        targets: names(&a.targets),
                        requires: names(&a.requires),
                        conflicts: names(&a.conflicts),
                        fields: self.index.items[parent + 1..].to_vec(),
                    };
                    self.index.items[parent].annotation = Some(Box::new(meta));
                }
            }
            AstItem::Struct(s) => {
                if let Some(parent) = self.simple(&s.name, Kind::Struct, s.span, s.is_priv) {
                    for f in &s.fields {
                        self.field(f, parent, &s.name.name);
                    }
                }
            }
            AstItem::Enum(e) => {
                if let Some(parent) = self.simple(&e.name, Kind::Enum, e.span, e.is_priv) {
                    let vs: Vec<_> = e.variants.iter().map(|v| (&v.name, &v.kind)).collect();
                    self.variants(&vs, parent, &e.name.name);
                }
            }
            AstItem::ErrorEnum(e) => {
                if let Some(parent) = self.simple(&e.name, Kind::Enum, e.span, e.is_priv) {
                    let vs: Vec<_> = e.variants.iter().map(|v| (&v.name, &v.kind)).collect();
                    self.variants(&vs, parent, &e.name.name);
                }
            }
            AstItem::Interface(i) => {
                if let Some(parent) = self.simple(&i.name, Kind::Interface, i.span, i.is_priv) {
                    self.index.items[parent].requires =
                        i.requires.iter().filter_map(docs::type_name).map(str::to_string).collect();
                    for m in &i.methods {
                        self.function(&m.decl, Kind::InterfaceMethod, Some(parent), Some(i.name.name.clone()), None);
                    }
                }
            }
            AstItem::Impl(b) => {
                if self.generated(b.span) {
                    return;
                }
                let Some(owner) = docs::type_name(&b.ty).map(str::to_string) else { return };
                let iface = b.interface.as_ref().and_then(docs::type_name).map(str::to_string);
                let name = match &iface {
                    Some(i) => format!("{owner}: {i}"),
                    None => owner.clone(),
                };
                let parent = self.push(Item {
                    name,
                    kind: Kind::Impl,
                    name_span: (b.ty.span.lo, b.ty.span.hi),
                    span: (b.span.lo, b.span.hi),
                    parent: None,
                    owner: Some(owner.clone()),
                    interface: iface.clone(),
                    requires: Vec::new(),
                    detail: self.header(b.span),
                    docs: None,
                    body: None,
                    is_priv: false,
                    annotation: None,
                    of_annotation: false,
                });
                for m in &b.methods {
                    self.function(m, Kind::Method, Some(parent), Some(owner.clone()), iface.clone());
                }
            }
            AstItem::Extern(e) => {
                for d in &e.decls {
                    self.c_function(d, Kind::ExternFn);
                }
            }
        }
    }
}

/// The tokens of a text, the placeholders of interpolated strings flattened in after their string.
pub fn tokens(text: &str) -> Vec<Tok> {
    let mut diags = Diagnostics::default();
    let lexed = lexer::lex(FileId(0), text, &mut diags);
    let mut out = Vec::new();
    flatten(&lexed.tokens, &mut out);
    out
}

fn flatten(tokens: &[Token], out: &mut Vec<Tok>) {
    for t in tokens {
        let kind = match &t.kind {
            TokenKind::Eof => continue,
            TokenKind::Ident(name) => Tk::Ident(name.clone()),
            TokenKind::Int(_) | TokenKind::Float(_) | TokenKind::Char(_) => Tk::Num,
            TokenKind::Str(_) => Tk::Str,
            TokenKind::Interp(pieces) => {
                out.push(Tok { kind: Tk::Str, lo: t.span.lo, hi: t.span.hi });
                for piece in pieces {
                    if let InterpPiece::Hole(hole) = piece {
                        flatten(&hole.tokens, out);
                    }
                }
                continue;
            }
            TokenKind::SelfValue => Tk::SelfValue,
            TokenKind::SelfType => Tk::SelfType,
            TokenKind::Dot => Tk::Dot,
            TokenKind::Comma => Tk::Comma,
            TokenKind::Colon => Tk::Colon,
            TokenKind::LParen => Tk::LParen,
            TokenKind::RParen => Tk::RParen,
            TokenKind::LBrace => Tk::LBrace,
            TokenKind::RBrace => Tk::RBrace,
            TokenKind::LBracket => Tk::LBracket,
            TokenKind::RBracket => Tk::RBracket,
            TokenKind::Lt => Tk::Lt,
            TokenKind::Gt => Tk::Gt,
            TokenKind::Hash => Tk::Hash,
            // `>>` closes two generic argument lists (`Iterator<List<i32>>`) as often as it shifts, and the generic
            // parameters are read by counting brackets one at a time.
            TokenKind::Shr => {
                out.push(Tok { kind: Tk::Gt, lo: t.span.lo, hi: t.span.lo + 1 });
                out.push(Tok { kind: Tk::Gt, lo: t.span.lo + 1, hi: t.span.hi });
                continue;
            }
            TokenKind::Reserved(_) => Tk::Other,
            other => match keyword_text(other) {
                Some(word) => Tk::Keyword(word),
                None => Tk::Other,
            },
        };
        out.push(Tok { kind, lo: t.span.lo, hi: t.span.hi });
    }
}

fn keyword_text(kind: &TokenKind) -> Option<&'static str> {
    KEYWORDS.iter().copied().find(|word| TokenKind::keyword(word).as_ref() == Some(kind))
}

/// Where token index `end` sits inside a `#[...]` annotation list, if anywhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnnotationPos {
    Name,
    Arg { owner: String, paren: usize },
}

pub fn annotation_pos(tokens: &[Tok], end: usize) -> Option<AnnotationPos> {
    if end == 0 {
        return None;
    }
    let at_entry = matches!(tokens[end - 1].kind, Tk::LBracket | Tk::LParen | Tk::Comma);
    if !at_entry {
        return None;
    }
    let mut paren_depth = 0i32;
    let mut bracket_depth = 0i32;
    let mut brace_depth = 0i32;
    let mut open_paren: Option<(usize, String)> = None;
    let mut i = end;
    while i > 0 {
        i -= 1;
        match tokens[i].kind {
            Tk::RParen => paren_depth += 1,
            Tk::RBracket => bracket_depth += 1,
            Tk::RBrace => brace_depth += 1,
            Tk::LBrace => {
                if brace_depth == 0 {
                    return None;
                }
                brace_depth -= 1;
            }
            Tk::LParen => {
                if paren_depth > 0 {
                    paren_depth -= 1;
                } else if bracket_depth == 0 && brace_depth == 0 && open_paren.is_none() {
                    let owner = i.checked_sub(1).and_then(|j| tokens[j].ident()).map(str::to_string)?;
                    open_paren = Some((i, owner));
                } else {
                    return None;
                }
            }
            Tk::LBracket => {
                if bracket_depth > 0 {
                    bracket_depth -= 1;
                } else if brace_depth == 0 && paren_depth == 0 {
                    if i > 0 && tokens[i - 1].kind == Tk::Hash {
                        return Some(match open_paren {
                            Some((paren, owner)) => AnnotationPos::Arg { owner, paren },
                            None => AnnotationPos::Name,
                        });
                    }
                    return None;
                } else {
                    return None;
                }
            }
            _ => {}
        }
    }
    None
}

/// The declaration of the `std` function `function` (`priv fn iter_min<T: Ord, I: Iterator<T>>(it: I):
/// Option<T>`) as the `Iterator` method `name` it stands for: the iterator's parameter as `self` and its type as
/// `Self`, the item type as the interface's `T`, and their bounds as a `where` clause (`fn min(self): Option<T>
/// where T: Ord`; `where Self: Iterator<&U>` when the item has a particular shape).
fn iterator_method_detail(detail: &str, function: &str, name: &str) -> Option<String> {
    let at = detail.find(&format!("fn {function}"))? + 3 + function.len();
    let rest = &detail[at..];
    let (generics, rest) = match rest.strip_prefix('<') {
        Some(inner) => {
            let end = closing(inner, '<', '>')?;
            (split_top_level(&inner[..end]), &inner[end + 1..])
        }
        None => (Vec::new(), rest),
    };
    let inner = rest.trim_start().strip_prefix('(')?;
    let end = closing(inner, '(', ')')?;
    let mut params = split_top_level(&inner[..end]);
    let tail = &inner[end + 1..];
    if params.is_empty() {
        return None;
    }
    let iterator = params.remove(0).rsplit(':').next()?.trim().to_string();
    let split = |g: &str| match g.split_once(':') {
        Some((n, b)) => (n.trim().to_string(), b.trim().to_string()),
        None => (g.trim().to_string(), String::new()),
    };
    let generics: Vec<(String, String)> = generics.iter().map(|g| split(g)).collect();
    let bounds = generics.iter().find(|(n, _)| *n == iterator).map(|(_, b)| b.clone())?;
    let bounds = split_bounds(&bounds);
    // The item type when it is one of the function's own parameters (`T` of `I: Iterator<T>`); it becomes the `T`
    // of `Iterator<T>` unless that name is taken.
    let item = bounds.iter().find_map(|b| b.strip_prefix("Iterator<")?.strip_suffix('>')).map(str::trim);
    let item = item.filter(|item| generics.iter().any(|(n, _)| n == item)).map(str::to_string);
    let item_name = match &item {
        Some(item) if item != "T" && generics.iter().any(|(n, _)| n == "T") => item.clone(),
        _ => "T".to_string(),
    };
    let rename = |text: &str| {
        let text = replace_word(text, &iterator, "Self");
        match &item {
            Some(item) => replace_word(&text, item, &item_name),
            None => text,
        }
    };
    let mut kept = Vec::new();
    let mut wheres = Vec::new();
    for (n, b) in &generics {
        if *n == iterator {
            // `Iterator<T>` goes without saying; an item of a particular shape (`Iterator<&U>`) does not.
            let others = bounds.iter().filter(|b| item.is_none() || !b.starts_with("Iterator<"));
            wheres.extend(others.map(|b| format!("Self: {}", rename(b))));
        } else if item.as_ref() == Some(n) {
            if !b.is_empty() {
                wheres.insert(0, format!("{item_name}: {}", rename(b)));
            }
        } else if b.is_empty() {
            kept.push(rename(n));
        } else {
            kept.push(format!("{}: {}", rename(n), rename(b)));
        }
    }
    let mut out = format!("fn {name}");
    if !kept.is_empty() {
        out.push_str(&format!("<{}>", kept.join(", ")));
    }
    let params: Vec<String> = std::iter::once("self".to_string()).chain(params.iter().map(|p| rename(p))).collect();
    out.push_str(&format!("({}){}", params.join(", "), rename(tail).trim_end()));
    if !wheres.is_empty() {
        out.push_str(&format!(" where {}", wheres.join(", ")));
    }
    Some(out)
}

/// The bounds of a `+`-separated bound list at depth zero: `Iterator<T> + Clone` gives `Iterator<T>` and `Clone`.
fn split_bounds(bounds: &str) -> Vec<String> {
    let (mut depth, mut start, mut out) = (0i32, 0, Vec::new());
    for (i, c) in bounds.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            '+' if depth == 0 => {
                out.push(bounds[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(bounds[start..].trim().to_string());
    out.retain(|b| !b.is_empty());
    out
}

/// The byte offset of the `close` that matches an `open` already passed, in `text`.
fn closing(text: &str, open: char, close: char) -> Option<usize> {
    let mut depth = 1;
    for (i, c) in text.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// The comma-separated parts of `list` at depth zero, trimmed: `K, List<V>` gives `K` and `List<V>`.
pub(crate) fn split_top_level(list: &str) -> Vec<String> {
    let (mut depth, mut start, mut out) = (0i32, 0, Vec::new());
    for (i, c) in list.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(list[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = list[start..].trim();
    if !last.is_empty() {
        out.push(last.to_string());
    }
    out
}

/// `text` with every whole-word `word` replaced by `with`.
fn replace_word(text: &str, word: &str, with: &str) -> String {
    let mut out = String::new();
    let mut current = String::new();
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_alphanumeric() || c == '_' {
            current.push(c);
            continue;
        }
        out.push_str(if current == word { with } else { &current });
        current.clear();
        out.push(c);
    }
    out.pop();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(text: &str) -> FileIndex {
        let mut diags = Diagnostics::default();
        let ast = carrot_syntax::parse(FileId(0), text, &mut diags);
        FileIndex::new(&ast, text)
    }

    #[test]
    fn c_function_details_include_the_contextual_prefix() {
        let text = "c { fn imported(value: i32): i32 }\nc fn exported(): i32 { 42 }\n";
        let ix = index(text);
        assert_eq!(
            ix.items.iter().map(|item| item.detail.as_str()).collect::<Vec<_>>(),
            vec!["c fn imported(value: i32): i32", "c fn exported(): i32"]
        );
    }

    #[test]
    fn items_nest_under_their_declarations() {
        let text = "/// A point.\nstruct P {\n    x: i32\n}\n\nP {\n    fn len(self): i32 {\n        self.x\n    }\n}\n\nfn main() {\n    let s = \"{1 + 2}\"\n}\n";
        let ix = index(text);
        let names: Vec<(&str, Kind, Option<usize>)> =
            ix.items.iter().map(|i| (i.name.as_str(), i.kind, i.parent)).collect();
        assert_eq!(
            names,
            vec![
                ("P", Kind::Struct, None),
                ("x", Kind::Field, Some(0)),
                ("P", Kind::Impl, None),
                ("len", Kind::Method, Some(2)),
                ("main", Kind::Function, None)
            ]
        );
        assert_eq!(ix.items[0].docs.as_deref(), Some("A point."));
        assert_eq!(ix.items[3].detail, "fn len(self): i32");
        // The placeholder's tokens follow the string token.
        assert!(ix.tokens.iter().any(|t| t.kind == Tk::Num && text[t.lo as usize..t.hi as usize] == *"2"));
    }

    #[test]
    fn identifiers_reject_keywords() {
        assert!(is_identifier("area_2"));
        assert!(!is_identifier("fn"));
        assert!(!is_identifier("2x"));
        assert!(!is_identifier("_"));
    }

    /// The bounds of each generic parameter in scope at the first `needle`, as `name: A + B` with each bound spelled.
    fn params_at(text: &str, needle: &str) -> Vec<String> {
        let ix = index(text);
        let at = text.find(needle).unwrap() as u32;
        ix.generic_params(at)
            .iter()
            .map(|p| {
                let bounds: Vec<&str> =
                    p.bounds.iter().map(|(_, (lo, hi))| &text[*lo as usize..*hi as usize]).collect();
                format!("{}: {}", p.name, bounds.join(" + "))
            })
            .collect()
    }

    #[test]
    fn generic_parameters_come_from_the_function_its_where_clause_and_the_block_around_it() {
        let text = "interface Source<T: Clone> {\n    fn get(self): T\n    fn twice(self): T { self.get() }\n}\n\
                    Shelf<T> where T: Heavy + std.fmt.Display {\n    fn label<U: Named>(self, u: U): T where U: Clone {\n        u\n    }\n}\n\
                    fn f<I: Iterator<List<i32>>, J>(it: I, j: J): i32 where J: Ord {\n    0\n}\n";
        assert_eq!(params_at(text, "self.get"), vec!["T: Clone"]);
        assert_eq!(params_at(text, "        u"), vec!["T: Heavy + std.fmt.Display", "U: Named + Clone"]);
        // `>>` closes both lists, so `J` and its `where` bound are still read.
        assert_eq!(params_at(text, "    0"), vec!["I: Iterator<List<i32>>", "J: Ord"]);
        let ix = index(text);
        let names: Vec<String> =
            ix.bounds_of(text.find("        u").unwrap() as u32, "T").unwrap().into_iter().collect();
        assert_eq!(names, vec!["Heavy", "Display"]);
    }

    #[test]
    fn a_function_parameter_hides_the_one_of_the_block_around_it() {
        let text = "Shelf<T> where T: Heavy {\n    fn swap<T: Named>(self, t: T) {\n        t\n    }\n}\n";
        assert_eq!(params_at(text, "        t"), vec!["T: Named"]);
    }

    #[test]
    fn a_value_is_declared_with_a_generic_parameter_until_a_let_hides_it() {
        let text = "fn f<T: Named>(mut x: T, n: i32) {\n    x.name()\n    let y: T = x\n    y.name()\n    \
                    let x = 1\n    x.abs()\n    g(n)\n    n.abs()\n}\n";
        let ix = index(text);
        let at = |needle: &str| text.find(needle).unwrap() as u32 + 1;
        assert_eq!(ix.declared_generic(at("x.name"), "x").map(|p| p.name), Some("T".to_string()));
        assert_eq!(ix.declared_generic(at("y.name"), "y").map(|p| p.name), Some("T".to_string()));
        assert_eq!(ix.declared_generic(at("x.abs"), "x"), None);
        // `n: i32` is not generic, and passing `n` to a call does not declare it again.
        assert_eq!(ix.declared_generic(at("n.abs"), "n"), None);
    }

    #[test]
    fn std_iterator_functions_read_as_iterator_methods() {
        let text = include_str!("../../../std/src/iter.ct");
        let mut ix = index(text);
        ix.add_iterator_methods();
        let method = |name: &str| {
            ix.items
                .iter()
                .find(|i| i.name == name && i.kind == Kind::InterfaceMethod && i.owner.as_deref() == Some("Iterator"))
                .map(|i| i.detail.clone())
                .unwrap_or_else(|| panic!("no `Iterator` method `{name}`"))
        };
        assert_eq!(method("min"), "fn min(self): Option<T> where T: Ord");
        assert_eq!(method("sum"), "fn sum(self): T where T: Number");
        assert_eq!(method("flatten"), "fn flatten<U>(self): FlattenIter<Self, T, U> where T: Iterator<U>");
        assert_eq!(method("rev"), "fn rev(self): RevIter<Self, T> where Self: DoubleEndedIterator<T>");
        assert_eq!(method("unzip"), "fn unzip<A, B>(self): (List<A>, List<B>) where Self: Iterator<(A, B)>");
        assert_eq!(method("cloned"), "fn cloned<U: Clone>(self): ClonedIter<Self, U> where Self: Iterator<&U>");
        assert_eq!(method("eq"), "fn eq<J: Iterator<T>>(self, b: J): bool where T: Eq");
        let names = carrot_query::ITERATOR_ITEM_FNS
            .iter()
            .chain(carrot_query::ITERATOR_ADAPTER_FNS)
            .chain(carrot_query::ITERATOR_NUMBER_FNS);
        for name in names {
            let detail = method(name);
            assert!(detail.starts_with(&format!("fn {name}")) && detail.contains("(self"), "{detail}");
            assert!(!detail.contains(" I>") && !detail.contains("<I,") && !detail.contains("iter_"), "{detail}");
        }
    }
}
