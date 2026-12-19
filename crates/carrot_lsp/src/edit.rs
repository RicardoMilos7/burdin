//! Help while editing (`spec/lsp.md`, LS11-LS15): hover, completion, signature help, inlay hints, semantic tokens,
//! and formatting through `carrot fmt`.

use crate::index::{FileIndex, GenericParam, Item, KEYWORDS, Kind, Tk, Tok};
use crate::json::Json;
use crate::nav::{
    Owners, Resolver, SymKind, base_type, enclosing_brace, is_type_parameter, leading_dot, literal_owner,
    sequence_element,
};
use crate::official::OfficialIndex;
use crate::project::{Loc, Package};
use crate::server::{Reply, ReqError, Server};
use crate::text::{Encoding, LineIndex, position_json};
use carrot_query::{Analysis, DefinitionKind};
use std::collections::HashMap;
use std::sync::Arc;

/// The semantic token types, in legend order.
pub const TOKEN_TYPES: &[&str] = &[
    "namespace",
    "type",
    "struct",
    "enum",
    "interface",
    "enumMember",
    "function",
    "method",
    "parameter",
    "variable",
    "property",
    "decorator",
];

/// The semantic token modifiers, in legend order (bit `i` is modifier `i`).
pub const TOKEN_MODIFIERS: &[&str] = &["declaration", "readonly", "mutable", "defaultLibrary"];

/// Types every program can name without a `use`.
const BUILTIN_TYPES: &[&str] = &[
    "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32", "f64", "bool",
    "char", "str", "String", "List", "Map", "Option", "Result", "Heap",
];

pub(crate) mod annotations;

// ---- hover ------------------------------------------------------------------------------------------------------

pub fn hover(server: &mut Server, params: &Json) -> Reply {
    let (i, path) = server.document(params, true)?;
    let offset = server.offset(i, &path, params.get("position"))?;
    let mut hovered_local: Option<(String, u32)> = None;
    let (mut markdown, at) = {
        let mut r = Resolver::new(&mut server.packages[i]);
        let tok = r.index(&path).and_then(|ix| ix.ident_at(offset).map(|t| Loc::new(&path, t.lo, t.hi)));
        let symbol = match generic_hover(&mut r, &path, offset) {
            Some(markdown) => Err(markdown),
            None => Ok(r.symbol_at(&path, offset)),
        };
        let (markdown, at) = match symbol {
            // A generic parameter, or a method its bounds provide (issue #1134).
            Err(markdown) => (markdown, tok),
            Ok(Some(symbol)) => {
                // A local or parameter declared with a generic parameter has that type, and the bounds say what it
                // can do; the analysis would give an instance's type (issue #1134).
                let generic = matches!(symbol.kind, SymKind::Local | SymKind::Parameter)
                    .then(|| r.index(&path))
                    .flatten()
                    .and_then(|ix| ix.declared_generic(symbol.def.hi, &symbol.name));
                let ty = match &generic {
                    Some(param) => {
                        let seen = symbol.ty.as_deref().unwrap_or_default();
                        let borrow = ["&mut ", "&"].into_iter().find(|b| seen.starts_with(b)).unwrap_or("");
                        format!("{borrow}{}", param.name)
                    }
                    None => symbol.ty.clone().unwrap_or_default(),
                };
                // A local the checker could not type (its initializer has an error) has the type its initializer's
                // chain declares; a type still unknown is left out rather than shown as an error.
                let ty = if crate::nav::known_type(&ty) {
                    ty
                } else {
                    let from_text = match symbol.kind {
                        SymKind::Local => initializer_type_at(&mut r, &path, symbol.def.lo),
                        _ => None,
                    };
                    // A closure's parameter has the type the called method's declaration gives it.
                    let hovered = r.index(&path).and_then(|ix| Some((ix.ident_at(offset)?.lo, ix)));
                    from_text
                        .or_else(|| {
                            let (lo, ix) = hovered?;
                            let ti = ix.tokens.iter().position(|t| t.lo == lo)?;
                            r.chain_type(&path, &ix, ti)
                        })
                        .unwrap_or_default()
                };
                let typed = |name: &str| if ty.is_empty() { name.to_string() } else { format!("{name}: {ty}") };
                let mut code = match symbol.kind {
                    SymKind::Local => format!("let {}", typed(&symbol.name)),
                    SymKind::Parameter => typed(&symbol.name),
                    SymKind::Module => format!("module {}", symbol.name),
                    SymKind::Item(Kind::Method) => {
                        let detail = symbol.detail.clone().unwrap_or_default();
                        match &symbol.owner {
                            Some(owner) => replace_self(&detail, owner),
                            None => detail,
                        }
                    }
                    SymKind::Item(_) => symbol.detail.clone().unwrap_or_default(),
                };
                if let Some(param) = &generic
                    && !param.bounds.is_empty()
                {
                    code.push_str(&format!("\nwhere {}", generic_text(r.p.text(&path).unwrap_or(""), param)));
                }
                let mut text = format!("```carrot\n{code}\n```");
                match (symbol.kind, &symbol.owner) {
                    (SymKind::Item(Kind::Method | Kind::InterfaceMethod), Some(owner)) => {
                        text.push_str(&format!("\n\nmethod of `{owner}`"));
                        if let Some(iface) = &symbol.interface {
                            text.push_str(&format!(" (implements `{iface}`)"));
                        }
                    }
                    (SymKind::Item(Kind::Field), Some(owner)) => text.push_str(&format!("\n\nfield of `{owner}`")),
                    (SymKind::Item(Kind::Variant), Some(owner)) => text.push_str(&format!("\n\nvariant of `{owner}`")),
                    (SymKind::Parameter, _) => text.push_str("\n\nparameter"),
                    _ => {}
                }
                if let Some(docs) = &symbol.docs {
                    text.push_str("\n\n---\n\n");
                    text.push_str(docs);
                }
                // A local or parameter also lists what the checker saw done to it (`spec/lsp.md`, LS11/LS13).
                if matches!(symbol.kind, SymKind::Local | SymKind::Parameter) {
                    hovered_local = Some((symbol.name.clone(), symbol.def.lo));
                }
                (text, tok)
            }
            // An expression with no name to resolve shows its type; one the checker rejected has none to show.
            Ok(None) => match r.p.current_typed().and_then(|a| a.type_at(&path, offset)) {
                Some(typed) if crate::nav::known_type(&typed.ty) => {
                    (format!("```carrot\n{}\n```", typed.ty), Some(Loc::from(&typed.at)))
                }
                _ => return Ok(Json::Null),
            },
        };
        (markdown, at)
    };
    if let Some((name, declared)) = hovered_local
        && let Some(notes) = ownership_notes(server, i, &path, &name, declared)
    {
        markdown.push_str(&notes);
    }
    let mut out = Json::obj().with("contents", Json::obj().with("kind", "markdown").with("value", markdown));
    if let Some(at) = at {
        out.set("range", server.range_of(&at));
    }
    Ok(out)
}

/// The type of the local whose binding starts at `at`, read from the text: its annotation, or the type the chain of
/// its initializer ends with (`let cli = Cli.command().about("x").parse_into<Cli>()` is a `Cli`).
fn initializer_type_at(r: &mut Resolver, path: &str, at: u32) -> Option<String> {
    let ix = r.index(path)?;
    let name_at = ix.tokens.iter().position(|t| t.lo == at)?;
    let next = ix.tokens.get(name_at + 1)?;
    let text = r.p.text(path)?.to_string();
    if next.kind == Tk::Colon {
        let all = r.all_items();
        let name = ix.tokens[name_at].ident()?;
        return declared_type(&ix, &all, &text, ix.tokens[name_at].hi, name);
    }
    if text.get(next.lo as usize..next.hi as usize) != Some("=") {
        return None;
    }
    let last = statement_end(&ix, &text, name_at + 2)?;
    r.chain_type(path, &ix, last)
}

/// The last token of the expression that starts at token `first` and runs to the end of its statement: the line
/// ends it at bracket depth zero, unless the next line continues a chain with a `.`.
fn statement_end(ix: &FileIndex, text: &str, first: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut j = first;
    while j < ix.tokens.len() {
        match ix.tokens[j].kind {
            Tk::LParen | Tk::LBracket | Tk::LBrace => depth += 1,
            Tk::RParen | Tk::RBracket | Tk::RBrace => {
                depth -= 1;
                if depth < 0 {
                    return j.checked_sub(1).filter(|&e| e >= first);
                }
            }
            _ => {}
        }
        let Some(next) = ix.tokens.get(j + 1) else { return Some(j) };
        let line_ends = text.get(ix.tokens[j].hi as usize..next.lo as usize).is_some_and(|gap| gap.contains('\n'));
        if depth == 0 && line_ends && next.kind != Tk::Dot && !matches!(ix.tokens[j].kind, Tk::Dot | Tk::Other) {
            return Some(j);
        }
        j += 1;
    }
    None
}

/// The hover of a name that only the generic parameters around it explain (issue #1134): a generic parameter itself
/// (`T` in `fn f<T: Named>(x: T)` and in its body), with its bounds as written; or a method the compiler provides through
/// a bound (`x.to_string` with `T: Display`), which no declaration names. `None` for any other name.
fn generic_hover(r: &mut Resolver, path: &str, offset: u32) -> Option<String> {
    let ix = r.index(path)?;
    let ti = ix.token_at(offset)?;
    let ti =
        if ix.tokens[ti].ident().is_some() { ti } else { ti.checked_sub(1).filter(|&p| ix.tokens[p].hi == offset)? };
    let name = ix.tokens[ti].ident()?.to_string();
    if !dot_before(&ix, ti) {
        let param = ix.generic_param(offset, &name)?;
        // A value of the same name is not the type.
        let value = ix.declared_generic(ix.tokens[ti].hi, &name).is_some()
            || ix.tokens.get(ti + 1).is_some_and(|t| t.kind == Tk::Dot);
        if value {
            return None;
        }
        let text = r.p.text(path).unwrap_or("");
        return Some(format!("```carrot\n{}\n```\n\ngeneric parameter", generic_text(text, &param)));
    }
    let all = r.all_items();
    let param = generic_receiver(&ix, &all, ti.checked_sub(2)?)?;
    let bounds: Vec<String> = param.bounds.iter().map(|(b, _)| b.clone()).collect();
    // A method a bound declares is an item, which the ordinary hover shows.
    let interfaces = with_required(&all, &bounds);
    let declared = all.iter().any(|(_, i)| {
        i.kind == Kind::InterfaceMethod && i.name == name && i.owner.as_ref().is_some_and(|o| interfaces.contains(o))
    });
    if declared {
        return None;
    }
    interfaces.iter().find_map(|iface| {
        let (provided, detail, docs) = provided_method(iface, &param.name)?;
        (provided == name).then(|| format!("```carrot\n{detail}\n```\n\nprovided by `{iface}`\n\n---\n\n{docs}"))
    })
}

/// The ownership a local or parameter took part in, as a hover section (`spec/lsp.md`, LS11/LS13). It reads the
/// events the memory checks recorded (`spec/check.md`, CK10); nothing is recomputed here.
fn ownership_notes(server: &Server, package: usize, path: &str, name: &str, declared: u32) -> Option<String> {
    let p = &server.packages[package];
    let analysis = p.current()?;
    let function = analysis.ownership_at(path, declared)?;
    let text = p.text(path).unwrap_or("");
    let index = LineIndex::new(text, server.encoding);
    let mut lines = Vec::new();
    for event in &function.events {
        if event.local.as_deref() != Some(name) || event.at.lo < declared {
            continue;
        }
        let what = match &event.kind {
            carrot_query::OwnershipEventKind::Move { target } => match target {
                Some(target) => format!("moved to `{target}`"),
                None => "moved".to_string(),
            },
            carrot_query::OwnershipEventKind::Copy => "copied".to_string(),
            carrot_query::OwnershipEventKind::BorrowRead => "borrowed (read)".to_string(),
            carrot_query::OwnershipEventKind::BorrowMut => "borrowed (mut)".to_string(),
            carrot_query::OwnershipEventKind::Drop { conditional } => {
                format!("dropped{}", if *conditional { " (conditionally)" } else { "" })
            }
            carrot_query::OwnershipEventKind::Clone { derived } => {
                format!("cloned{}", if *derived { " (derived)" } else { "" })
            }
            _ => continue,
        };
        let (line, column) = index.position(event.at.lo);
        lines.push(format!("- {what} at {}:{}", line + 1, column + 1));
    }
    (!lines.is_empty()).then(|| format!("\n\n**Ownership**\n{}", lines.join("\n")))
}

// ---- stale analyses -----------------------------------------------------------------------------------------------

/// The offset in `old` of an offset of `new`, when it lies outside the one changed stretch between them. The start of
/// the stretch belongs to it: text typed there is new, even when it happens to begin like the old text after it.
fn map_to_old(old: &str, new: &str, offset: u32) -> Option<u32> {
    let (prefix, suffix) = common(old, new);
    let offset = offset as usize;
    if offset < prefix {
        Some(offset as u32)
    } else if offset >= new.len() - suffix {
        Some((old.len() - (new.len() - offset)) as u32)
    } else {
        None
    }
}

/// The offset in `new` of an offset of `old`.
fn map_to_new(old: &str, new: &str, offset: u32) -> Option<u32> {
    map_to_old(new, old, offset)
}

/// The lengths of the common prefix and suffix of two texts, on character boundaries.
fn common(a: &str, b: &str) -> (usize, usize) {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let mut prefix = x.iter().zip(y).take_while(|(p, q)| p == q).count();
    while prefix > 0 && !(a.is_char_boundary(prefix) && b.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let max = x.len().min(y.len()) - prefix;
    let mut suffix = x.iter().rev().zip(y.iter().rev()).take(max).take_while(|(p, q)| p == q).count();
    while suffix > 0 && !(a.is_char_boundary(x.len() - suffix) && b.is_char_boundary(y.len() - suffix)) {
        suffix -= 1;
    }
    (prefix, suffix)
}

/// An analysis with a program and a way to translate positions of the current text into it. When the current text
/// has a syntax error, the analysis is the partial one of the current text, and `older` is the last good analysis:
/// the statement being typed is missing from the first and is still in the second.
pub(crate) struct Answering<'a> {
    pub(crate) analysis: &'a Analysis,
    old: Option<Arc<str>>,
    new: String,
    older: Option<(&'a Analysis, Arc<str>)>,
}

impl Answering<'_> {
    pub(crate) fn of<'a>(p: &'a Package, path: &str) -> Option<Answering<'a>> {
        let (analysis, texts) = p.program_analysis()?;
        let new = p.text(path)?.to_string();
        let old = texts.and_then(|t| t.get(path).cloned());
        let older = p.older_analysis().and_then(|(a, texts)| Some((a, texts.get(path)?.clone())));
        Some(Answering { analysis, old, new, older })
    }

    /// The analyses to ask, with the text each was computed on (`None`: the current text): the primary one, then the
    /// last good one when the primary is partial.
    fn sources(&self) -> impl Iterator<Item = (&Analysis, Option<&str>)> {
        std::iter::once((self.analysis, self.old.as_deref()))
            .chain(self.older.iter().map(|(a, text)| (*a, Some(&**text))))
    }

    /// The offset in the primary analysis's text of an offset of the current text.
    fn old_offset(&self, offset: u32) -> Option<u32> {
        to_old(self.old.as_deref(), &self.new, offset)
    }

    /// The offset in the current text of an offset of the primary analysis's text.
    fn new_offset(&self, offset: u32) -> Option<u32> {
        to_new(self.old.as_deref(), &self.new, offset)
    }

    fn type_at(&self, path: &str, offset: u32) -> Option<String> {
        self.sources().find_map(|(analysis, old)| {
            let at = to_old(old, &self.new, offset)?;
            analysis.type_at(path, at).map(|t| t.ty)
        })
    }

    /// The type of the expression that ends where the token `lo..hi` of the current text does and starts at or before
    /// it: the receiver of a member dot. The innermost expression at an offset of an older text may be an unrelated
    /// one (text typed over the start of a line maps onto what was there before), so one that ends elsewhere is not
    /// the receiver. The partial analysis of the current text lacks the statement being typed (`p.`), so the last good
    /// one is asked next.
    fn type_ending_at(&self, path: &str, lo: u32, hi: u32) -> Option<String> {
        self.sources().find_map(|(analysis, old)| {
            let at = to_old(old, &self.new, lo)?;
            let end = to_old(old, &self.new, hi.checked_sub(1)?)? + 1;
            let typed = analysis.type_at(path, at)?;
            (typed.at.hi == end).then_some(typed.ty)
        })
    }

    /// The type of the local `name` declared last before `offset` of the current text: what a name typed since the
    /// last good analysis most likely stands for.
    pub(crate) fn local_before(&self, path: &str, name: &str, offset: u32) -> Option<String> {
        self.sources().find_map(|(analysis, old)| {
            analysis
                .locals(path)
                .into_iter()
                .filter(|l| l.name == name)
                .filter_map(|l| Some((to_new(old, &self.new, l.at.lo)?, l.ty)))
                .filter(|(at, _)| *at < offset)
                .max_by_key(|(at, _)| *at)
                .map(|(_, ty)| ty)
        })
    }
}

/// The offset in the text an analysis was computed on (`old`; `None` is the current text) of an offset of `new`.
fn to_old(old: Option<&str>, new: &str, offset: u32) -> Option<u32> {
    match old {
        Some(old) => map_to_old(old, new, offset),
        None => Some(offset),
    }
}

fn to_new(old: Option<&str>, new: &str, offset: u32) -> Option<u32> {
    match old {
        Some(old) => map_to_new(old, new, offset),
        None => Some(offset),
    }
}

// ---- completion -------------------------------------------------------------------------------------------------

fn completion_kind(kind: Kind) -> u32 {
    match kind {
        Kind::Function | Kind::ExternFn | Kind::Test => 3,
        Kind::Method | Kind::InterfaceMethod => 2,
        Kind::Field => 5,
        Kind::Struct | Kind::Alias => 22,
        Kind::Enum => 13,
        Kind::Variant => 20,
        Kind::Interface | Kind::Annotation => 8,
        Kind::Const => 21,
        Kind::Impl => 7,
    }
}

/// The derives the compiler knows (`spec/derives.md`).
const BUILTIN_DERIVES: &[(&str, &str)] = &[
    ("Copy", "copied by assignment, passing, and returning"),
    ("Clone", "`clone()`, field by field"),
    ("Eq", "`==` and `!=`, field by field"),
    ("Ord", "`<`, `<=`, `>`, `>=`, and `cmp`, in declaration order"),
    ("Hash", "hashing, field by field"),
    ("Default", "`Type.default()`, every field's default"),
    ("Debug", "the `{x:?}` format"),
    ("Serialize", "the standard serialization representation"),
    ("Deserialize", "the standard deserialization representation"),
];

/// The snippets at item position: label, body, and what it declares (`spec/lsp.md`, LS12).
const ITEM_SNIPPETS: &[(&str, &str, &str)] = &[
    ("annotation", "annotation ${1:Name} on ${2:field} {\n    $0\n}", "an annotation"),
    ("main", "fn main() {\n    $0\n}", "the program's entry point"),
    ("fn", "fn ${1:name}(${2}): ${3:Type} {\n    $0\n}", "a function"),
    ("c", "c {\n    fn ${1:name}(${2}): ${3:Type}\n}\n$0", "C declarations"),
    ("struct", "struct ${1:Name} {\n    $0\n}", "a struct"),
    ("enum", "enum ${1:Name} {\n    $0\n}", "an enum"),
    ("error enum", "error enum ${1:Name} {\n    ${2:Variant} \"${3:message}\"\n}", "an error enum"),
    ("interface", "interface ${1:Name} {\n    $0\n}", "an interface"),
    ("impl", "${1:Type} {\n    $0\n}", "an impl block"),
    ("impl interface", "${1:Type}: ${2:Interface} {\n    $0\n}", "an interface implementation"),
    ("test", "test \"${1:name}\" {\n    $0\n}", "a test"),
    ("bench", "bench \"${1:name}\" {\n    $0\n}", "a benchmark"),
    ("fuzz", "fuzz ${1:name}(${2:data}: [u8]) {\n    $0\n}", "a fuzz target"),
];

/// The snippet inside an impl block or an interface.
const METHOD_SNIPPETS: &[(&str, &str, &str)] = &[("fn", "fn ${1:name}(${2:self}): ${3:Type} {\n    $0\n}", "a method")];

/// The snippets at statement position, inside a body.
const STATEMENT_SNIPPETS: &[(&str, &str, &str)] = &[
    ("if", "if ${1:condition} {\n    $0\n}", "an `if` statement"),
    ("match", "match ${1:value} {\n    ${2:pattern} => ${3:result}\n}", "a `match`"),
    ("for", "for ${1:item} in ${2:items} {\n    $0\n}", "a `for` loop"),
    ("while", "while ${1:condition} {\n    $0\n}", "a `while` loop"),
];

struct Completions {
    items: Vec<Json>,
    seen: Vec<String>,
    /// The names the file itself provides (locals, its items, its imports), which a qualified official item need not
    /// repeat. The prelude's names are not here: `args.Command` is offered beside the standard library's `Command`.
    own: Vec<String>,
    /// The client inserts snippets.
    snippets: bool,
    /// A function's completion inserts the call's parentheses (LS12): snippets work, the position is not a `use`
    /// path, and no `(` follows already.
    calls: bool,
    /// The client asks for documentation with `completionItem/resolve` (LS23): the items carry none, and `docs` keeps
    /// it by label until they are resolved.
    lazy_docs: bool,
    docs: HashMap<String, String>,
}

impl Completions {
    /// Documentation goes on the item, or waits for its resolve.
    fn document(&mut self, item: &mut Json, label: &str, docs: &str) {
        if self.lazy_docs {
            self.docs.insert(label.to_string(), docs.to_string());
        } else {
            item.set("documentation", Json::obj().with("kind", "markdown").with("value", docs));
        }
    }

    fn add(&mut self, label: &str, kind: u32, detail: &str, docs: Option<&str>, group: u8) {
        if self.seen.iter().any(|s| s == label) {
            return;
        }
        self.seen.push(label.to_string());
        if group <= 2 {
            self.own.push(label.to_string());
        }
        let mut item = Json::obj()
            .with("label", label)
            .with("kind", kind)
            .with("detail", detail)
            .with("sortText", format!("{group}{label}"));
        if let Some(docs) = docs {
            self.document(&mut item, label, docs);
        }
        if self.calls
            && matches!(kind, 2 | 3)
            && let Some(params) = has_parameters(detail)
        {
            item.set("insertTextFormat", 2);
            if params {
                item.set("insertText", format!("{label}($0)"));
                item.set(
                    "command",
                    Json::obj().with("title", "Signature help").with("command", "editor.action.triggerParameterHints"),
                );
            } else {
                item.set("insertText", format!("{label}()$0"));
            }
        }
        self.items.push(item);
    }

    fn item(&mut self, item: &Item, group: u8) {
        if item.kind == Kind::Impl || item.kind == Kind::Test || item.name.starts_with("__") {
            return;
        }
        self.add(&item.name, completion_kind(item.kind), &item.detail, item.docs.as_deref(), group);
    }

    /// An official package's name, offered as a module that `http.Client` starts with (`htt` offers `http`), with the
    /// edit that loads the package when the file does not (`spec/lsp.md`, LS12).
    fn package(&mut self, name: &str, edit: Option<Json>, group: u8) {
        // The key keeps a prelude function of the same name (`args`) from hiding the package.
        let key = format!("package {name}");
        if self.own.iter().any(|own| own == name) || self.seen.contains(&key) {
            return;
        }
        self.seen.push(key);
        let mut json = Json::obj()
            .with("label", name)
            .with("kind", 9)
            .with("detail", "official package")
            .with("sortText", format!("{group}{name}"));
        if let Some(edit) = edit {
            json.set("additionalTextEdits", Json::Arr(vec![edit]));
        }
        self.items.push(json);
    }

    /// An item of an official package offered by its qualified name (`http.Client`), filtered by its own name,
    /// inserting the bare item name (`Client`) and adding the `use <package>.<item>` edit (`spec/lsp.md`, LS12).
    fn qualified(&mut self, package: &str, item: &Item, edit: Json, group: u8) {
        let label = format!("{package}.{}", item.name);
        // A bare name already offered (an import, a local, or the file's own item) needs no qualified duplicate.
        if self.own.iter().any(|own| own == &item.name) || self.seen.contains(&label) {
            return;
        }
        self.seen.push(label.clone());
        let kind = completion_kind(item.kind);
        let mut json = Json::obj()
            .with("label", label.as_str())
            .with("filterText", item.name.as_str())
            .with("kind", kind)
            .with("detail", item.detail.as_str())
            .with("sortText", format!("{group}{label}"));
        if let Some(docs) = &item.docs {
            self.document(&mut json, &label, docs);
        }
        if self.calls
            && matches!(kind, 2 | 3)
            && let Some(parameters) = has_parameters(&item.detail)
        {
            json.set("insertTextFormat", 2);
            if parameters {
                json.set("insertText", format!("{}($0)", item.name));
                json.set(
                    "command",
                    Json::obj().with("title", "Signature help").with("command", "editor.action.triggerParameterHints"),
                );
            } else {
                json.set("insertText", format!("{}()$0", item.name));
            }
        } else {
            json.set("insertText", item.name.as_str());
        }
        json.set("additionalTextEdits", Json::Arr(vec![edit]));
        self.items.push(json);
    }

    /// Snippet items; without the client's support, nothing (the keywords are added as plain words).
    fn snippets(&mut self, list: &[(&str, &str, &str)]) {
        if !self.snippets {
            return;
        }
        for (label, body, what) in list {
            if self.seen.iter().any(|s| s == label) {
                continue;
            }
            self.seen.push(label.to_string());
            self.items.push(
                Json::obj()
                    .with("label", *label)
                    .with("kind", 15)
                    .with("detail", *what)
                    .with("insertText", *body)
                    .with("insertTextFormat", 2)
                    .with("sortText", format!("5{label}")),
            );
        }
    }
}

/// Whether a function's declaration (`fn add(a: i32, b: i32): i32`) takes parameters besides `self`; `None` when it
/// does not read as a function.
fn has_parameters(detail: &str) -> Option<bool> {
    let params = parameter_list(detail)?;
    Some(params.iter().any(|p| !is_self_param(p)))
}

/// Whether a function's declaration takes `self` first (a method, not an associated function).
fn takes_self(detail: &str) -> bool {
    parameter_list(detail).is_some_and(|p| p.first().is_some_and(|p| is_self_param(p)))
}

fn is_self_param(p: &str) -> bool {
    matches!(p.trim(), "self" | "mut self" | "own self" | "&self" | "&mut self")
}

/// The parameters of a function's declaration, as written.
fn parameter_list(detail: &str) -> Option<Vec<String>> {
    let at = detail.find("fn ")? + 3;
    let rest = &detail[at..];
    // The `(` of the parameter list: after the name and its generic parameters.
    let mut depth = 0i32;
    let mut open = None;
    for (i, c) in rest.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            '(' if depth == 0 => {
                open = Some(i);
                break;
            }
            _ => {}
        }
    }
    let open = open?;
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    for c in rest[open + 1..].chars() {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' if depth == 0 => {
                if !current.trim().is_empty() {
                    out.push(current.trim().to_string());
                }
                return Some(out);
            }
            ')' | '>' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(current.trim().to_string());
                current.clear();
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    None
}

/// Where completion was asked for.
enum Context {
    /// In a `use` declaration.
    Use,
    /// After `x.`; the offset of the dot.
    Member(u32),
    /// After a leading dot (`.Red`, `.new(3)`): the offset of the dot. The members are those of the type the position
    /// expects (LS12).
    Leading(u32),
    /// At a field's name inside a struct literal's braces (`Point { x: 1, `, `.{ x: 1, `): the struct the literal builds
    /// and the `{`'s token index. The members are the struct's fields the literal has not written, then the names in
    /// scope for shorthand (LS12).
    Field { owner: String, brace: usize },
    /// At the start of a function's parameter: the first one, and whether the function is a method.
    Parameter { first: bool, method: bool },
    /// In the `: A, B` list after `struct Name` or `enum Name`, at the start of a name.
    Derives,
    /// Inside `#[...]`, at an annotation name.
    Annotation,
    /// Inside `#[Name(...)]`, at a named argument.
    AnnotationArg { owner: String, paren: usize },
    /// After `#[Name(field: `: the field's value.
    AnnotationValue { owner: String, field: String },
    /// In an `annotation` declaration's head.
    AnnotationHead(annotations::Head),
    /// After `x.has<` or `x.get<`: an annotation (RFL18).
    Query { get: bool },
    /// Where a type is written: a `let` annotation, a parameter's or a return type, a field's type (LS12).
    Type,
    /// Where an interface is named: a generic bound, a `where` clause, an interface's `requires` list, an impl block's
    /// `Type: ` at the top level, or the interface after `any` or `impl` (LS12).
    Bound,
    /// The name a declaration is introducing: nothing to offer.
    NewName,
    /// At the start of a line at the top level.
    Item,
    /// At the start of a line inside an impl block, an interface, or a derive.
    MethodItem,
    /// At the start of a line inside a body.
    Statement,
    /// Anywhere else: an expression or a type.
    Expression,
}

/// What kind of block a `{` opens, from the tokens before it.
#[derive(PartialEq)]
enum Block {
    /// An impl block, an interface, or a derive: methods go inside.
    Methods,
    /// A struct, an enum, or another declaration that is not code.
    Declaration,
    /// A function's or test's body, or a block inside one.
    Code,
}

/// The unmatched `{`s before token `end`, outermost first, with what each opens.
fn open_blocks(text: &str, ix: &FileIndex, end: usize) -> Vec<(usize, Block)> {
    let mut stack: Vec<usize> = Vec::new();
    for (i, t) in ix.tokens[..end].iter().enumerate() {
        match t.kind {
            Tk::LBrace => stack.push(i),
            Tk::RBrace => {
                stack.pop();
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (depth, &brace) in stack.iter().enumerate() {
        let kind = if depth > 0 {
            match out.last() {
                Some((_, Block::Methods)) => Block::Code,
                Some((_, Block::Code)) => Block::Code,
                _ => Block::Declaration,
            }
        } else {
            top_level_block(text, ix, brace)
        };
        out.push((brace, kind));
    }
    out
}

/// What a top-level `{` at token `brace` opens: the first token of its header says. The header is the last line
/// before the brace that starts at the first column with a word (a top-level item does), after the previous `}`.
fn top_level_block(text: &str, ix: &FileIndex, brace: usize) -> Block {
    let after = ix.tokens[..brace].iter().rposition(|t| t.kind == Tk::RBrace).map_or(0, |i| i + 1);
    let column_0 = |t: &Tok| t.lo == 0 || text.as_bytes().get(t.lo as usize - 1) == Some(&b'\n');
    let start = (after..brace)
        .rev()
        .find(|&i| {
            let t = &ix.tokens[i];
            column_0(t) && matches!(t.kind, Tk::Keyword(_) | Tk::Ident(_) | Tk::SelfType)
        })
        .unwrap_or(after);
    let mut head = ix.tokens[start..brace].iter().map(|t| &t.kind);
    let mut first = head.next();
    while matches!(first, Some(Tk::Keyword("priv" | "unsafe"))) {
        first = head.next();
    }
    match first {
        Some(Tk::Keyword("interface")) => Block::Methods,
        Some(Tk::Keyword("fn" | "const")) => Block::Code,
        Some(Tk::Ident(word)) if word == "c" => Block::Code,
        Some(Tk::Ident(word)) if word == "test" || word == "bench" => Block::Code,
        Some(Tk::Ident(word)) if word == "annotation" => Block::Declaration,
        Some(Tk::Ident(_) | Tk::SelfType) => Block::Methods,
        _ => Block::Declaration,
    }
}

/// The index of the unmatched `(` before token `end` that is still open at it, with the number of commas at its
/// depth after it.
fn open_paren(ix: &FileIndex, end: usize) -> Option<(usize, u32)> {
    let mut depth = 0i32;
    let mut commas = 0u32;
    for ti in (0..end).rev() {
        match ix.tokens[ti].kind {
            Tk::RParen | Tk::RBracket => depth += 1,
            Tk::LBracket if depth > 0 => depth -= 1,
            Tk::LParen if depth > 0 => depth -= 1,
            Tk::LParen => return Some((ti, commas)),
            Tk::LBrace | Tk::RBrace | Tk::LBracket => return None,
            Tk::Comma if depth == 0 => commas += 1,
            _ => {}
        }
    }
    None
}

/// Whether the `(` at token `open` starts a function declaration's parameters, and whether that function is an
/// extension method (`fn Type.name(`).
fn declares_function(ix: &FileIndex, open: usize) -> Option<bool> {
    let mut i = open.checked_sub(1)?;
    if ix.tokens[i].kind == Tk::Gt {
        // Skip the generic parameters.
        let mut depth = 0;
        loop {
            match ix.tokens[i].kind {
                Tk::Gt => depth += 1,
                Tk::Lt => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            i = i.checked_sub(1)?;
        }
        i = i.checked_sub(1)?;
    }
    ix.tokens[i].ident()?;
    let mut extension = false;
    let mut j = i.checked_sub(1)?;
    // `fn Type.name` and `fn List<T>.name`: walk back over the receiver's type path.
    while ix.tokens[j].kind != Tk::Keyword("fn") {
        if !matches!(ix.tokens[j].kind, Tk::Dot | Tk::Ident(_) | Tk::Lt | Tk::Gt | Tk::Comma | Tk::SelfType) {
            return None;
        }
        extension = true;
        j = j.checked_sub(1)?;
    }
    Some(extension)
}

/// Whether the tokens before `end` are a `struct Name<T>: A, B` or `enum Name: A` head up to its list, so the
/// next word is a name in the list (`spec/derives.md`). A `:` inside the generic parameters is a bound, not the list.
fn in_derive_list(ix: &FileIndex, end: usize) -> bool {
    let mut depth = 0i32;
    let mut colon = false;
    for i in (0..end).rev() {
        match &ix.tokens[i].kind {
            Tk::Gt => depth += 1,
            Tk::Lt => depth -= 1,
            Tk::Colon if depth == 0 => colon = true,
            Tk::Keyword("struct" | "enum") => return colon && depth == 0,
            Tk::Ident(word) if word == "union" => return colon && depth == 0,
            Tk::Ident(_) | Tk::Comma | Tk::Dot | Tk::Colon => {}
            _ => return false,
        }
    }
    false
}

/// Whether the tokens before `end` are inside a bound list: a generic parameter list (`fn f<T: `), a `where` clause, or
/// an interface's `requires` list. The scan stops at the braces and parentheses that close the header.
fn in_bound_list(ix: &FileIndex, end: usize) -> bool {
    let mut depth = 0i32;
    for i in (0..end).rev() {
        match &ix.tokens[i].kind {
            Tk::LBrace | Tk::RBrace | Tk::LParen | Tk::RParen => return false,
            Tk::Gt => depth += 1,
            Tk::Lt if depth == 0 => return i > 0 && ix.tokens[i - 1].ident().is_some(),
            Tk::Lt => depth -= 1,
            Tk::Keyword("where") => return true,
            Tk::Ident(word) if word.as_str() == "requires" => return true,
            _ => {}
        }
    }
    false
}

/// Whether the tokens before `end` are `let name: `, `let mut name: `, or `const NAME: `: a type annotation.
fn let_annotation(ix: &FileIndex, end: usize) -> bool {
    let kind = |back: usize| end.checked_sub(back).map(|i| &ix.tokens[i].kind);
    if !kind(2).is_some_and(|k| matches!(k, Tk::Ident(_))) {
        return false;
    }
    kind(3) == Some(&Tk::Keyword("let"))
        || kind(3) == Some(&Tk::Keyword("const"))
        || (kind(3) == Some(&Tk::Keyword("mut")) && kind(4) == Some(&Tk::Keyword("let")))
}

/// Whether the tokens before `end` are the `): ` of a function declaration: the colon of its return type.
fn return_type(ix: &FileIndex, end: usize) -> bool {
    let Some(close) = end.checked_sub(2) else { return false };
    if ix.tokens[close].kind != Tk::RParen {
        return false;
    }
    let mut depth = 0i32;
    for i in (0..=close).rev() {
        match ix.tokens[i].kind {
            Tk::RParen => depth += 1,
            Tk::LParen => {
                depth -= 1;
                if depth == 0 {
                    return declares_function(ix, i).is_some();
                }
            }
            _ => {}
        }
    }
    false
}

/// Whether the word before `end` is the first word of its line: `Type: ` written at the start of a line.
fn at_line_start_word(text: &str, ix: &FileIndex, end: usize) -> bool {
    let Some(word) = end.checked_sub(2).map(|i| &ix.tokens[i]) else { return false };
    word.ident().is_some() && text[..word.lo as usize].rsplit('\n').next().is_some_and(|s| s.trim().is_empty())
}

/// The position of a type or an interface, by the word before the cursor (LS12): an interface after `any`, `impl`,
/// `requires`, a `+` in a bound list, a colon in a bound list or at the top level (`Type: ` starts an impl block); a
/// type after a colon that annotates a `let`, a `const`, a return, a field, or (by the caller) a parameter.
fn type_or_bound(text: &str, ix: &FileIndex, end: usize, prev: Option<&Tk>, before: Option<&Tk>) -> Option<Context> {
    let plus = end > 0
        && ix.tokens[end - 1].kind == Tk::Other
        && text.get(ix.tokens[end - 1].lo as usize..ix.tokens[end - 1].hi as usize) == Some("+");
    let names_interface = matches!(prev, Some(Tk::Keyword("any" | "impl")))
        || matches!(prev, Some(Tk::Ident(word)) if word.as_str() == "requires");
    if names_interface || (plus && in_bound_list(ix, end)) {
        return Some(Context::Bound);
    }
    if !matches!(prev, Some(Tk::Colon)) {
        return None;
    }
    if in_bound_list(ix, end) {
        return Some(Context::Bound);
    }
    let blocks = open_blocks(text, ix, end);
    // `Type: ` at the top level, outside any parentheses, starts an impl block's interface.
    if blocks.is_empty() && open_paren(ix, end).is_none() && at_line_start_word(text, ix, end) {
        return Some(Context::Bound);
    }
    let in_declaration = blocks.last().is_some_and(|(_, b)| *b == Block::Declaration);
    if let_annotation(ix, end) || return_type(ix, end) || (in_declaration && matches!(before, Some(Tk::Ident(_)))) {
        return Some(Context::Type);
    }
    None
}

fn context(text: &str, ix: &FileIndex, start: usize) -> Context {
    let line_start = text[..start].rfind('\n').map_or(0, |n| n + 1);
    let line = text[line_start..start].trim_start();
    if line.starts_with("use ") || line.starts_with("priv use ") {
        return Context::Use;
    }
    if start > 0 && text.as_bytes()[start - 1] == b'.' {
        let dot = (start - 1) as u32;
        let leading =
            ix.tokens.iter().position(|t| t.lo == dot && t.kind == Tk::Dot).is_some_and(|i| leading_dot(ix, i));
        return if leading { Context::Leading(dot) } else { Context::Member(dot) };
    }
    // The tokens before the word being completed.
    let end = ix.tokens.partition_point(|t| (t.hi as usize) <= start && (t.lo as usize) < start);
    let prev = end.checked_sub(1).map(|i| &ix.tokens[i].kind);
    let before = end.checked_sub(2).map(|i| &ix.tokens[i].kind);
    match crate::index::annotation_pos(&ix.tokens, end) {
        Some(crate::index::AnnotationPos::Name) => return Context::Annotation,
        Some(crate::index::AnnotationPos::Arg { owner, paren }) => {
            return Context::AnnotationArg { owner, paren };
        }
        None => {}
    }
    if let Some((owner, field)) = annotations::value_position(ix, end) {
        return Context::AnnotationValue { owner, field };
    }
    if let Some(head) = annotations::head_position(text, ix, end, start) {
        return match head {
            annotations::Head::Name => Context::NewName,
            head => Context::AnnotationHead(head),
        };
    }
    if let Some(get) = annotations::query_position(ix, end) {
        return Context::Query { get };
    }
    if let Some((open, commas)) = open_paren(ix, end) {
        let at_start = matches!(prev, Some(Tk::LParen | Tk::Comma));
        if let Some(extension) = declares_function(ix, open) {
            if !at_start {
                // `fn f(x: ` is a parameter's type, and `fn f(x: any ` or `fn f(x: T + ` an interface.
                let fallback = if matches!(prev, Some(Tk::Colon)) { Context::Type } else { Context::Expression };
                return type_or_bound(text, ix, end, prev, before).unwrap_or(fallback);
            }
            let blocks = open_blocks(text, ix, end);
            let method = extension || blocks.last().is_some_and(|(_, b)| *b == Block::Methods);
            return Context::Parameter { first: commas == 0, method };
        }
    }
    if matches!(prev, Some(Tk::Colon | Tk::Comma)) && in_derive_list(ix, end) {
        return Context::Derives;
    }
    match (before, prev) {
        // After `struct Name` comes `:` or the body: nothing to complete.
        (Some(Tk::Keyword("struct" | "enum")), Some(Tk::Ident(_))) => return Context::NewName,
        (_, Some(Tk::Gt)) => {
            // `struct Name<T> `: the generic parameters' `<` follows the name, which follows the keyword.
            let lt = ix.tokens[..end].iter().rposition(|t| t.kind == Tk::Lt);
            if let Some(lt) = lt
                && lt >= 2
                && ix.tokens[lt - 1].ident().is_some()
                && matches!(ix.tokens[lt - 2].kind, Tk::Keyword("struct" | "enum"))
                && !ix.tokens[lt..end].iter().any(|t| matches!(t.kind, Tk::LBrace | Tk::RBrace | Tk::LParen))
            {
                return Context::NewName;
            }
        }
        (_, Some(Tk::Keyword("struct" | "enum" | "interface" | "fn"))) => return Context::NewName,
        _ => {}
    }
    if let Some(context) = type_or_bound(text, ix, end, prev, before) {
        return context;
    }
    if !line.is_empty() {
        return Context::Expression;
    }
    match open_blocks(text, ix, end).last() {
        None => Context::Item,
        Some((_, Block::Methods)) => Context::MethodItem,
        Some((_, Block::Code)) => Context::Statement,
        Some((_, Block::Declaration)) => Context::Expression,
    }
}

/// Where an auto-imported official package's `use` is inserted (`spec/lsp.md`, LS12): after the file's last `use`, or
/// at its top, with a blank line after, when it has none.
struct ImportPlace {
    offset: u32,
    blank_after: bool,
}

/// The `use <package>` an accepted official-package completion inserts, and whether the client applies it.
struct Imports {
    encoding: Encoding,
    place: ImportPlace,
    text: String,
}

impl Imports {
    fn edit(&self, package: &str) -> Json {
        let index = LineIndex::new(&self.text, self.encoding);
        let (line, character) = index.position(self.place.offset);
        let at = position_json(line, character);
        let new_text = use_text(&self.place, package);
        Json::obj().with("range", Json::obj().with("start", at.clone()).with("end", at)).with("newText", new_text)
    }
}

/// Gives the items added since index `from` the edit that loads their package, when there is one.
fn attach_edit(out: &mut Completions, from: usize, edit: Option<&Json>) {
    let Some(edit) = edit else { return };
    for item in &mut out.items[from..] {
        item.set("additionalTextEdits", Json::Arr(vec![edit.clone()]));
    }
}

/// The `use <path>` line, placed where `place` says.
fn use_text(place: &ImportPlace, path: &str) -> String {
    if place.blank_after { format!("use {path}\n\n") } else { format!("use {path}\n") }
}

/// The byte offset and the text of a `use <path>` line in `text`, for a code action that imports an official package
/// (`http`) or one of its items (`http.Client`): the place a completion's edit uses too (`spec/lsp.md`, LS12, LS18).
pub(crate) fn use_at(text: &str, ix: &FileIndex, path: &str) -> (u32, String) {
    let place = import_place(text, ix);
    (place.offset, use_text(&place, path))
}

/// After the last `use` declaration's line, or at the start of a file with none. A `use` spans more than one line
/// only for a `.{...}` list, whose `}` ends it; a trailing comment stays on its own line.
fn import_place(text: &str, ix: &FileIndex) -> ImportPlace {
    match ix.uses.iter().map(|u| u.span.1).max() {
        Some(mut offset) => {
            while (offset as usize) < text.len() && text.as_bytes()[offset as usize] != b'\n' {
                offset += 1;
            }
            if (offset as usize) < text.len() {
                offset += 1;
            }
            ImportPlace { offset, blank_after: false }
        }
        None => ImportPlace { offset: 0, blank_after: true },
    }
}

pub fn completion(server: &mut Server, params: &Json) -> Reply {
    let (i, path) = server.document(params, false)?;
    server.analyzed(i)?;
    let offset = server.offset(i, &path, params.get("position"))?;
    let text = server.packages[i].text(&path).unwrap_or("").to_string();
    let mut start = offset as usize;
    while start > 0 && (text.as_bytes()[start - 1].is_ascii_alphanumeric() || text.as_bytes()[start - 1] == b'_') {
        start -= 1;
    }
    let mut end = offset as usize;
    while end < text.len() && (text.as_bytes()[end].is_ascii_alphanumeric() || text.as_bytes()[end] == b'_') {
        end += 1;
    }
    let paren_follows = text.as_bytes().get(end) == Some(&b'(');
    let snippets = server.caps.snippets;
    let official = server.official();
    let encoding = server.encoding;
    // At edition 2027 a receiver is `self`, `&self`, or `&mut self` (`spec/reference-parameters.md`, BP4).
    let references = server.packages[i].db.edition_of(&path) >= carrot_query::Edition::E2027;
    let ix = Resolver::new(&mut server.packages[i]).index(&path).unwrap_or_default();
    let prefix = &text[start..offset as usize];
    let imports = Imports { encoding, place: import_place(&text, &ix), text: text.clone() };
    let site = Site { path: &path, ix: &ix, offset, prefix, imports: &imports };
    let plain = context(&text, &ix, start);
    // A field name in a struct literal's braces (LS12): the literal builds the struct before its `{`, or for a leading
    // `.{` the type its position expects, which the analysis gives at the dot.
    let literal = match plain {
        Context::Statement | Context::Expression => literal_brace(&text, &ix, start),
        _ => None,
    };
    let literal_type = match literal {
        Some((brace, None)) => literal_owner(&ix, brace + 1),
        Some((_, Some(dot))) => expected_type_at(server, i, &path, &text, &text, dot)?.map(|ty| base_type(&ty)),
        None => None,
    };
    // A leading dot's members are those of the type its position expects, which the analysis gives at the dot.
    let expected = match plain {
        Context::Leading(dot) => {
            let before = ix.tokens.partition_point(|t| t.lo < dot);
            match annotations::value_position(&ix, before) {
                // A leading dot in an annotation's argument expects the field's type.
                Some((owner, field)) => {
                    let mut r = Resolver::new(&mut server.packages[i]);
                    annotations::field_type(&mut r, &official, &path, &ix, &owner, &field).map(|(ty, _)| ty)
                }
                None => {
                    let repaired = repaired_for_completion(&text, &ix, dot);
                    expected_type_at(server, i, &path, &text, &repaired, dot)?
                }
            }
        }
        _ => None,
    };
    // The receiver of a member dot is typed from the text without the dot (see `repaired_receiver_type`).
    let receiver = match plain {
        Context::Member(dot) => member_receiver_type(server, i, &path, &text, &ix, dot)?,
        _ => None,
    };
    let colon_follows = text[end..].trim_start_matches([' ', '\t']).starts_with(':');
    let place = annotations::Place {
        path: &path,
        text: &text,
        ix: &ix,
        start,
        end: ix.tokens.partition_point(|t| (t.hi as usize) <= start && (t.lo as usize) < start),
        paren_follows,
        colon_follows,
        imports: &imports,
    };
    let mut r = Resolver::new(&mut server.packages[i]);
    let all = r.all_items();
    // `Point {` and `.{` build a struct; `match Shape.Circle {` or `if FLAG {` do not, and keep their own context.
    let context = match (literal, literal_type) {
        (Some((brace, _)), Some(owner))
            if all.iter().any(|(_, item)| item.kind == Kind::Struct && item.name == owner) =>
        {
            Context::Field { owner, brace }
        }
        _ => plain,
    };
    let calls = snippets && !paren_follows && !matches!(context, Context::Use);
    let lazy_docs = server.caps.completion_resolve;
    let mut out = Completions {
        items: Vec::new(),
        seen: Vec::new(),
        own: Vec::new(),
        snippets,
        calls,
        lazy_docs,
        docs: HashMap::new(),
    };
    match context {
        Context::Use => {
            let line_start = text[..start].rfind('\n').map_or(0, |n| n + 1);
            use_completions(&mut r, &path, text[line_start..start].trim_start(), &mut out);
        }
        Context::Member(dot) => {
            member_completions(&mut r, &official, &imports, &path, &ix, &text, dot, receiver, &mut out);
        }
        Context::Leading(_) => {
            leading_completions(&mut r, &path, expected.as_deref(), &mut out);
        }
        Context::Field { owner, brace } => {
            literal_fields(&all, &owner, &ix, brace, start, &mut out);
            scope_completions(&mut r, &official, &site, Scope::Values, &mut out);
        }
        Context::Parameter { first, method } => {
            if first && method {
                let receivers = if references {
                    [
                        ("&self", "read the receiver"),
                        ("&mut self", "change the receiver"),
                        ("self", "consume the receiver"),
                    ]
                } else {
                    [
                        ("self", "read the receiver"),
                        ("mut self", "change the receiver"),
                        ("own self", "consume the receiver"),
                    ]
                };
                for (label, what) in receivers {
                    out.add(label, 14, what, None, 0);
                }
            }
            let words: &[&str] = if references { &["mut"] } else { &["mut", "own"] };
            for word in words {
                out.add(word, 14, "keyword", None, 1);
            }
        }
        Context::Derives => {
            // `C` is a record layout marker, not an interface or an enum derive.
            let record = ix.tokens[..place.end].iter().rev().find_map(|token| match &token.kind {
                Tk::Keyword("struct") => Some("struct"),
                Tk::Keyword("enum") => Some("enum"),
                Tk::Ident(word) if word == "union" => Some("union"),
                _ => None,
            });
            if matches!(record, Some("struct" | "union")) {
                out.add("C", 14, "C ABI record layout", None, 0);
            }
            // Unions accept only the layout marker, not derived or user interfaces.
            if record != Some("union") {
                derive_completions(&mut r, &official, &imports, &path, &ix, &mut out);
            }
        }
        Context::Annotation => annotations::names(&mut r, &official, &place, &mut out),
        Context::AnnotationArg { owner, paren } => {
            annotations::arguments(&mut r, &official, &place, &owner, paren, &mut out)
        }
        Context::AnnotationValue { owner, field } => {
            annotations::values(&mut r, &official, &place, &owner, &field, &mut out)
        }
        Context::AnnotationHead(head) => annotations::head(&mut r, &official, &place, &head, &mut out),
        Context::Query { get } => {
            annotations::references(&mut r, &official, &place, &[], &mut out);
            if get {
                scope_completions(&mut r, &official, &site, Scope::Types, &mut out);
            }
        }
        Context::NewName => {}
        Context::Type => {
            scope_completions(&mut r, &official, &site, Scope::Types, &mut out);
        }
        Context::Bound => {
            scope_completions(&mut r, &official, &site, Scope::Interfaces, &mut out);
        }
        Context::Item => {
            out.snippets(ITEM_SNIPPETS);
            scope_completions(&mut r, &official, &site, Scope::Values, &mut out);
        }
        Context::MethodItem => {
            out.snippets(METHOD_SNIPPETS);
            scope_completions(&mut r, &official, &site, Scope::Values, &mut out);
        }
        Context::Statement => {
            out.snippets(STATEMENT_SNIPPETS);
            scope_completions(&mut r, &official, &site, Scope::Values, &mut out);
        }
        Context::Expression => {
            scope_completions(&mut r, &official, &site, Scope::Values, &mut out);
        }
    }
    let mut items = out.items;
    server.completion_docs = out.docs;
    items.sort_by(|a, b| a.get("sortText").as_str().cmp(&b.get("sortText").as_str()));
    Ok(Json::obj().with("isIncomplete", false).with("items", Json::Arr(items)))
}

/// After `use a.b.`: the modules and items below `a.b`; at the start, the modules and packages.
fn use_completions(r: &mut Resolver, path: &str, line: &str, out: &mut Completions) {
    let Some(package) = r.p.package_of(path) else { return };
    let after = line.trim_start_matches("priv ").trim_start_matches("use ").trim();
    let written = after.split('{').next().unwrap_or(after);
    let segments: Vec<String> =
        written.split('.').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect();
    let complete = if written.ends_with('.') || after.contains('{') {
        segments.clone()
    } else {
        segments[..segments.len().saturating_sub(1)].to_vec()
    };
    for (module, _) in r.p.visible_modules(package) {
        if module.len() > complete.len() && module[..complete.len()] == complete[..] {
            out.add(&module[complete.len()], 9, &format!("module {}", module.join(".")), None, 0);
        }
    }
    if complete.is_empty() {
        out.add("std", 9, "the standard library", None, 1);
    } else if let Some(file) = r.p.module_file(package, &complete)
        && let Some(ix) = r.index(&file)
    {
        for item in ix.items.iter().filter(|i| i.parent.is_none() && !i.is_priv) {
            out.item(item, 1);
        }
    }
}

/// The type of a literal receiver, from its spelling: `"text"` is a `str` (an interpolated one a `String`), `'c'` a
/// `char`, `1.5` an `f64`, `7` an `i32`, and `true` a `bool`.
fn literal_type(text: &str, tok: &Tok) -> Option<&'static str> {
    let spelled = text.get(tok.lo as usize..tok.hi as usize).unwrap_or("");
    match &tok.kind {
        Tk::Str if spelled.contains('{') => Some("String"),
        Tk::Str => Some("str"),
        Tk::Num if spelled.starts_with('\'') => Some("char"),
        Tk::Num if !spelled.starts_with("0x") && spelled.contains(['.', 'e', 'E']) => Some("f64"),
        Tk::Num => Some("i32"),
        Tk::Keyword("true" | "false") => Some("bool"),
        _ => None,
    }
}

/// After `x.`: a module's items, a type's variants and associated functions, or a value's fields and methods. An
/// official package is a module even before anything imports it: the index (`official.rs`) answers for it.
#[allow(clippy::too_many_arguments)]
fn member_completions(
    r: &mut Resolver,
    official: &OfficialIndex,
    imports: &Imports,
    path: &str,
    ix: &FileIndex,
    text: &str,
    dot: u32,
    receiver_ty: Option<String>,
    out: &mut Completions,
) {
    let Some(ti) = ix.tokens.iter().position(|t| t.hi == dot) else { return };
    let receiver = ix.tokens[ti].clone();
    // A name after a `.` is a member of the value before it, so it is never a local, a module, or a type.
    let member = dot_before(ix, ti);

    if let Tk::Ident(name) = &receiver.kind
        && !member
    {
        // The answering analysis may be older than the text: its offsets are mapped.
        // Text typed since that analysis has no position in it, so a local declared before it still says the name is a
        // value (`list.` is not the `list` module when a local `list` is in scope).
        let is_value = Answering::of(r.p, path).is_some_and(|a| {
            a.old_offset(receiver.lo)
                .and_then(|at| a.analysis.resolve_at(path, at))
                .is_some_and(|x| matches!(x.kind, DefinitionKind::Local | DefinitionKind::Parameter))
                || a.local_before(path, name, receiver.lo).is_some()
        });
        if !is_value {
            // `fn f(): args.` names a type, and `T: args.` an interface: the module's functions are not offered there.
            let admits = |kind: Kind| match context(text, ix, receiver.lo as usize) {
                Context::Type => kind.is_type() || kind == Kind::Interface,
                Context::Bound => kind == Kind::Interface,
                _ => !matches!(kind, Kind::Method | Kind::Annotation),
            };
            let file = module_file_named(r, path, ix, name);
            // An official package's root is not in the graph until something imports it; the index holds the API
            // either way, the root's re-exports included. A local module or a path or git dependency of the same name
            // resolves to another file and wins.
            if let Some(api) = official.get(name)
                && file.as_deref().is_none_or(|file| official.is_root(name, file))
            {
                // The package is not in the graph until this file loads it: accepting one of its names adds the `use`
                // (`spec/lsp.md`, LS12), as a completion of a bare name does.
                let edit = file.is_none().then(|| imports.edit(name));
                let from = out.items.len();
                for module in &api.modules {
                    out.add(module, 9, &format!("module {name}.{module}"), None, 0);
                }
                for item in &api.items {
                    if admits(item.kind) {
                        out.item(item, 0);
                    }
                }
                attach_edit(out, from, edit.as_ref());
                return;
            }
            if let Some(file) = file
                && let Some(mix) = r.index(&file)
            {
                let foreign = r.p.package_of(&file) != r.p.package_of(path);
                for item in mix.items.iter().filter(|i| i.parent.is_none() && !(foreign && i.is_priv)) {
                    if admits(item.kind) {
                        out.item(item, 0);
                    }
                }
                return;
            }
            let all = r.scoped_items(path, name);
            if all.iter().any(|(_, i)| i.kind.is_type() && i.name == *name) || is_builtin_primitive(name) {
                type_members(&all, name, out);
                type_reflection_members(&all, name, out);
                return;
            }
            if ix.bounds_of(receiver.lo, name).is_some() {
                reflection_members(ReflectKind::Any, out);
                return;
            }
        }
        // A reflection loop variable (`for f in Type.fields`, `for v in Type.variants`, `for p in Type.params`,
        // `for f in v.fields`): its `*Info` fields and methods plus the loop-variable-only member (`f.Type`,
        // `v.fields`, `p.Type`) (`spec/reflection.md`, RFL4, RFL13).
        if let Some(loop_var) = reflect_loop_var(ix, receiver.lo, name) {
            let (info_ty, extra) = match loop_var {
                ReflectLoopVar::Field => {
                    ("FieldInfo", ("Type", 25, "type", "The field's type (`spec/reflection.md`, RFL4)."))
                }
                ReflectLoopVar::Variant => (
                    "VariantInfo",
                    ("fields", 21, "[FieldInfo; N]", "The variant's payload fields (`spec/reflection.md`, RFL13)."),
                ),
                ReflectLoopVar::Param => {
                    ("ParamInfo", ("Type", 25, "type", "The type argument (`spec/reflection.md`, RFL4)."))
                }
            };
            value_members(&r.scoped_items(path, info_ty), info_ty, out);
            out.add(extra.0, extra.1, extra.2, Some(extra.3), 0);
            return;
        }
    }
    // `f.Type.` or `T.Element.`: a type-valued reflection path (`spec/reflection.md`, RFL2).
    if member && matches!(&receiver.kind, Tk::Ident(n) if matches!(n.as_str(), "Type" | "Element")) {
        reflection_members(ReflectKind::Any, out);
        return;
    }
    // `args.Command.` or `geometry.Rect.`: a type named through its module, which has its associated functions and
    // variants as `Command.` does.
    if let Tk::Ident(name) = &receiver.kind
        && member
        && let Tk::Ident(module) = &ix.tokens[ti - 2].kind
        && !dot_before(ix, ti - 2)
    {
        let file = module_file_named(r, path, ix, module);
        let is_value = Answering::of(r.p, path).is_some_and(|a| a.local_before(path, module, receiver.lo).is_some())
            || declaration_before(ix, receiver.lo, module).is_some();
        if !is_value && (file.is_some() || official.get(module).is_some()) {
            let all = r.scoped_items(path, name);
            if all.iter().any(|(_, i)| i.kind.is_type() && i.name == *name) || is_builtin_primitive(name) {
                type_members(&all, name, out);
                type_reflection_members(&all, name, out);
                return;
            }
            if ix.bounds_of(receiver.lo, name).is_some() {
                reflection_members(ReflectKind::Any, out);
                return;
            }
        }
        // A reflection loop variable (`for f in Type.fields`, `for v in Type.variants`, `for p in Type.params`,
        // `for f in v.fields`): its `*Info` fields and methods plus the loop-variable-only member (`f.Type`,
        // `v.fields`, `p.Type`) (`spec/reflection.md`, RFL4, RFL13).
        if let Some(loop_var) = reflect_loop_var(ix, receiver.lo, name) {
            let (info_ty, extra) = match loop_var {
                ReflectLoopVar::Field => {
                    ("FieldInfo", ("Type", 25, "type", "The field's type (`spec/reflection.md`, RFL4)."))
                }
                ReflectLoopVar::Variant => (
                    "VariantInfo",
                    ("fields", 21, "[FieldInfo; N]", "The variant's payload fields (`spec/reflection.md`, RFL13)."),
                ),
                ReflectLoopVar::Param => {
                    ("ParamInfo", ("Type", 25, "type", "The type argument (`spec/reflection.md`, RFL4)."))
                }
            };
            value_members(&r.scoped_items(path, info_ty), info_ty, out);
            out.add(extra.0, extra.1, extra.2, Some(extra.3), 0);
            return;
        }
    }
    // `f.Type.` or `T.Element.`: a type-valued reflection path (`spec/reflection.md`, RFL2).
    if member && matches!(&receiver.kind, Tk::Ident(n) if matches!(n.as_str(), "Type" | "Element")) {
        reflection_members(ReflectKind::Any, out);
        return;
    }
    // `self.` in a method: the members of the type the method belongs to, whether or not the body parses (issue #852).
    if receiver.kind == Tk::SelfValue {
        if let Some(owner) = ix.self_owner(receiver.lo) {
            let all = r.scoped_items(path, &owner);
            value_members(&all, &owner, out);
        }
        return;
    }
    // `Self.` in a method or interface default method: associated functions, variants, and reflection members (`spec/reflection.md`, RFL2).
    if receiver.kind == Tk::SelfType {
        if let Some(owner) = ix.self_owner(receiver.lo) {
            let all = r.scoped_items(path, &owner);
            type_members(&all, &owner, out);
            type_reflection_members(&all, &owner, out);
        } else {
            reflection_members(ReflectKind::Any, out);
        }
        return;
    }
    let all = r.all_items();
    // A value declared with a generic parameter has what its bounds give, whatever an instance's analysis says.
    if let Some(param) = generic_receiver(ix, &all, ti) {
        let bounds: Vec<String> = param.bounds.into_iter().map(|(name, _)| name).collect();
        bound_members(&all, &param.name, &bounds, out);
        return;
    }
    let ty = receiver_ty.or_else(|| receiver_type(Answering::of(r.p, path).as_ref(), ix, &all, path, text, ti));
    // A literal's spelling says its type when the analysis has not seen it yet.
    let ty = match (ty, literal_type(text, &receiver)) {
        (Some(ty), _) => ty,
        (None, Some(literal)) => literal.to_string(),
        (None, None) => return,
    };
    let param = base_type(&ty);
    match ix.bounds_of(receiver.lo, &param) {
        // A generic parameter (`s: S` with `S: Serializer`): the methods of its bounds.
        Some(bounds) => bound_members(&all, &param, &bounds, out),
        None => value_members(&r.scoped_items(path, &ty), &ty, out),
    }
}

/// The type of the receiver of the member dot at `dot`, cheapest answer first: the last analysis and the declarations
/// ([`receiver_type`]), then [`repaired_receiver_type`], which analyzes the text again (a file that does not parse is
/// checked without the memo, so that is the costly one). A receiver that no `let` or parameter in sight declares is a
/// module, a type, or a name nothing types, and is not worth it.
fn member_receiver_type(
    server: &mut Server,
    i: usize,
    path: &str,
    text: &str,
    ix: &FileIndex,
    dot: u32,
) -> Result<Option<String>, ReqError> {
    let Some(ti) = ix.tokens.iter().position(|t| t.hi == dot) else { return Ok(None) };
    let mut r = Resolver::new(&mut server.packages[i]);
    let all = r.all_items();
    if let Some(ty) = receiver_type(Answering::of(r.p, path).as_ref(), ix, &all, path, text, ti) {
        return Ok(Some(ty));
    }
    let receiver = &ix.tokens[ti];
    let known = match &receiver.kind {
        Tk::Ident(name) => declaration_before(ix, receiver.lo, name).is_some() || dot_before(ix, ti),
        Tk::RParen | Tk::RBracket => true,
        _ => false,
    };
    if known { repaired_receiver_type(server, i, path, text, ix, dot) } else { Ok(None) }
}

/// The type of the receiver of the member dot at `dot` (`x.`, `x.na`), from an analysis of the text without the dot and
/// the member name typed after it: the line being typed does not parse with them, and a file that does not parse has no
/// typed tree, but the receiver alone does, so the cursor's own expression is typed whatever the rest of the file holds
/// (`spec/lsp.md`, LS12). `None` when the receiver is not an expression the analysis types (a module, a type name, a
/// file that still does not parse): the stale analysis and the declarations answer then. The document's text is put
/// back before the answer, as in [`expected_type_at`].
fn repaired_receiver_type(
    server: &mut Server,
    i: usize,
    path: &str,
    text: &str,
    ix: &FileIndex,
    dot: u32,
) -> Result<Option<String>, ReqError> {
    let Some(receiver) = ix.tokens.iter().find(|t| t.hi == dot) else { return Ok(None) };
    let after = dot as usize + 1;
    if text.as_bytes().get(dot as usize) != Some(&b'.') {
        return Ok(None);
    }
    let word = text.as_bytes()[after..].iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'_').count();
    let repaired = format!("{}{}", &text[..dot as usize], &text[after + word..]);
    expected_type_at(server, i, path, text, &repaired, receiver.lo)
}

/// The type a leading dot at `dot` stands for: the type its position expects (`spec/target-typing.md`). `repaired` is
/// the text analyzed: the document's own, or [`repaired_for_completion`]'s with a placeholder. The document's text is
/// put back before the answer is returned, so the server's state is the document's again.
pub(crate) fn expected_type_at(
    server: &mut Server,
    i: usize,
    path: &str,
    text: &str,
    repaired: &str,
    dot: u32,
) -> Result<Option<String>, ReqError> {
    server.packages[i].set_text(path, repaired);
    let analyzed = server.analyzed(i);
    let ty = server.packages[i].current().and_then(|a| a.type_at(path, dot)).map(|t| t.ty);
    server.packages[i].set_text(path, text);
    analyzed?;
    server.analyzed(i)?;
    Ok(ty.filter(|ty| usable(ty)))
}

/// The text with a placeholder name after the dot at `dot`, and the closing brackets its line still needs before the
/// dot's end: `name(.` becomes `name(.__complete)`, and `Point { x: .` becomes `Point { x: .__complete}`. A bracket the
/// line closes after the dot is counted, so an editor that closed it already is not closed twice (LS12).
fn repaired_for_completion(text: &str, ix: &FileIndex, dot: u32) -> String {
    let line_start = text[..dot as usize].rfind('\n').map_or(0, |n| n + 1);
    let line_end = text[dot as usize..].find('\n').map_or(text.len(), |n| dot as usize + n) as u32;
    let mut open: Vec<char> = Vec::new();
    for t in ix.tokens.iter().filter(|t| t.lo as usize >= line_start && t.hi <= dot) {
        match t.kind {
            Tk::LParen => open.push(')'),
            Tk::LBracket => open.push(']'),
            Tk::LBrace => open.push('}'),
            Tk::RParen | Tk::RBracket | Tk::RBrace => {
                open.pop();
            }
            _ => {}
        }
    }
    for t in ix.tokens.iter().filter(|t| t.lo > dot && t.hi <= line_end) {
        if matches!(t.kind, Tk::RParen | Tk::RBracket | Tk::RBrace) {
            open.pop();
        }
    }
    let at = dot as usize + 1;
    let closers: String = open.iter().rev().collect();
    format!("{}__complete{}{}", &text[..at], closers, &text[at..])
}

/// After a leading dot: the members of the type its position expects, as `T.` offers them: its variants and its
/// associated functions (`.Red`, `.new(3)`, TT6), and the variants of `Option` (`Some`, `None`) or of `Result` (`Ok`,
/// `Err`, TT14).
fn leading_completions(r: &mut Resolver, path: &str, expected: Option<&str>, out: &mut Completions) {
    let Some(ty) = expected else { return };
    let base = base_type(ty);
    match base.as_str() {
        "Option" => {
            out.add("Some", 20, ".Some(value): Option", None, 0);
            out.add("None", 20, ".None: Option", None, 0);
        }
        "Result" => {
            out.add("Ok", 20, ".Ok(value): Result", None, 0);
            out.add("Err", 20, ".Err(error): Result", None, 0);
        }
        _ => {}
    }
    let all = r.scoped_items(path, &base);
    type_members(&all, &base, out);
}

/// The `{` of the struct literal a field name at `start` is written in (LS12): the name starts an entry, after a `{` or
/// a `,`, inside a code body. Its token index, and the offset of the dot when the `{` is a leading `.{`.
fn literal_brace(text: &str, ix: &FileIndex, start: usize) -> Option<(usize, Option<u32>)> {
    let end = ix.tokens.partition_point(|t| (t.hi as usize) <= start && (t.lo as usize) < start);
    if !matches!(end.checked_sub(1).map(|i| &ix.tokens[i].kind), Some(Tk::LBrace | Tk::Comma)) {
        return None;
    }
    // A struct's own declaration (`struct Point { x: i32 }`) is not a literal: only a code body holds one.
    if !matches!(open_blocks(text, ix, end).last(), Some((_, Block::Code))) {
        return None;
    }
    let brace = enclosing_brace(ix, end)?;
    let dot = brace.checked_sub(1).filter(|&d| ix.tokens[d].kind == Tk::Dot && leading_dot(ix, d));
    Some((brace, dot.map(|d| ix.tokens[d].lo)))
}

/// The fields of struct `owner` that the literal whose `{` is token `brace` has not written yet, then the names in
/// scope for shorthand (`Point { x, y }`). A name starting an entry of the literal is written, except the one being
/// completed, at byte `start`.
fn literal_fields(
    all: &[(String, Item)],
    owner: &str,
    ix: &FileIndex,
    brace: usize,
    start: usize,
    out: &mut Completions,
) {
    let mut written: Vec<String> = Vec::new();
    let mut depth = 0i32;
    for (i, t) in ix.tokens.iter().enumerate().skip(brace + 1) {
        match t.kind {
            Tk::LParen | Tk::LBracket | Tk::LBrace => depth += 1,
            Tk::RParen | Tk::RBracket => depth -= 1,
            Tk::RBrace if depth == 0 => break,
            Tk::RBrace => depth -= 1,
            _ => {
                let entry = matches!(ix.tokens[i - 1].kind, Tk::LBrace | Tk::Comma);
                if let Some(name) = t.ident()
                    && depth == 0
                    && entry
                    && t.lo as usize != start
                {
                    written.push(name.to_string());
                }
            }
        }
    }
    for (_, item) in all.iter().filter(|(_, i)| i.kind == Kind::Field && i.owner.as_deref() == Some(owner)) {
        if !written.contains(&item.name) {
            out.item(item, 0);
        }
    }
}

/// Whether a type the analysis reports can be used: an error type says nothing about the value.
fn usable(ty: &str) -> bool {
    !ty.is_empty() && !ty.contains("{error}")
}

/// The type of the value the expression ending at token `ti` has, for a member completion (LS12). The typed tree
/// answers first, when it holds the expression and types it. Otherwise the chain is read from the declarations: the
/// root's type (a local, a parameter, or `self`), then each field's declared type and each method's return type. So
/// `resp.body.` and `client.send(req).` resolve while the member after the dot is still missing (issue #879).
pub(crate) fn receiver_type(
    a: Option<&Answering<'_>>,
    ix: &FileIndex,
    all: &[(String, Item)],
    path: &str,
    text: &str,
    ti: usize,
) -> Option<String> {
    let tok = &ix.tokens[ti];
    if let Some(ty) = a.and_then(|a| a.type_ending_at(path, tok.lo, tok.hi)).filter(|t| usable(t)) {
        return Some(ty);
    }
    match &tok.kind {
        Tk::SelfValue => ix.self_owner(tok.lo),
        // `Color.Red` (enum variant) or `resp.body` (struct field).
        Tk::Ident(name) if dot_before(ix, ti) => {
            let prev = ti.checked_sub(2)?;
            if let Tk::Ident(owner) = &ix.tokens[prev].kind
                && names_type(a, ix, all, path, prev, owner)
                && all
                    .iter()
                    .any(|(_, i)| i.kind == Kind::Variant && i.owner.as_deref() == Some(owner) && i.name == *name)
            {
                return Some(owner.clone());
            }
            let owner = base_type(&receiver_type(a, ix, all, path, text, prev)?);
            field_type(all, &owner, name)
        }
        // `pair.0`: the tuple element's type, read from the tuple before the dot.
        Tk::Num if dot_before(ix, ti) => {
            let idx: usize = text.get(tok.lo as usize..tok.hi as usize)?.parse().ok()?;
            let owner = receiver_type(a, ix, all, path, text, ti.checked_sub(2)?)?;
            tuple_elements(&owner).into_iter().nth(idx)
        }
        Tk::Ident(name) => a
            .and_then(|a| a.local_before(path, name, tok.lo))
            .filter(|t| usable(t))
            .or_else(|| ix.parameter_type(tok.lo, name))
            .or_else(|| declared_type(ix, all, text, tok.lo, name))
            .or_else(|| closure_param_type(a, ix, all, path, text, tok.lo, name)),
        // `[1, 2]`: an array literal, typed by its first element (`[_]` when that is not a literal). The typed tree
        // answers first; this holds when the line being typed has no tree yet.
        Tk::RBracket => {
            let open = open_before(ix, ti, Tk::LBracket, Tk::RBracket)?;
            let indexes = open.checked_sub(1).is_some_and(|b| {
                matches!(ix.tokens[b].kind, Tk::Ident(_) | Tk::RParen | Tk::RBracket | Tk::SelfValue)
                    && ix.tokens[b].hi == ix.tokens[open].lo
            });
            if indexes {
                return None;
            }
            Some(array_literal_type(ix, text, open))
        }
        // `client.send(req)` or `read(req)`: the return type of the method or function called. Explicit type
        // arguments (`m.get<u32>("n")`, `.collect<List<i32>>()`) stand for the method's generic parameters.
        Tk::RParen => {
            let open = open_before(ix, ti, Tk::LParen, Tk::RParen)?;
            let (name_at, explicit) = callee_before(ix, text, open)?;
            let callee = ix.tokens[name_at].ident()?;
            if name_at >= 2 && dot_before(ix, name_at) {
                let receiver = name_at - 2;
                // `Self.new()`, `Self.Rgb(1, 2, 3)`: an associated function or payload variant of the enclosing type.
                if ix.tokens[receiver].kind == Tk::SelfType
                    && let Some(owner) = ix.self_owner(ix.tokens[receiver].lo)
                {
                    return method_return(all, &owner, callee, &explicit).or_else(|| {
                        all.iter()
                            .any(|(_, i)| {
                                i.kind == Kind::Variant && i.owner.as_deref() == Some(&owner) && i.name == callee
                            })
                            .then_some(owner)
                    });
                }
                // `Point.origin()`, `args.Command.new("x")`, `Color.Rgb(1, 2, 3)`: an associated function or payload
                // variant of a type named by the receiver.
                if let Tk::Ident(owner) = &ix.tokens[receiver].kind
                    && names_type(a, ix, all, path, receiver, owner)
                {
                    return method_return(all, owner, callee, &explicit).or_else(|| {
                        all.iter()
                            .any(|(_, i)| {
                                i.kind == Kind::Variant && i.owner.as_deref() == Some(owner) && i.name == callee
                            })
                            .then(|| owner.clone())
                    });
                }
                if let Some(owner) = receiver_type(a, ix, all, path, text, receiver) {
                    return method_return(all, &owner, callee, &explicit);
                }
                // `fs.read_to_string(p)`: a function of a module.
                match &ix.tokens[receiver].kind {
                    Tk::Ident(_) if !dot_before(ix, receiver) => function_return(all, callee),
                    _ => None,
                }
            } else {
                function_return(all, callee)
            }
        }
        // `"a,b".split(",")`: a literal's spelling says its type.
        _ => literal_type(text, tok).map(str::to_string),
    }
}

/// The unmatched `(` before token `ti`: the argument list `ti` is written in.
fn enclosing_paren(ix: &FileIndex, ti: usize) -> Option<usize> {
    let mut depth = 0i32;
    for k in (0..ti).rev() {
        match ix.tokens[k].kind {
            Tk::RParen | Tk::RBracket | Tk::RBrace => depth += 1,
            Tk::LParen if depth == 0 => return Some(k),
            Tk::LBracket | Tk::LBrace if depth == 0 => return None,
            Tk::LParen | Tk::LBracket | Tk::LBrace => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The callee name before the `(` at token `open` and the type arguments written between them: `get` and `["u32"]`
/// for `get<u32>(`.
fn callee_before(ix: &FileIndex, text: &str, open: usize) -> Option<(usize, Vec<String>)> {
    let before = open.checked_sub(1)?;
    if ix.tokens[before].kind != Tk::Gt {
        return ix.tokens[before].ident().map(|_| (before, Vec::new()));
    }
    let lt = open_before(ix, before, Tk::Lt, Tk::Gt)?;
    let name_at = lt.checked_sub(1)?;
    ix.tokens[name_at].ident()?;
    let inner = text.get(ix.tokens[lt].hi as usize..ix.tokens[before].lo as usize)?;
    Some((name_at, crate::index::split_top_level(inner)))
}

/// Whether the identifier at token `ti` names a type rather than a value: no local or parameter declares it, and a
/// type of that name is declared somewhere.
fn names_type(
    a: Option<&Answering<'_>>,
    ix: &FileIndex,
    all: &[(String, Item)],
    path: &str,
    ti: usize,
    name: &str,
) -> bool {
    let tok = &ix.tokens[ti];
    let value = a.is_some_and(|a| a.local_before(path, name, tok.lo).is_some())
        || ix.parameter_type(tok.lo, name).is_some()
        || declaration_before(ix, tok.lo, name).is_some();
    !value && all.iter().any(|(_, i)| i.kind.is_type() && i.name == name)
}

/// The names of the generic parameters a declaration lists after `name`: `["K", "V", "A"]` for
/// `struct Map<K, V, A: Allocator = Global>`, `["T"]` for `fn parse_into<T: Deserialize>(self): T`.
fn generic_names(detail: &str, name: &str) -> Vec<String> {
    let Some((list, _)) = generic_list(detail, name) else { return Vec::new() };
    list.iter()
        .map(|p| p.split([':', '=']).next().unwrap_or("").trim().trim_start_matches("const ").trim().to_string())
        .collect()
}

/// The generic parameters or arguments listed after `name<` in `detail` as written (`["I", "U: Clone"]`), and the
/// text after the closing `>`.
fn generic_list<'a>(detail: &'a str, name: &str) -> Option<(Vec<String>, &'a str)> {
    let at = detail.find(&format!("{name}<"))?;
    let rest = &detail[at + name.len() + 1..];
    let mut depth = 1i32;
    let end = rest.char_indices().find_map(|(i, c)| {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(i)
    })?;
    Some((crate::index::split_top_level(&rest[..end]), &rest[end + 1..]))
}

/// `ty` with each whole word that is one of `names` replaced by the type at the same position of `args`.
fn substitute(ty: &str, names: &[String], args: &[String]) -> String {
    let mut out = String::with_capacity(ty.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        match names.iter().position(|n| n == word.as_str()).and_then(|k| args.get(k)) {
            Some(arg) if !arg.is_empty() && arg != "_" => out.push_str(arg),
            _ => out.push_str(word),
        }
        word.clear();
    };
    for c in ty.chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// The type arguments of a type as written: `["i32"]` for `Option<i32>`, `["String", "i32"]` for `&Map<String, i32>`.
fn type_args(ty: &str) -> Vec<String> {
    let ty = ty.trim().trim_start_matches('&').trim_start_matches("mut ").trim();
    match (ty.find('<'), ty.ends_with('>')) {
        (Some(at), true) => crate::index::split_top_level(&ty[at + 1..ty.len() - 1]),
        _ => Vec::new(),
    }
}

/// The type of the array literal whose `[` is token `open`, by its first element: `[i32; _]` for `[1, 2]`, and `[_; _]`
/// when the first element is not a literal, which only the extensions that fit any element (`[T]`) match.
fn array_literal_type(ix: &FileIndex, text: &str, open: usize) -> String {
    let element = ix.tokens.get(open + 1).and_then(|t| literal_type(text, t)).unwrap_or("_");
    format!("[{element}; _]")
}

/// The type of the local or parameter `name` read from the text before `at`, for a file that has no analysis to say
/// (it never parsed since it was opened): the annotation after the name (`let p: Point`, `xs: [i32]`), or what its
/// initializer says: a struct literal (`Point { ... }`), a call of an associated function (`Point.origin()`) or a
/// function (`make()`) by the type it returns, an array literal by its first element, and a literal alone on its line.
fn declared_type(ix: &FileIndex, all: &[(String, Item)], text: &str, at: u32, name: &str) -> Option<String> {
    let after = declaration_before(ix, at, name)? + 1;
    match &ix.tokens.get(after)?.kind {
        Tk::Colon => {
            let (mut depth, mut end) = (0i32, after + 1);
            while let Some(t) = ix.tokens.get(end) {
                match t.kind {
                    Tk::LParen | Tk::LBracket | Tk::Lt => depth += 1,
                    Tk::RBracket | Tk::Gt => depth -= 1,
                    Tk::RParen if depth == 0 => break,
                    Tk::RParen => depth -= 1,
                    Tk::Comma | Tk::LBrace | Tk::Other if depth == 0 => break,
                    _ => {}
                }
                end += 1;
            }
            let (lo, hi) = (ix.tokens.get(after + 1)?.lo, ix.tokens.get(end.checked_sub(1)?)?.hi);
            text.get(lo as usize..hi as usize).map(|ty| ty.trim().to_string()).filter(|ty| usable(ty))
        }
        Tk::Other if text.get(ix.tokens[after].lo as usize..ix.tokens[after].hi as usize) == Some("=") => {
            initializer_type(ix, all, text, after + 1)
        }
        _ => None,
    }
}

/// The token of the last `let`, parameter, or `mut` binding of `name` before `at` in the function around it.
pub(crate) fn declaration_before(ix: &FileIndex, at: u32, name: &str) -> Option<usize> {
    let function = ix.function_around(at)?;
    (1..ix.tokens.len()).rev().find(|&j| {
        let t = &ix.tokens[j];
        t.ident() == Some(name)
            && t.lo >= function.span.0
            && t.hi <= at
            && matches!(ix.tokens[j - 1].kind, Tk::Keyword("let" | "mut" | "own") | Tk::LParen | Tk::Comma)
    })
}

/// The type of the initializer that starts at token `first` (see [`declared_type`]).
fn initializer_type(ix: &FileIndex, all: &[(String, Item)], text: &str, first: usize) -> Option<String> {
    let head = ix.tokens.get(first)?;
    let next = ix.tokens.get(first + 1);
    match &head.kind {
        Tk::Ident(name) if name.starts_with(|c: char| c.is_ascii_uppercase()) => match next.map(|t| &t.kind) {
            Some(Tk::LBrace) => Some(name.clone()),
            // `Point.origin()` or `List<i32>.new()`: the type the associated function returns.
            Some(Tk::Dot) => method_return(all, name, ix.tokens.get(first + 2)?.ident()?, &[]),
            Some(Tk::Lt) => {
                let close = (first + 1..ix.tokens.len()).find(|&k| ix.tokens[k].kind == Tk::Gt)?;
                let ty = text.get(head.lo as usize..ix.tokens[close].hi as usize)?.to_string();
                (ix.tokens.get(close + 1)?.kind == Tk::Dot).then_some(ty)
            }
            _ => None,
        },
        Tk::Ident(name) if next.is_some_and(|t| t.kind == Tk::LParen) => function_return(all, name),
        Tk::LBracket => Some(array_literal_type(ix, text, first)),
        _ => {
            let literal = literal_type(text, head)?;
            // `1 + x` is not an `i32`: the literal must be the whole initializer.
            let alone = next.is_none_or(|t| text[head.hi as usize..t.lo as usize].contains('\n'));
            alone.then(|| literal.to_string())
        }
    }
}

/// Whether token `i` is a name a `.` touches on its left (`resp.body`, not a name on the next line after a `.`).
fn dot_before(ix: &FileIndex, i: usize) -> bool {
    i > 0 && ix.tokens[i - 1].kind == Tk::Dot && ix.tokens[i - 1].hi == ix.tokens[i].lo
}

/// The `open` bracket matching the `close` one at token `close_at`.
fn open_before(ix: &FileIndex, close_at: usize, open: Tk, close: Tk) -> Option<usize> {
    let mut depth = 0i32;
    for i in (0..=close_at).rev() {
        if ix.tokens[i].kind == close {
            depth += 1;
        } else if ix.tokens[i].kind == open {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// The declared type of a field of `owner` (`body: Body` gives `Body`).
fn field_type(all: &[(String, Item)], owner: &str, name: &str) -> Option<String> {
    let (_, field) =
        all.iter().find(|(_, i)| i.kind == Kind::Field && i.owner.as_deref() == Some(owner) && i.name == name)?;
    field.detail.split_once(':').map(|(_, ty)| ty.trim().to_string()).filter(|ty| usable(ty))
}

/// The method `name` of a value of type `ty`: the type's own methods first, then those of the interfaces it
/// implements, then the `Iterator` adapters an `Iterable` takes.
fn find_method<'a>(all: &'a [(String, Item)], ty: &str, name: &str) -> Option<&'a Item> {
    let owners = Owners::of(ty);
    let own = all.iter().find(|(_, i)| {
        matches!(i.kind, Kind::Method | Kind::InterfaceMethod) && owners.owns(i.owner.as_deref()) && i.name == name
    });
    if let Some((_, m)) = own {
        return Some(m);
    }
    let interfaces = type_interfaces(all, ty);
    let required = with_required(all, &interfaces);
    let iterable = is_iterable(&owners, &interfaces);
    all.iter()
        .find(|(_, i)| {
            i.name == name
                && ((i.kind == Kind::InterfaceMethod && i.owner.as_ref().is_some_and(|o| required.contains(o)))
                    || (iterable && is_iterable_adapter(i)))
        })
        .map(|(_, i)| i)
}

/// A type written in a method's declaration (`ret`), with the method's generic parameters read as the `explicit`
/// arguments of the call and the owner's as the arguments `ty` gives them (`T` of `Option<i32>.unwrap` is `i32`; the
/// element of a slice for `[T]`).
fn instantiate(all: &[(String, Item)], ty: &str, method: &Item, explicit: &[String], ret: &str) -> String {
    let ret = substitute(ret, &generic_names(&method.detail, &method.name), explicit);
    match Owners::of(ty) {
        Owners::Sequence { element, .. } => substitute(&ret, &["T".to_string()], std::slice::from_ref(&element)),
        Owners::Named(base) => match all.iter().find(|(_, i)| i.kind.is_type() && i.name == base) {
            Some((_, decl)) if method.owner.as_deref() == Some(base.as_str()) => {
                substitute(&ret, &generic_names(&decl.detail, &base), &type_args(ty))
            }
            _ => match method.owner.as_deref().and_then(|iface| interface_args(all, ty, &base, iface)) {
                Some((names, args)) => substitute(&ret, &names, &args),
                None => ret,
            },
        },
    }
}

/// The parameters of the interface `iface` and the arguments the impl block of `ty`'s type gives them, read with
/// `ty`'s own arguments: `T` is `&String` for `ClonedIter<Keys<String, i32>, &String>`, whose block is
/// `ClonedIter<I, U> : Iterator<U>` (the item type of an iterator, which only that block says).
fn interface_args(all: &[(String, Item)], ty: &str, base: &str, iface: &str) -> Option<(Vec<String>, Vec<String>)> {
    let (_, decl) = all.iter().find(|(_, i)| i.kind == Kind::Interface && i.name == iface)?;
    let names = generic_names(&decl.detail, iface);
    if names.is_empty() {
        return None;
    }
    let (_, block) = all.iter().find(|(_, i)| {
        i.kind == Kind::Impl && i.owner.as_deref() == Some(base) && i.interface.as_deref() == Some(iface)
    })?;
    let (own, implemented) = generic_list(&block.detail, base)?;
    let own: Vec<String> = own.iter().map(|p| p.split(':').next().unwrap_or("").trim().to_string()).collect();
    let (args, _) = generic_list(implemented, iface)?;
    // A parameter with a default (`A` of `ListIntoIter<T, A>`) may be left out of `ty`.
    let actual = type_args(ty);
    if actual.len() > own.len() {
        return None;
    }
    let args: Vec<String> = args.iter().map(|a| substitute(a, &own, &actual)).collect();
    (args.len() == names.len()).then_some((names, args))
}

/// The return type of the method `name` of a value of type `ty`, read from its declaration (see [`find_method`] and
/// [`instantiate`]; `explicit` are the type arguments written at the call, `T` of `parse_into<Cli>` is `Cli`).
pub(crate) fn method_return(all: &[(String, Item)], ty: &str, name: &str, explicit: &[String]) -> Option<String> {
    let method = find_method(all, ty, name)?;
    let bare = ty.trim().trim_start_matches('&').trim_start_matches("mut ").trim();
    let ret = return_type_of(&method.detail, bare)?;
    Some(instantiate(all, ty, method, explicit, &ret))
}

/// The types of the parameters a declaration lists, `self` left out: `["str", "Fn(Arg): Arg"]` for
/// `fn configure(own self, id: str, edit: Fn(Arg): Arg): Command`.
fn param_types(detail: &str) -> Vec<String> {
    let Some(open) = detail.find('(') else { return Vec::new() };
    // The parameter list's `(` is the first one after the generic parameters.
    let mut depth = 0i32;
    let mut open = open;
    for (i, c) in detail.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            '(' if depth == 0 => {
                open = i;
                break;
            }
            _ => {}
        }
    }
    let rest = &detail[open + 1..];
    let mut depth = 1i32;
    let Some(close) = rest.char_indices().find_map(|(i, c)| {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(i)
    }) else {
        return Vec::new();
    };
    crate::index::split_top_level(&rest[..close])
        .into_iter()
        .filter(|p| {
            let p = p.trim_start_matches("own ").trim_start_matches("mut ").trim();
            p != "self" && !p.starts_with("self:")
        })
        .filter_map(|p| p.split_once(':').map(|(_, ty)| ty.split(" = ").next().unwrap_or(ty).trim().to_string()))
        .collect()
}

/// The parameter types of a function type: `["Arg"]` for `Fn(Arg): Arg` or `FnMut(&T): bool`.
fn fn_type_params(ty: &str) -> Option<Vec<String>> {
    let ty = ty.trim();
    let rest = ["FnOnce(", "FnMut(", "Fn("].iter().find_map(|f| ty.strip_prefix(f))?;
    let mut depth = 1i32;
    let close = rest.char_indices().find_map(|(i, c)| {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(i)
    })?;
    Some(crate::index::split_top_level(&rest[..close]))
}

/// The bound of the generic parameter `name` a declaration lists: `FnMut(T): U` for `F` in
/// `fn map<U, F: FnMut(T): U>(...)`.
fn generic_bound(detail: &str, method: &str, name: &str) -> Option<String> {
    let at = detail.find(&format!("{method}<"))?;
    let rest = &detail[at + method.len() + 1..];
    let mut depth = 1i32;
    let end = rest.char_indices().find_map(|(i, c)| {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(i)
    })?;
    crate::index::split_top_level(&rest[..end])
        .into_iter()
        .find_map(|p| p.strip_prefix(name)?.trim_start().strip_prefix(':').map(|b| b.trim().to_string()))
}

/// The closure parameter `name` that a use at `at` names: the token of the last `name` before `at` in a `|...|`
/// parameter list of the function around it, and the token of the list's opening `|`.
pub(crate) fn closure_param_decl(ix: &FileIndex, text: &str, at: u32, name: &str) -> Option<(usize, usize)> {
    let is_pipe = |k: usize| text.get(ix.tokens[k].lo as usize..ix.tokens[k].hi as usize) == Some("|");
    let min_lo = ix.function_around(at).map_or(0, |f| f.span.0);
    (1..ix.tokens.len()).rev().find_map(|j| {
        let t = &ix.tokens[j];
        if t.lo > at || t.lo < min_lo || t.ident() != Some(name) {
            return None;
        }
        let mut k = j - 1;
        loop {
            if is_pipe(k) {
                // A `|` that closes a list is preceded by its parameters; the opening one is not.
                let opens = k == 0 || !matches!(ix.tokens[k - 1].kind, Tk::Ident(_) | Tk::RParen | Tk::Num);
                return opens.then_some((j, k));
            }
            match ix.tokens[k].kind {
                Tk::Ident(_) | Tk::Comma | Tk::Keyword("mut" | "own") => k = k.checked_sub(1)?,
                _ => return None,
            }
        }
    })
}

/// The type of the closure parameter `name` used at `at`, from the declaration of the method the closure is passed
/// to: `a` in `.configure("v", |a| a.short('v'))` is the `Arg` of `edit: Fn(Arg): Arg`. The checker types closure
/// parameters from the call, and an error earlier in the chain leaves the call, and so the parameter, untyped.
fn closure_param_type(
    a: Option<&Answering<'_>>,
    ix: &FileIndex,
    all: &[(String, Item)],
    path: &str,
    text: &str,
    at: u32,
    name: &str,
) -> Option<String> {
    let (decl, pipe) = closure_param_decl(ix, text, at, name)?;
    let index = ix.tokens[pipe..decl].iter().filter(|t| t.kind == Tk::Comma).count();
    // The call the closure is an argument of, and which argument it is.
    let mut depth = 0i32;
    let mut commas = 0;
    let mut open = None;
    for k in (0..pipe).rev() {
        match ix.tokens[k].kind {
            Tk::RParen | Tk::RBracket | Tk::RBrace => depth += 1,
            Tk::LBracket | Tk::LBrace if depth == 0 => return None,
            Tk::LParen if depth == 0 => {
                open = Some(k);
                break;
            }
            Tk::LParen | Tk::LBracket | Tk::LBrace => depth -= 1,
            Tk::Comma if depth == 0 => commas += 1,
            _ => {}
        }
    }
    let open = open?;
    let (name_at, explicit) = callee_before(ix, text, open)?;
    let callee = ix.tokens[name_at].ident()?;
    if name_at < 2 || !dot_before(ix, name_at) {
        return None;
    }
    let receiver = name_at - 2;
    let owner = match &ix.tokens[receiver].kind {
        Tk::Ident(owner) if names_type(a, ix, all, path, receiver, owner) => owner.clone(),
        _ => receiver_type(a, ix, all, path, text, receiver)?,
    };
    let method = find_method(all, &owner, callee)?;
    let params = param_types(&method.detail);
    let param = params.get(commas)?;
    let fn_ty = match fn_type_params(param) {
        Some(params) => params,
        None => fn_type_params(&generic_bound(&method.detail, &method.name, param.trim())?)?,
    };
    let ty = fn_ty.into_iter().nth(index)?;
    let mut ty = instantiate(all, &owner, method, &explicit, &ty);
    // A method type parameter not named in the receiver or explicit type arguments (such as `B` in
    // `fold(init: B, f: Fn(B, T): B)`) is inferred from an earlier argument whose parameter has that type.
    if is_type_parameter(ty.trim_start_matches('&')) {
        let param_name = ty.trim_start_matches('&');
        if let Some(inferred) = arg_type_for_param(a, ix, all, path, text, open, pipe, &params, param_name) {
            ty = if ty.starts_with('&') { format!("&{inferred}") } else { inferred };
        }
    }
    // An `Iterator` adapter's `T` is the item type, which only the iterator's own declaration says.
    (usable(&ty) && !is_type_parameter(ty.trim_start_matches('&'))).then_some(ty)
}

/// The type of an argument before `pipe` in the call starting at `open` whose parameter type in `params` is
/// `param_name` (for example, `0` gives `i32` for `B` in `.fold(0, |acc, x| ...)`).
#[allow(clippy::too_many_arguments)]
fn arg_type_for_param(
    a: Option<&Answering<'_>>,
    ix: &FileIndex,
    all: &[(String, Item)],
    path: &str,
    text: &str,
    open: usize,
    pipe: usize,
    params: &[String],
    param_name: &str,
) -> Option<String> {
    let mut depth = 0i32;
    let mut arg_idx = 0usize;
    let mut arg_start = open + 1;
    for k in (open + 1)..pipe {
        match ix.tokens[k].kind {
            Tk::LParen | Tk::LBracket | Tk::LBrace => depth += 1,
            Tk::RParen | Tk::RBracket | Tk::RBrace => depth -= 1,
            Tk::Comma if depth == 0 => {
                if params.get(arg_idx).is_some_and(|p| p.trim() == param_name)
                    && k > arg_start
                    && let Some(t) = receiver_type(a, ix, all, path, text, k - 1).filter(|t| usable(t))
                {
                    return Some(t);
                }
                arg_idx += 1;
                arg_start = k + 1;
            }
            _ => {}
        }
    }
    None
}

/// The return type of the function `name`, preferring the file's own over the standard library's.
fn function_return(all: &[(String, Item)], name: &str) -> Option<String> {
    let (_, function) = all
        .iter()
        .filter(|(_, i)| i.kind == Kind::Function && i.owner.is_none() && i.name == name)
        .min_by_key(|(path, _)| path.starts_with("<std>/"))?;
    return_type_of(&function.detail, "")
}

/// The return type a declaration names (`fn send(self, req: Request): Response` gives `Response`), with `Self` read
/// as `owner`; `None` when it names none.
fn return_type_of(detail: &str, owner: &str) -> Option<String> {
    let rest = &detail[detail.find("fn ")? + 3..];
    let (mut angles, mut parens, mut open) = (0i32, 0i32, false);
    let mut after = None;
    for (i, c) in rest.char_indices() {
        match c {
            '<' if !open => angles += 1,
            '>' if !open => angles -= 1,
            '(' if !open && angles == 0 => {
                open = true;
                parens = 1;
            }
            '(' if open => parens += 1,
            ')' if open => {
                parens -= 1;
                if parens == 0 {
                    after = Some(&rest[i + 1..]);
                    break;
                }
            }
            _ => {}
        }
    }
    let ty = after?.trim().strip_prefix(':')?.trim().trim_end_matches('{').trim();
    let ty = ty.split(" where ").next().unwrap_or(ty).trim();
    match ty {
        "" => None,
        _ if owner.is_empty() => Some(ty.to_string()),
        _ => Some(replace_self(ty, owner)),
    }
}

/// Replaces whole-word occurrences of `Self` in `text` with `owner`.
fn replace_self(text: &str, owner: &str) -> String {
    let bytes = text.as_bytes();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if text[i..].starts_with("Self") {
            let before = i > 0 && is_word(bytes[i - 1]);
            let after = i + 4 < bytes.len() && is_word(bytes[i + 4]);
            if !before && !after {
                out.push_str(owner);
                i += 4;
                continue;
            }
        }
        let ch = text[i..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// The associated functions of a type written by name (`String.new`, `Rect.new`) and its variants: what follows
/// `Type.`, those of the interfaces it implements included (`Cli.parse_env` through `struct Cli: Args`). A built-in type's associated functions that the standard library declares as `__type_name` are listed
/// by their name (`f64.parse`, `i32.from_le_bytes`).
fn type_members(all: &[(String, Item)], name: &str, out: &mut Completions) {
    for (_, item) in all.iter().filter(|(_, i)| i.owner.as_deref() == Some(name)) {
        match item.kind {
            Kind::Variant => out.item(item, 0),
            Kind::Method | Kind::InterfaceMethod if !takes_self(&item.detail) => out.item(item, 1),
            _ => {}
        }
    }
    // An interface's associated functions, defaults included; the type's own, listed above, come first.
    for iface in &with_required(all, &type_interfaces(all, name)) {
        for (_, item) in
            all.iter().filter(|(_, i)| i.kind == Kind::InterfaceMethod && i.owner.as_deref() == Some(iface))
        {
            if !takes_self(&item.detail) {
                out.item(item, 1);
            }
        }
    }
    // The standard library's package-private `<type>_<name>` functions and constants are the members the compiler
    // maps `T.name` onto (spec/stdlib.md, "Integer functions" and "Floats").
    let hidden = [format!("{name}_"), format!("{}_", name.to_lowercase())];
    for (_, item) in all.iter().filter(|(p, i)| p.starts_with("<std>/") && i.parent.is_none() && i.is_priv) {
        let Some(short) = hidden.iter().find_map(|h| item.name.strip_prefix(h.as_str())) else { continue };
        if !matches!(item.kind, Kind::Function | Kind::Const) || short.is_empty() {
            continue;
        }
        let detail = item.detail.replacen(&item.name, short, 1);
        out.add(short, completion_kind(item.kind), &detail, item.docs.as_deref(), 1);
    }
}

fn type_reflection_members(all: &[(String, Item)], name: &str, out: &mut Completions) {
    let reflect_kind = if is_builtin_primitive(name) {
        ReflectKind::Primitive
    } else if all.iter().any(|(_, i)| matches!(i.kind, Kind::Struct | Kind::Enum) && i.name == name) {
        ReflectKind::Aggregate
    } else {
        ReflectKind::Any
    };
    reflection_members(reflect_kind, out);
}

#[derive(Clone, Copy)]
enum ReflectKind {
    Aggregate,
    Primitive,
    Any,
}

#[derive(Clone, Copy)]
enum ReflectLoopVar {
    Field,
    Variant,
    Param,
}

fn is_builtin_primitive(name: &str) -> bool {
    matches!(
        name,
        "i8" | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "f32"
            | "f64"
            | "bool"
            | "char"
            | "str"
            | "String"
    )
}

/// Compile-time reflection members of a type (`spec/reflection.md`, RFL2).
fn reflection_members(kind: ReflectKind, out: &mut Completions) {
    out.add("name", 21, "str", Some("The type's short name (`spec/reflection.md`, RFL2)."), 2);
    out.add("path", 21, "str", Some("The type's full module path (`spec/reflection.md`, RFL2)."), 2);
    out.add("size", 21, "usize", Some("The type's size in bytes (`spec/reflection.md`, RFL2)."), 2);
    out.add("align", 21, "usize", Some("The type's alignment in bytes (`spec/reflection.md`, RFL2)."), 2);
    out.add("kind", 21, "TypeKind", Some("The type's `TypeKind` (`spec/reflection.md`, RFL2)."), 2);
    out.add(
        "params",
        21,
        "[ParamInfo; K]",
        Some("The type arguments of a generic instance (`spec/reflection.md`, RFL2)."),
        2,
    );
    if matches!(kind, ReflectKind::Aggregate | ReflectKind::Any) {
        out.add(
            "fields",
            21,
            "[FieldInfo; N]",
            Some("The fields of a struct or elements of a tuple (`spec/reflection.md`, RFL2)."),
            2,
        );
        out.add("variants", 21, "[VariantInfo; M]", Some("The variants of an enum (`spec/reflection.md`, RFL2)."), 2);
    }
    if matches!(kind, ReflectKind::Any) {
        out.add("len", 21, "usize", Some("The length of an array type (`spec/reflection.md`, RFL2)."), 2);
        out.add("Element", 25, "type", Some("The element type of an array or slice (`spec/reflection.md`, RFL2)."), 2);
    }
}

/// Whether `name` is the loop variable of an enclosing `for <name> in <expr>.(fields|variants|params) { ... }` loop
/// at byte offset `at` (`spec/reflection.md`, RFL4, RFL13).
fn reflect_loop_var(ix: &FileIndex, at: u32, name: &str) -> Option<ReflectLoopVar> {
    let tokens = &ix.tokens;
    let limit = tokens.partition_point(|t| t.lo < at);
    let mut found = None;
    let mut i = 0;
    while i + 3 < limit {
        if tokens[i].kind == Tk::Keyword("for")
            && matches!(&tokens[i + 1].kind, Tk::Ident(v) if v == name)
            && tokens[i + 2].kind == Tk::Keyword("in")
        {
            // Find the `{` opening the loop body.
            let mut j = i + 3;
            while j < limit && tokens[j].kind != Tk::LBrace {
                j += 1;
            }
            if j < limit && j >= i + 5 && tokens[j - 2].kind == Tk::Dot {
                let kind = match &tokens[j - 1].kind {
                    Tk::Ident(m) if m == "fields" => Some(ReflectLoopVar::Field),
                    Tk::Ident(m) if m == "variants" => Some(ReflectLoopVar::Variant),
                    Tk::Ident(m) if m == "params" => Some(ReflectLoopVar::Param),
                    _ => None,
                };
                if let Some(kind) = kind {
                    // Check that this loop's `{` is still open at `at`.
                    let mut depth = 0usize;
                    let mut open = true;
                    for t in &tokens[j..limit] {
                        match t.kind {
                            Tk::LBrace => depth += 1,
                            Tk::RBrace => {
                                depth = depth.saturating_sub(1);
                                if depth == 0 {
                                    open = false;
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    if open {
                        found = Some(kind);
                    }
                }
            }
        }
        i += 1;
    }
    found
}

/// The fields and methods of a value of type `ty`: its own, its extension methods, the methods of the
/// interfaces it implements, and the ones an implementation or a derive provides (`to_string` through `Display`,
/// `clone` through `Clone`, `cmp` through `Ord`). An array or a slice has the methods of `[T]` (the compiler's and
/// the extensions of `std/src/slice.ct` that fit its element), and a slice is an `Iterator`, so it has the adapters;
/// a `List` needs `as_slice()` for the slice extensions (`spec/stdlib.md`, "Slices"). An `Iterable` (an array, a
/// `List`, a `Map`, a range, or any type with an `Iterable` block) has the `Iterator` adapters and consumers directly,
/// but not `next` or `next_back` (`spec/iterators.md`, IT10).
/// The element types of a tuple type `(T, U, ...)`, or empty when `ty` is not a non-unit tuple.
fn tuple_elements(ty: &str) -> Vec<String> {
    let shown = ty.trim().trim_start_matches('&').trim();
    if shown.starts_with('(') && shown.ends_with(')') && shown != "()" {
        crate::index::split_top_level(&shown[1..shown.len() - 1])
    } else {
        Vec::new()
    }
}

fn value_members(all: &[(String, Item)], ty: &str, out: &mut Completions) {
    let owners = Owners::of(ty);
    let owner = base_type(ty);
    let owner = owner.as_str();
    for (_, item) in all.iter().filter(|(_, i)| owners.owns(i.owner.as_deref())) {
        match item.kind {
            Kind::Field => out.item(item, 0),
            Kind::Method | Kind::InterfaceMethod if takes_self(&item.detail) => out.item(item, 1),
            _ => {}
        }
    }
    let interfaces = type_interfaces(all, ty);
    // The types the compiler knows without declaring them: tuples and arrays clone and compare, and a range does too
    // and gives its iterator (`spec/stdlib.md`). Every iterator is a `std` struct whose impl blocks say what it
    // implements (issue #1130).
    let shown = ty.trim().trim_start_matches('&').trim();
    let range = matches!(owner, "Range" | "RangeInclusive");
    let elems = tuple_elements(shown);
    let tuple = !elems.is_empty();
    for (i, elem) in elems.iter().enumerate() {
        out.add(&i.to_string(), 5, elem, None, 0);
    }
    if tuple || range || matches!(owners, Owners::Sequence { array: true, .. }) {
        out.add("clone", 2, &format!("fn clone(self): {shown}"), Some("A copy, field by field."), 1);
        out.add("cmp", 2, &format!("fn cmp(self, other: {shown}): Ordering"), Some("The order, through `Ord`."), 1);
    }
    if range {
        out.add("iter", 2, "fn iter(self): RangeIter", Some("Iterates over the range."), 1);
        out.add("into_iter", 2, "fn into_iter(self): RangeIter", Some("Iterates over the range."), 1);
    }
    if is_iterable(&owners, &interfaces) {
        for (_, item) in all.iter().filter(|(_, i)| is_iterable_adapter(i)) {
            out.item(item, 1);
        }
    }
    interface_members(all, &interfaces, owner, out);
}

/// The interfaces a value of type `ty` implements, as far as the declarations say: the interfaces of its impl blocks
/// (`MapIter<I, T, U, F> : Iterator<U>`) and the ones its declaration lists (`struct Point: Clone, Ord`). A slice is an
/// `Iterator` and a `DoubleEndedIterator` (`spec/iterators.md`).
pub(crate) fn type_interfaces(all: &[(String, Item)], ty: &str) -> Vec<String> {
    let owner = base_type(ty);
    let mut interfaces: Vec<String> = all
        .iter()
        .filter(|(_, i)| i.kind == Kind::Impl && i.owner.as_deref() == Some(owner.as_str()))
        .filter_map(|(_, i)| i.interface.clone())
        .collect();
    // An `impl Interface` or `any Interface` value has the interface it names (`spec/existentials.md`).
    let stripped = ty.trim().trim_start_matches('&').trim_start();
    let stripped = stripped.strip_prefix("mut ").unwrap_or(stripped).trim_start();
    if (stripped.starts_with("impl ") || stripped.starts_with("any "))
        && !owner.is_empty()
        && !interfaces.iter().any(|i| i == &owner)
    {
        interfaces.push(owner.clone());
    }
    if let Owners::Sequence { array: false, .. } = Owners::of(ty) {
        interfaces.extend(["Iterator", "DoubleEndedIterator"].map(str::to_string));
    }
    if let Some((_, decl)) = all.iter().find(|(_, i)| i.kind.is_type() && i.name == owner) {
        interfaces.extend(declared_interfaces(&decl.detail));
    }
    interfaces
}

/// Whether a value with these owners and interfaces is an `Iterable` that is not itself an `Iterator`: it takes the
/// `Iterator` adapters directly (`spec/iterators.md`, IT10).
pub(crate) fn is_iterable(owners: &Owners, interfaces: &[String]) -> bool {
    let iterable = matches!(owners, Owners::Sequence { array: true, .. }) || interfaces.iter().any(|i| i == "Iterable");
    iterable && !interfaces.iter().any(|i| i == "Iterator")
}

/// The methods with a `self` receiver that the interfaces declare, those they require included, and the ones the
/// compiler provides through them (`to_string` through `Display`); `owner` is the type they are offered on.
fn interface_members(all: &[(String, Item)], interfaces: &[String], owner: &str, out: &mut Completions) {
    for iface in &with_required(all, interfaces) {
        for (_, item) in
            all.iter().filter(|(_, i)| i.kind == Kind::InterfaceMethod && i.owner.as_deref() == Some(iface))
        {
            if takes_self(&item.detail) {
                out.item(item, 1);
            }
        }
        if let Some((name, detail, docs)) = provided_method(iface, owner) {
            out.add(name, 2, &detail, Some(docs), 1);
        }
    }
}

/// Whether an item is one of the `Iterator` methods an `Iterable` takes directly by calling `iter()` first: every
/// method with a `self` receiver except `next` and `next_back`, which would make the collection a cursor
/// (`spec/iterators.md`, IT10).
pub(crate) fn is_iterable_adapter(item: &Item) -> bool {
    item.kind == Kind::InterfaceMethod
        && item.owner.as_deref() == Some("Iterator")
        && !matches!(item.name.as_str(), "next" | "next_back")
        && takes_self(&item.detail)
}

/// The method the compiler provides on a type through one of the interfaces it implements: its name, its
/// declaration, and what it does.
pub(crate) fn provided_method(iface: &str, owner: &str) -> Option<(&'static str, String, &'static str)> {
    match iface {
        "Display" => Some(("to_string", "fn to_string(self): String".to_string(), "The text `Display` writes.")),
        "Clone" => Some(("clone", format!("fn clone(self): {owner}"), "A copy, through `Clone`.")),
        "Ord" => Some(("cmp", format!("fn cmp(self, other: {owner}): Ordering"), "The order, through `Ord`.")),
        _ => None,
    }
}

/// The interfaces, and every interface one of them requires, directly or not (`Heavy requires Named` makes a `T:
/// Heavy` a `Named` too), each once, in the order they are reached.
pub(crate) fn with_required(all: &[(String, Item)], interfaces: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for iface in interfaces {
        if !out.contains(iface) {
            out.push(iface.clone());
        }
    }
    let mut next = 0;
    while let Some(iface) = out.get(next).cloned() {
        if let Some((_, decl)) = all.iter().find(|(_, i)| i.kind == Kind::Interface && i.name == iface) {
            for required in &decl.requires {
                if !out.contains(required) {
                    out.push(required.clone());
                }
            }
        }
        next += 1;
    }
    out
}

/// The members of a value whose type is the generic parameter `param`: the methods its bounds declare or require
/// (`S: Serializer` gives `serialize_unit`, `serialize_i32`, ...), so `s.` in a body offers what `s` can do, and
/// nothing an instance happens to have beside them. An `Iterable` bound gives `iter()` and not the `Iterator` adapters
/// an `Iterable` type takes directly: the compiler checks a generic body against the bound alone (E0141).
fn bound_members(all: &[(String, Item)], param: &str, bounds: &[String], out: &mut Completions) {
    interface_members(all, bounds, param, out);
}

/// The generic parameter the value that ends at token `ti` is declared with (issue #1134): a parameter or local
/// annotated `x: T`, or a field of `self` declared `item: T`, when `T` is a generic parameter in scope there. A generic
/// body's analysis is an instance's (`x: Dog` for `x: T`), so its members would be the instance's; the bounds are what
/// the body may use.
pub(crate) fn generic_receiver(ix: &FileIndex, all: &[(String, Item)], ti: usize) -> Option<GenericParam> {
    let tok = ix.tokens.get(ti)?;
    let name = tok.ident()?;
    if !dot_before(ix, ti) {
        return ix.declared_generic(tok.hi, name);
    }
    // `self.item`: the field's declared type, in the impl block around it.
    if ti >= 2 && ix.tokens[ti - 2].kind == Tk::SelfValue {
        let owner = ix.self_owner(tok.lo)?;
        let ty = field_type(all, &base_type(&owner), name)?;
        return ix.generic_param(tok.lo, ty.trim());
    }
    None
}

/// The text of a generic parameter with its bounds as written: `T: Iterator<i32> + Clone`, or `T` alone.
pub(crate) fn generic_text(text: &str, param: &GenericParam) -> String {
    let bounds: Vec<&str> =
        param.bounds.iter().filter_map(|(_, (lo, hi))| text.get(*lo as usize..*hi as usize)).collect();
    if bounds.is_empty() { param.name.clone() } else { format!("{}: {}", param.name, bounds.join(" + ")) }
}

/// The names in the `: A, B` list of a struct's or enum's declaration head (`struct Pair<T: Ord>: Clone, Eq`): what
/// follows the first `:` outside the generic parameters, up to `repr` or the body.
fn declared_interfaces(head: &str) -> Vec<String> {
    let mut depth = 0i32;
    let mut list = None;
    for (i, c) in head.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            ':' if depth == 0 => {
                list = Some(&head[i + 1..]);
                break;
            }
            '{' => break,
            _ => {}
        }
    }
    let Some(list) = list else { return Vec::new() };
    let list = list.split(['{', '\n']).next().unwrap_or("");
    let list = list.split(" repr").next().unwrap_or("");
    list.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// In the `: A, B` list after a type's name: the compiler's derives and the interfaces the file can name.
fn derive_completions(
    r: &mut Resolver,
    official: &OfficialIndex,
    imports: &Imports,
    path: &str,
    ix: &FileIndex,
    out: &mut Completions,
) {
    for (name, what) in BUILTIN_DERIVES {
        out.add(name, 8, what, None, 0);
    }
    let imported: Vec<&str> = ix
        .uses
        .iter()
        .flat_map(|u| {
            let mut names: Vec<&str> = u.items.iter().map(|(n, _)| n.as_str()).collect();
            if u.items.is_empty() && u.alias.is_none() {
                names.extend(u.path.last().map(|(n, _)| n.as_str()));
            }
            names
        })
        .collect();
    let all = r.all_items();
    for (file, item) in all.iter().filter(|(_, i)| i.kind == Kind::Interface) {
        let visible =
            file == path || imported.contains(&item.name.as_str()) || (file.starts_with("<std>/") && !item.is_priv);
        if visible {
            out.item(item, 1);
        }
    }
    for (package, api) in official.packages() {
        for iface in api.items.iter().filter(|i| i.kind == Kind::Interface && !i.is_priv) {
            if imported.contains(&iface.name.as_str()) {
                continue;
            }
            let import = format!("{package}.{}", iface.name);
            let from = out.items.len();
            out.item(iface, 2);
            let edit = imports.edit(&import);
            attach_edit(out, from, Some(&edit));
            if let Some(added) = out.items.get_mut(from) {
                added.set("detail", format!("interface {} (use {import})", iface.name));
            }
        }
    }
}

/// The module a name stands for in a file: an alias, an imported module, a module of the package, a dependency, or
/// a standard-library module the prelude binds (`env`, `fs`).
fn module_file_named(r: &mut Resolver, path: &str, ix: &FileIndex, name: &str) -> Option<String> {
    let package = r.p.package_of(path)?;
    for u in &ix.uses {
        let segments: Vec<String> = u.path.iter().map(|(s, _)| s.clone()).collect();
        if (u.alias.as_ref().is_some_and(|(a, _)| a == name)
            || (u.items.is_empty() && u.alias.is_none() && segments.last().is_some_and(|s| s == name)))
            && let Some(f) = r.p.module_file(package, &segments)
        {
            return Some(f);
        }
    }
    // A dependency is a path root by its name whether or not this file wrote a `use` for it: the package's graph
    // already has it, and `json.from_str` compiles in a file with no `use json` (`spec/lsp.md`, LS12).
    if let Some(f) = r.p.module_file(package, &[name.to_string()]) {
        return Some(f);
    }
    crate::nav::std_module(r.p, package, name)
}

/// What a plain name may stand for at a position (LS12): a value (the usual case), a type where a type is written, or
/// an interface where a bound is written.
#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Values,
    Types,
    Interfaces,
}

impl Scope {
    /// Whether a declaration of kind `kind` may be named here. Modules stay admitted: they are path prefixes.
    fn admits(self, kind: Kind) -> bool {
        match self {
            // An annotation has a namespace of its own, named only inside `#[...]`.
            Scope::Values => kind != Kind::Annotation,
            Scope::Types => matches!(kind, Kind::Struct | Kind::Enum | Kind::Alias),
            Scope::Interfaces => kind == Kind::Interface,
        }
    }
}

/// The top-level item `name` of a file: the declaration, when an annotation shares the name.
fn declared(ix: &FileIndex, name: &str) -> Option<Item> {
    ix.items.iter().filter(|i| i.name == name && i.parent.is_none()).min_by_key(|i| i.kind == Kind::Annotation).cloned()
}

/// One completion request's place: the file, the cursor, the word being typed, and the `use` an official-package
/// item inserts.
#[derive(Clone, Copy)]
struct Site<'a> {
    path: &'a str,
    ix: &'a FileIndex,
    offset: u32,
    prefix: &'a str,
    imports: &'a Imports,
}

/// A plain name: the locals in scope, the file's items, what its `use` declarations import, the prelude, the
/// built-ins, the keywords, and the official packages' items by their qualified name while a name is being typed,
/// narrowed to what `scope` admits.
fn scope_completions(r: &mut Resolver, official: &OfficialIndex, site: &Site<'_>, scope: Scope, out: &mut Completions) {
    let Site { path, ix, offset, prefix, imports } = *site;
    if scope == Scope::Types {
        // A generic parameter of the function around the cursor is a type.
        for param in ix.generic_params(offset) {
            out.add(&param.name, 25, "generic parameter", None, 0);
        }
    }
    // Locals and parameters of the function around the cursor, declared before it.
    if let Some(function) = ix.function_around(offset).cloned()
        && let Some(answer) = Answering::of(r.p, path)
        && scope == Scope::Values
    {
        let mut locals = answer.analysis.locals(path);
        locals.sort_by_key(|l| std::cmp::Reverse(l.at.lo));
        for local in locals {
            let Some(at) = answer.new_offset(local.at.lo) else { continue };
            if function.span.0 <= at && at < offset {
                let detail = format!("{}: {}", local.name, local.ty);
                out.add(&local.name, 6, &detail, None, 0);
            }
        }
    }
    for item in ix.items.iter().filter(|i| i.parent.is_none() && i.kind != Kind::Method && scope.admits(i.kind)) {
        out.item(item, 1);
    }
    // Imported names.
    if let Some(package) = r.p.package_of(path) {
        for u in &ix.uses {
            let segments: Vec<String> = u.path.iter().map(|(s, _)| s.clone()).collect();
            if !u.items.is_empty() {
                let file = r.p.module_file(package, &segments);
                for (name, _) in &u.items {
                    let found = file.as_ref().and_then(|f| r.index(f).and_then(|mix| declared(&mix, name)));
                    match found {
                        Some(item) if scope.admits(item.kind) => out.item(&item, 2),
                        Some(_) => {}
                        None if scope == Scope::Values => {
                            out.add(name, 9, &format!("module {}.{name}", segments.join(".")), None, 2)
                        }
                        None => {}
                    }
                }
            } else if let Some((alias, _)) = &u.alias {
                out.add(alias, 9, &format!("module {}", segments.join(".")), None, 2);
            } else if let Some(last) = segments.last() {
                let file = r.p.module_file(package, &segments);
                match file {
                    Some(_) => out.add(last, 9, &format!("module {}", segments.join(".")), None, 2),
                    None => {
                        let module = r.p.module_file(package, &segments[..segments.len() - 1]);
                        let found = module.as_ref().and_then(|f| r.index(f).and_then(|mix| declared(&mix, last)));
                        if let Some(item) = found.filter(|item| scope.admits(item.kind)) {
                            out.item(&item, 2);
                        }
                    }
                }
            }
        }
    }
    // The built-in functions (`println`), then the prelude: every public item of every standard-library module, and
    // the one-segment modules by name (`env`, `fs`).
    let builtins = r.index(crate::builtins::PATH).unwrap_or_default();
    for item in builtins.items.iter().filter(|i| i.kind == Kind::Function && scope == Scope::Values) {
        out.item(item, 3);
    }
    let std_files: Vec<(String, String)> =
        r.p.modules
            .iter()
            .filter(|m| m.path.starts_with("<std>/"))
            .map(|m| (m.path.clone(), m.module.join(".")))
            .collect();
    for (file, module) in &std_files {
        if let Some(ix) = r.index(file) {
            for item in ix
                .items
                .iter()
                .filter(|i| i.parent.is_none() && !i.is_priv && i.kind != Kind::Method && scope.admits(i.kind))
            {
                out.item(item, 3);
            }
        }
        if !module.is_empty() && !module.contains('.') && module != "std" {
            out.add(module, 9, &format!("module std.{module}"), None, 4);
        }
    }
    if scope != Scope::Interfaces {
        for name in BUILTIN_TYPES {
            out.add(name, 22, "built-in type", None, 4);
        }
    }
    if scope == Scope::Values {
        for word in KEYWORDS.iter().filter(|&&word| word != "extern") {
            out.add(word, 14, "keyword", None, 5);
        }
    }
    if let Some(current) = r.p.package_of(path) {
        package_completions(r, path, imports, current, scope, out);
        official_completions(r.p, official, imports, current, prefix, scope, out);
    }
}

/// Other modules of the same package: their top-level module name, and their items by qualified name with an edit
/// that inserts `use <module>.<item>`, narrowed to what `scope` admits (`spec/lsp.md`, LS12).
fn package_completions(
    r: &mut Resolver,
    path: &str,
    imports: &Imports,
    current: usize,
    scope: Scope,
    out: &mut Completions,
) {
    let siblings: Vec<(String, String, String)> =
        r.p.modules
            .iter()
            .filter(|m| m.package == current && m.path != path && !m.module.is_empty())
            .map(|m| (m.path.clone(), m.module[0].clone(), m.module.join(".")))
            .collect();
    for (file, top, module) in &siblings {
        out.add(top, 9, &format!("module {top}"), None, 3);
        if let Some(mix) = r.index(file) {
            for item in mix.items.iter().filter(|i| {
                i.parent.is_none()
                    && !matches!(i.kind, Kind::Method | Kind::Impl | Kind::Test)
                    && !i.name.starts_with("__")
                    && scope.admits(i.kind)
            }) {
                let edit = imports.edit(&format!("{module}.{}", item.name));
                out.qualified(module, item, edit, 3);
            }
        }
    }
}

/// The official packages' names (`http`) and their items by their qualified name (`http.Client`) while a name is being
/// typed: the whole standard-library surface without loading a package the file does not use (`spec/lsp.md`, LS12).
/// A local module or another dependency of the same name shadows the official package, and a package that is not in
/// the graph is offered only when the client applies the `use` that loads it.
fn official_completions(
    p: &Package,
    official: &OfficialIndex,
    imports: &Imports,
    current: usize,
    prefix: &str,
    scope: Scope,
    out: &mut Completions,
) {
    if prefix.is_empty() {
        return;
    }
    for (package, api) in official.packages() {
        if shadows(p, official, current, package) {
            continue;
        }
        let loaded = p.module_file(current, &[package.to_string()]).is_some();
        let edit = (!loaded).then(|| imports.edit(package));
        if package.starts_with(prefix) {
            out.package(package, edit, 6);
        }
        for item in &api.items {
            if !scope.admits(item.kind) || !item.name.starts_with(prefix) {
                continue;
            }
            let item_edit = imports.edit(&format!("{package}.{}", item.name));
            out.qualified(package, item, item_edit, 6);
        }
    }
}

/// Whether the package itself, a local module, or a path or git dependency of the same name shadows the official
/// package `name` (`spec/packages.md`, PKG15).
fn shadows(p: &Package, official: &OfficialIndex, current: usize, name: &str) -> bool {
    if p.packages.get(current).is_some_and(|package| package.name == name) {
        return true;
    }
    if p.modules.iter().any(|m| m.package == current && m.module.len() == 1 && m.module[0] == name) {
        return true;
    }
    match p.module_file(current, &[name.to_string()]) {
        Some(file) => !official.is_root(name, &file),
        None => false,
    }
}

// ---- signature help ---------------------------------------------------------------------------------------------

pub fn signature_help(server: &mut Server, params: &Json) -> Reply {
    let (i, path) = server.document(params, false)?;
    server.analyzed(i)?;
    let offset = server.offset(i, &path, params.get("position"))?;
    let official = server.official();
    let mut r = Resolver::new(&mut server.packages[i]);
    let Some(ix) = r.index(&path) else { return Ok(Json::Null) };
    // The innermost unclosed `(` before the cursor, and how many commas at its depth come after it.
    let mut depth = 0i32;
    let mut commas = 0u32;
    let mut open = None;
    for (ti, t) in ix.tokens.iter().enumerate().rev() {
        if t.hi > offset {
            continue;
        }
        match t.kind {
            Tk::RParen | Tk::RBracket | Tk::RBrace => depth += 1,
            Tk::LBracket | Tk::LBrace if depth > 0 => depth -= 1,
            Tk::LBrace => break,
            Tk::LParen if depth > 0 => depth -= 1,
            Tk::LParen => {
                open = Some(ti);
                break;
            }
            Tk::Comma if depth == 0 => commas += 1,
            _ => {}
        }
    }
    let Some(open) = open else { return Ok(Json::Null) };
    if let Some((label, active)) = annotations::signature(&mut r, &official, &path, &ix, open, offset, commas) {
        return Ok(signature_json(&label, active));
    }
    let Some(callee) =
        open.checked_sub(1).and_then(|c| ix.tokens.get(c)).and_then(|t| t.ident().map(|n| (n.to_string(), t.lo)))
    else {
        return Ok(Json::Null);
    };
    let dotted = open >= 3 && ix.tokens[open - 2].kind == Tk::Dot;
    let receiver = if dotted { Some(ix.tokens[open - 3].clone()) } else { None };
    let all = r.all_items();
    let Some(answer) = Answering::of(r.p, &path) else { return Ok(Json::Null) };
    let functions = answer.analysis.functions();
    // A method call on a value names the receiver's type; a call through a type or module names it directly.
    let is_type_name = |n: &str| n.starts_with(|c: char| c.is_ascii_uppercase()) || BUILTIN_TYPES.contains(&n);
    let text = r.p.text(&path).unwrap_or("").to_string();
    // The receiver's type as the analysis gives it, or, when an error left it untyped, as the declarations along its
    // chain do (`m.insert(` with `m` from a call the checker rejected).
    let receiver_full = receiver.as_ref().and_then(|t| match &t.kind {
        Tk::Ident(n) if is_type_name(n) => None,
        _ => answer
            .type_at(&path, t.lo)
            .filter(|ty| usable(ty))
            .or_else(|| self::receiver_type(Some(&answer), &ix, &all, &path, &text, open - 3)),
    });
    let receiver_type = receiver.as_ref().and_then(|t| match &t.kind {
        Tk::Ident(n) if is_type_name(n) => Some(n.clone()),
        // An array or a slice is owned by `[T]` (the declarations' name for it, `nav::Owners`).
        _ => receiver_full.as_ref().map(|ty| match sequence_element(ty) {
            Some(_) => "[T]".to_string(),
            None => base_type(ty),
        }),
    });
    let by_value = receiver.as_ref().is_some_and(|t| match &t.kind {
        Tk::Ident(n) => !is_type_name(n) && answer.type_at(&path, t.lo).is_some(),
        _ => true,
    });
    let owner_match = |f: &carrot_query::FunctionInfo| {
        receiver_type.as_ref().is_some_and(|t| f.qualified.ends_with(&format!("{t}.{}", callee.0)))
    };
    let candidates: Vec<&carrot_query::FunctionInfo> = functions.iter().filter(|f| f.name == callee.0).collect();
    let best = candidates
        .iter()
        .min_by_key(|f| {
            (!owner_match(f), f.location.path != path, f.location.path.starts_with("<std>"), f.qualified.clone())
        })
        .copied();
    // The compiler's built-ins (`println`, `String.push_str`) are not functions of the program: their signatures come
    // from the built-ins' file.
    let builtin = match (best, &receiver_type) {
        (Some(f), Some(_)) if owner_match(f) => None,
        (Some(_), None) if !dotted => None,
        (_, Some(t)) => {
            let builtins = crate::builtins::get();
            // An array's own methods (`iter_mut`) are declared on `[T; N]`.
            builtins.find(t, &callee.0).or_else(|| if t == "[T]" { builtins.find("[T; N]", &callee.0) } else { None })
        }
        (None, None) if !dotted => crate::builtins::get().find("", &callee.0),
        _ => None,
    };
    // An extension on an array or a slice is not found by name among the functions: the declarations of the
    // standard library say which fits the receiver's element (`[u8].is_ascii`).
    let declared = receiver
        .as_ref()
        .and_then(|t| answer.type_at(&path, t.lo))
        .map(|ty| Owners::of(&ty))
        .filter(|owners| matches!(owners, Owners::Sequence { .. }))
        .and_then(|owners| {
            all.iter()
                .map(|(_, i)| i)
                .find(|i| i.kind == Kind::Method && i.name == callee.0 && owners.owns(i.owner.as_deref()))
        });
    // A method the declarations give the receiver's type: one an interface it implements declares (`filter` of an
    // iterator), or any method of a type the program's functions do not name.
    let method = receiver_full.as_ref().and_then(|ty| find_method(&all, ty, &callee.0));
    let (label, has_self) = match (builtin, best) {
        (Some(item), _) => (item.detail.clone(), takes_self(&item.detail)),
        (None, _) if declared.is_some() => {
            let item = declared.expect("checked");
            (item.detail.clone(), takes_self(&item.detail))
        }
        (None, Some(f)) if owner_match(f) || !dotted => {
            (f.display.clone(), f.params.first().is_some_and(|p| p.name == "self"))
        }
        // A method call whose receiver's type has no method of that name among the functions: the declarations
        // answer, and a function of another type that shares the name is not the one called.
        _ if method.is_some() => {
            let item = method.expect("checked");
            (item.detail.clone(), takes_self(&item.detail))
        }
        (None, Some(f)) if receiver_type.is_none() && candidates.len() == 1 => {
            (f.display.clone(), f.params.first().is_some_and(|p| p.name == "self"))
        }
        // A module's function (`fs.read(`) or a type's (`Point.new(`).
        (None, Some(f))
            if receiver.as_ref().is_some_and(|t| matches!(&t.kind, Tk::Ident(n) if !by_value || is_type_name(n))) =>
        {
            (f.display.clone(), f.params.first().is_some_and(|p| p.name == "self"))
        }
        _ => return Ok(Json::Null),
    };
    let parameters = parameter_labels(&label);
    let skip_self = by_value && has_self;
    let mut active = commas + u32::from(skip_self);
    // The variadic part of `println(fmt: str, ...)` takes every argument after the ones before it.
    if label.contains("...)") && !parameters.is_empty() {
        active = active.min(parameters.len() as u32 - 1);
    }
    Ok(signature_json(&label, active))
}

/// The answer for one signature, its parameter `active` highlighted.
fn signature_json(label: &str, active: u32) -> Json {
    let parameters = parameter_labels(label);
    let signature = Json::obj()
        .with("label", label)
        .with(
            "parameters",
            Json::Arr(
                parameters
                    .iter()
                    .map(|(a, b)| Json::obj().with("label", Json::Arr(vec![Json::from(*a), Json::from(*b)])))
                    .collect(),
            ),
        )
        .with("activeParameter", active);
    Json::obj()
        .with("signatures", Json::Arr(vec![signature]))
        .with("activeSignature", 0)
        .with("activeParameter", active)
}

/// The `[start, end)` of each parameter in a signature label, in UTF-16 code units.
fn parameter_labels(label: &str) -> Vec<(u32, u32)> {
    // The parameter list's `(` is the first one outside the generic parameters (`fn map<U, F: FnMut(T): U>(`).
    let mut angles = 0i32;
    let Some(open) = label.char_indices().find_map(|(i, c)| {
        match c {
            '<' => angles += 1,
            '>' => angles -= 1,
            '(' if angles == 0 => return Some(i),
            _ => {}
        }
        None
    }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = open + 1;
    let units = |byte: usize| label[..byte].encode_utf16().count() as u32;
    for (i, c) in label.char_indices().skip_while(|(i, _)| *i <= open) {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' if depth == 0 => {
                if i > start {
                    out.push((units(start), units(i)));
                }
                break;
            }
            ')' | '>' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push((units(start), units(i)));
                start = i + 2;
            }
            _ => {}
        }
    }
    out
}

// ---- inlay hints ------------------------------------------------------------------------------------------------

pub fn inlay_hints(server: &mut Server, params: &Json) -> Reply {
    let (i, path) = server.document(params, true)?;
    let text = server.packages[i].text(&path).unwrap_or("").to_string();
    let index = LineIndex::new(&text, server.encoding);
    let (lo, hi) = index.offsets(params.get("range")).unwrap_or((0, text.len() as u32));
    let (types, names) = (server.config.inlay_types, server.config.inlay_parameters);
    let p = &mut server.packages[i];
    let Some(ix) = p.index(&path) else { return Ok(Json::Arr(Vec::new())) };
    let Some(analysis) = p.current() else { return Ok(Json::Arr(Vec::new())) };
    let mut hints: Vec<(u32, Json)> = Vec::new();
    if types {
        let locals = analysis.locals(&path);
        for (ti, t) in ix.tokens.iter().enumerate() {
            if t.kind != Tk::Keyword("let") || t.lo < lo || t.lo > hi {
                continue;
            }
            let mut n = ti + 1;
            if ix.tokens.get(n).is_some_and(|x| x.kind == Tk::Keyword("mut")) {
                n += 1;
            }
            let Some(name) = ix.tokens.get(n).filter(|x| x.ident().is_some()) else { continue };
            if ix.tokens.get(n + 1).is_some_and(|x| x.kind == Tk::Colon) {
                continue;
            }
            if let Some(local) = locals.iter().find(|l| l.at.lo == name.lo) {
                if local.ty.contains('?') || local.ty.contains("{error}") || local.ty.is_empty() {
                    continue;
                }
                let (line, character) = index.position(name.hi);
                hints.push((
                    name.hi,
                    Json::obj()
                        .with("position", crate::text::position_json(line, character))
                        .with("label", format!(": {}", local.ty))
                        .with("kind", 1),
                ));
            }
        }
    }
    if server.config.inlay_ownership {
        // The ownership lens renders the events the memory checks recorded (`spec/check.md`, CK10); the server
        // computes nothing. A drop is shown at the closing brace it runs at, and a move at its use.
        for function in analysis.ownership_events(&path) {
            for event in &function.events {
                if event.at.lo < lo || event.at.lo > hi {
                    continue;
                }
                let Some(local) = &event.local else { continue };
                let label = match &event.kind {
                    carrot_query::OwnershipEventKind::Move { target } => match target {
                        Some(target) => format!("move {local} -> {target}"),
                        None => format!("move {local}"),
                    },
                    carrot_query::OwnershipEventKind::Drop { conditional } => {
                        format!("drop {local}{}", if *conditional { " (conditional)" } else { "" })
                    }
                    carrot_query::OwnershipEventKind::DropFlag => format!("drop flag {local}"),
                    _ => continue,
                };
                let (line, character) = index.position(event.at.lo);
                hints.push((
                    event.at.lo,
                    Json::obj()
                        .with("position", crate::text::position_json(line, character))
                        .with("label", label)
                        .with("kind", 1),
                ));
            }
        }
    }
    if names {
        for call in analysis.calls() {
            if call.at.path != path || call.at.hi < lo || call.at.lo > hi {
                continue;
            }
            for (param, arg) in &call.args {
                if param.name.is_empty() || param.name == "self" || arg.lo < lo || arg.lo > hi {
                    continue;
                }
                let written = text.get(arg.lo as usize..arg.hi as usize).unwrap_or("");
                if written == param.name || written.ends_with(&format!(".{}", param.name)) {
                    continue;
                }
                let Some(ti) = ix.tokens.iter().position(|t| t.lo == arg.lo) else { continue };
                // A derive's generated code reports its calls at the derive's name (`struct P: Clone, Debug`), which
                // a `,` precedes too: only an argument inside a function body is written by the user.
                if ix.function_around(arg.lo).is_none_or(|f| f.body.is_none_or(|(b0, b1)| arg.lo < b0 || arg.lo > b1)) {
                    continue;
                }
                // Only an argument written in an argument list gets a hint (not one the compiler made up, such as a
                // placeholder of an interpolated string), and a named argument already says its name. A `mut`
                // marker comes after the hint.
                let mut at = arg.lo;
                let mut before = ti.checked_sub(1).and_then(|p| ix.tokens.get(p));
                if before.is_some_and(|p| p.kind == Tk::Keyword("mut")) {
                    at = before.map_or(at, |p| p.lo);
                    before = ti.checked_sub(2).and_then(|p| ix.tokens.get(p));
                }
                if !before.is_some_and(|p| matches!(p.kind, Tk::LParen | Tk::Comma)) {
                    continue;
                }
                // The argument list it is written in must be the call's own: a call the compiler made from other code
                // (the writes `println("{x}")` turns into) reports its arguments at the source it came from.
                let written_callee = enclosing_paren(&ix, ti)
                    .and_then(|open| callee_before(&ix, &text, open))
                    .and_then(|(name_at, _)| ix.tokens[name_at].ident().map(str::to_string));
                // In a `test` body `assert_eq` calls the prelude's `test_assert_eq`, which returns the failure.
                let same = written_callee.as_deref().is_some_and(|written| {
                    call.callee == written || call.callee.strip_prefix("test_") == Some(written)
                });
                if !same {
                    continue;
                }
                let (line, character) = index.position(at);
                hints.push((
                    at,
                    Json::obj()
                        .with("position", crate::text::position_json(line, character))
                        .with("label", format!("{}:", param.name))
                        .with("kind", 2)
                        .with("paddingRight", true),
                ));
            }
        }
    }
    hints.sort_by_key(|(at, _)| *at);
    Ok(Json::Arr(hints.into_iter().map(|(_, h)| h).collect()))
}

// ---- semantic tokens --------------------------------------------------------------------------------------------

fn token_type(name: &str) -> u32 {
    TOKEN_TYPES.iter().position(|t| *t == name).unwrap_or(0) as u32
}

const DECLARATION: u32 = 1;
const READONLY: u32 = 2;
const MUTABLE: u32 = 4;
const DEFAULT_LIBRARY: u32 = 8;

fn item_token(kind: Kind) -> Option<(&'static str, u32)> {
    Some(match kind {
        Kind::Function | Kind::ExternFn => ("function", 0),
        Kind::Method | Kind::InterfaceMethod => ("method", 0),
        Kind::Struct => ("struct", 0),
        Kind::Enum => ("enum", 0),
        Kind::Variant => ("enumMember", 0),
        Kind::Field => ("property", 0),
        Kind::Interface => ("interface", 0),
        Kind::Annotation => ("decorator", 0),
        Kind::Const => ("variable", READONLY),
        Kind::Alias => ("type", 0),
        Kind::Test | Kind::Impl => return None,
    })
}

pub fn semantic_tokens(server: &mut Server, params: &Json, ranged: bool) -> Reply {
    let (i, path) = server.document(params, true)?;
    let text = server.packages[i].text(&path).unwrap_or("").to_string();
    let index = LineIndex::new(&text, server.encoding);
    let (lo, hi) = if ranged { index.offsets(params.get("range")).unwrap_or((0, u32::MAX)) } else { (0, u32::MAX) };
    let classes = classify(&mut server.packages[i], &path);
    let mut data: Vec<Json> = Vec::new();
    let (mut last_line, mut last_char) = (0u32, 0u32);
    for (tlo, thi, ty, mods) in classes {
        if tlo < lo || thi > hi {
            continue;
        }
        let (line, character) = index.position(tlo);
        let (_, end) = index.position(thi);
        let delta_line = line - last_line;
        let delta_char = if delta_line == 0 { character - last_char } else { character };
        for v in [delta_line, delta_char, end - character, ty, mods] {
            data.push(Json::from(v));
        }
        last_line = line;
        last_char = character;
    }
    Ok(Json::obj().with("data", Json::Arr(data)))
}

/// Every identifier of the file the server can classify: `(lo, hi, type, modifiers)` in source order.
fn classify(p: &mut Package, path: &str) -> Vec<(u32, u32, u32, u32)> {
    let mut r = Resolver::new(p);
    let Some(ix) = r.index(path) else { return Vec::new() };
    let all = r.all_items();
    let mut types: HashMap<&str, Kind> = HashMap::new();
    // The built-in types stay unclassified, as the editor's grammar colors them.
    for (_, item) in all.iter().filter(|(file, _)| file != crate::builtins::PATH) {
        if item.kind.is_type() {
            types.entry(item.name.as_str()).or_insert(item.kind);
        }
    }
    let mut classes: HashMap<u32, (u32, u32)> = HashMap::new();
    // Declarations.
    for item in &ix.items {
        if let Some((ty, m)) = item_token(item.kind) {
            classes.insert(item.name_span.0, (token_type(ty), m | DECLARATION));
        }
    }
    // What the analysis resolved.
    if let Some(analysis) = r.p.current_typed() {
        let locals = analysis.locals(path);
        let mutable: Vec<(u32, bool)> = locals.iter().map(|l| (l.at.lo, l.mutable)).collect();
        for local in &locals {
            let ty = if local.is_parameter { "parameter" } else { "variable" };
            let m = DECLARATION | if local.mutable { MUTABLE } else { 0 };
            classes.insert(local.at.lo, (token_type(ty), m));
        }
        for o in analysis.occurrences() {
            if o.at.path != path {
                continue;
            }
            let std = o.definition.as_ref().is_some_and(|d| d.path.starts_with("<std>/"));
            let lib = if std { DEFAULT_LIBRARY } else { 0 };
            match o.kind {
                DefinitionKind::Local | DefinitionKind::Parameter => {
                    let ty = if o.kind == DefinitionKind::Parameter { "parameter" } else { "variable" };
                    let m = o
                        .definition
                        .as_ref()
                        .and_then(|d| mutable.iter().find(|(lo, _)| *lo == d.lo))
                        .is_some_and(|(_, m)| *m);
                    if ix.tokens.iter().any(|t| t.lo == o.at.lo && t.ident() == Some(o.name.as_str())) {
                        classes.entry(o.at.lo).or_insert((token_type(ty), if m { MUTABLE } else { 0 }));
                    }
                }
                DefinitionKind::Function => {
                    let paren =
                        ix.tokens.iter().find(|t| t.lo >= o.at.lo && t.kind == Tk::LParen).map_or(o.at.hi, |t| t.lo);
                    if let Some(t) = ix
                        .tokens
                        .iter()
                        .rfind(|t| t.lo >= o.at.lo && t.hi <= paren && t.ident() == Some(o.name.as_str()))
                    {
                        let is_method = t.lo > o.at.lo && ix.tokens.iter().any(|d| d.hi == t.lo && d.kind == Tk::Dot);
                        let ty = if is_method { "method" } else { "function" };
                        classes.entry(t.lo).or_insert((token_type(ty), lib));
                    }
                }
                DefinitionKind::Constant => {
                    if let Some(t) = ix
                        .tokens
                        .iter()
                        .find(|t| t.lo >= o.at.lo && t.hi <= o.at.hi && t.ident() == Some(o.name.as_str()))
                    {
                        classes.entry(t.lo).or_insert((token_type("variable"), READONLY | lib));
                    }
                }
            }
        }
    }
    // Names the syntax tells: modules in `use`, members after `.`, and type names.
    let package = r.p.package_of(path);
    for u in &ix.uses {
        let mut segments: Vec<String> = Vec::new();
        for (name, span) in &u.path {
            segments.push(name.clone());
            if let Some(pk) = package
                && r.p.module_file(pk, &segments).is_some()
            {
                classes.entry(span.0).or_insert((token_type("namespace"), 0));
            }
        }
        if let Some((_, span)) = &u.alias {
            classes.entry(span.0).or_insert((token_type("namespace"), 0));
        }
    }
    let modules: Vec<String> = ix
        .uses
        .iter()
        .filter(|u| u.items.is_empty())
        .filter_map(|u| u.alias.as_ref().map(|a| a.0.clone()).or_else(|| u.path.last().map(|l| l.0.clone())))
        .collect();
    for (ti, t) in ix.tokens.iter().enumerate() {
        let Some(name) = t.ident() else { continue };
        if classes.contains_key(&t.lo) {
            continue;
        }
        let after_dot = ti > 0 && ix.tokens[ti - 1].kind == Tk::Dot;
        let annotation = match crate::index::annotation_pos(&ix.tokens, ti) {
            Some(crate::index::AnnotationPos::Name) => Some(("decorator", 0)),
            Some(crate::index::AnnotationPos::Arg { .. })
                if ix.tokens.get(ti + 1).is_some_and(|n| n.kind == Tk::Colon) =>
            {
                Some(("property", 0))
            }
            _ => annotations::query_position(&ix, ti)
                .filter(|_| all.iter().any(|(_, i)| i.kind == Kind::Annotation && i.name == name))
                .map(|_| ("decorator", 0)),
        };
        let class = if annotation.is_some() {
            annotation
        } else if after_dot {
            let receiver = ti.checked_sub(2).and_then(|x| ix.tokens[x].ident()).unwrap_or("");
            if types.get(receiver) == Some(&Kind::Enum) && name.starts_with(|c: char| c.is_ascii_uppercase()) {
                Some(("enumMember", 0))
            } else if ix.tokens.get(ti + 1).is_some_and(|n| n.kind == Tk::LParen) {
                Some(("method", 0))
            } else {
                Some(("property", 0))
            }
        } else if let Some(kind) = types.get(name) {
            item_token(*kind)
        } else if modules.iter().any(|m| m == name) && ix.tokens.get(ti + 1).is_some_and(|n| n.kind == Tk::Dot) {
            Some(("namespace", 0))
        } else {
            None
        };
        if let Some((ty, m)) = class {
            classes.insert(t.lo, (token_type(ty), m));
        }
    }
    let mut out: Vec<(u32, u32, u32, u32)> = ix
        .tokens
        .iter()
        .filter(|t| t.ident().is_some())
        .filter_map(|t| classes.get(&t.lo).map(|(ty, m)| (t.lo, t.hi, *ty, *m)))
        .collect();
    out.sort_by_key(|c| c.0);
    out.dedup_by_key(|c| c.0);
    out
}

// ---- formatting -------------------------------------------------------------------------------------------------

fn format_options(server: &Server, i: usize) -> carrot_fmt::Options {
    let dependencies = server.packages[i]
        .packages
        .iter()
        .find(|p| p.is_entry)
        .and_then(|p| p.dir.as_ref())
        .map(|d| carrot_query::package::dependency_names(d))
        .unwrap_or_default();
    carrot_fmt::Options {
        groups: carrot_fmt::UseGroups { std_modules: carrot_query::package::std_module_names(), dependencies },
    }
}

pub fn formatting(server: &mut Server, params: &Json, ranged: bool) -> Reply {
    if !server.config.formatting {
        return Ok(Json::Null);
    }
    let (i, path) = server.document(params, false)?;
    let text = server.packages[i].text(&path).unwrap_or("").to_string();
    let index = LineIndex::new(&text, server.encoding);
    let options = format_options(server, i);
    let result = if ranged {
        let (lo, hi) = index.offsets(params.get("range")).ok_or_else(|| ReqError::params("missing range"))?;
        carrot_fmt::format_range(&text, lo as usize, hi as usize, &options)
    } else {
        carrot_fmt::format_source(&text, &options)
    };
    let formatted = match result {
        Ok(f) => f,
        Err(carrot_fmt::FormatError::Syntax(_)) => {
            // Formatting on save must not interrupt the user; the syntax errors are already published.
            server.log(format!("{path}: not formatted, the file has syntax errors"));
            return Ok(Json::Null);
        }
        Err(e) => return Err(ReqError::failed(e.to_string())),
    };
    if formatted == text {
        return Ok(Json::Arr(Vec::new()));
    }
    let (prefix, suffix) = common(&text, &formatted);
    let old_hi = text.len() - suffix;
    let new_hi = formatted.len() - suffix;
    let edit = Json::obj()
        .with("range", index.range(prefix as u32, old_hi.max(prefix) as u32))
        .with("newText", &formatted[prefix..new_hi.max(prefix)]);
    Ok(Json::Arr(vec![edit]))
}

/// `completionItem/resolve`: the documentation of an item of the latest completion (`spec/lsp.md`, LS23). An item the
/// server does not know, or one that has its documentation, comes back as it is.
pub fn resolve_completion(server: &mut Server, params: &Json) -> Reply {
    let mut item = params.clone();
    if item.get("documentation").is_null()
        && let Some(label) = item.get("label").as_str()
        && let Some(docs) = server.completion_docs.get(label)
    {
        let docs = Json::obj().with("kind", "markdown").with("value", docs.as_str());
        item.set("documentation", docs);
    }
    Ok(item)
}

/// `textDocument/onTypeFormatting`: typing `}` formats the line it closes, and a newline the line it ends, with the
/// rules of `carrot fmt` (`spec/lsp.md`, LS24). A file that does not parse yet is left alone, and nothing outside the
/// target line changes (so the typed newline and intentional blank lines are always preserved).
pub fn on_type_formatting(server: &mut Server, params: &Json) -> Reply {
    if !server.config.formatting {
        return Ok(Json::Null);
    }
    let (i, path) = server.document(params, false)?;
    let text = server.packages[i].text(&path).unwrap_or("").to_string();
    let index = LineIndex::new(&text, server.encoding);
    let Some(at) = index.offset_of(params.get("position")) else { return Err(ReqError::params("missing position")) };
    let at = (at as usize).min(text.len());
    let line_start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    // A newline was typed: the line it ended is the one before the cursor's.
    let (lo, mut hi) = match params.get("ch").as_str() {
        Some("\n") if line_start == 0 => return Ok(Json::Arr(Vec::new())),
        Some("\n") => {
            let before = line_start - 1;
            (text[..before].rfind('\n').map_or(0, |n| n + 1), before)
        }
        _ => (line_start, text[at..].find('\n').map_or(text.len(), |n| at + n)),
    };
    if hi > lo && text.as_bytes()[hi - 1] == b'\r' {
        hi -= 1;
    }
    if text[lo..hi].trim().is_empty() {
        return Ok(Json::Arr(Vec::new()));
    }
    let options = format_options(server, i);
    let formatted = match carrot_fmt::format_range(&text, lo, hi, &options) {
        Ok(f) => f,
        Err(carrot_fmt::FormatError::Syntax(_)) => {
            server.log(format!("{path}: not formatted, the file has syntax errors"));
            return Ok(Json::Null);
        }
        Err(e) => return Err(ReqError::failed(e.to_string())),
    };
    let Some(new_line) = map_formatted_line(&text, &formatted, lo, hi) else {
        return Ok(Json::Arr(Vec::new()));
    };
    let old_line = &text[lo..hi];
    if new_line == old_line {
        return Ok(Json::Arr(Vec::new()));
    }
    let (prefix, suffix) = common(old_line, new_line);
    let old_hi = old_line.len() - suffix;
    let new_hi = new_line.len() - suffix;
    let edit = Json::obj()
        .with("range", index.range((lo + prefix) as u32, (lo + old_hi.max(prefix)) as u32))
        .with("newText", &new_line[prefix..new_hi.max(prefix)]);
    Ok(Json::Arr(vec![edit]))
}

fn skip_ws(s: &str, mut pos: usize) -> usize {
    while let Some(ch) = s[pos..].chars().next() {
        if !ch.is_whitespace() {
            break;
        }
        pos += ch.len_utf8();
    }
    pos
}

/// Maps the non-empty single line `text[lo..hi]` to the corresponding line in `formatted`, returning `None` if
/// the formatter joined it with another line or rewrote non-whitespace tokens unexpectedly.
fn map_formatted_line<'a>(text: &str, formatted: &'a str, lo: usize, hi: usize) -> Option<&'a str> {
    let mut t = 0usize;
    let mut f = 0usize;
    loop {
        t = skip_ws(text, t);
        f = skip_ws(formatted, f);
        if t >= lo {
            break;
        }
        let tc = text[t..].chars().next()?;
        let fc = formatted[f..].chars().next()?;
        if tc == fc {
            t += tc.len_utf8();
            f += fc.len_utf8();
        } else if fc == ',' {
            f += 1;
        } else if tc == ',' {
            t += 1;
        } else {
            return None;
        }
    }
    let f_first = f;
    let mut f_last_end = f;
    while t < hi {
        t = skip_ws(text, t);
        if t >= hi {
            break;
        }
        f = skip_ws(formatted, f);
        let tc = text[t..].chars().next()?;
        let fc = formatted[f..].chars().next()?;
        if tc == fc {
            t += tc.len_utf8();
            f += fc.len_utf8();
            f_last_end = f;
        } else if fc == ',' {
            f += 1;
            f_last_end = f;
        } else if tc == ',' {
            t += 1;
        } else {
            return None;
        }
    }
    if f_last_end == f_first {
        return None;
    }
    let f_line_start = formatted[..f_first].rfind('\n').map_or(0, |n| n + 1);
    let mut f_line_end = formatted[f_last_end..].find('\n').map_or(formatted.len(), |n| f_last_end + n);
    if f_line_end > f_line_start && formatted.as_bytes()[f_line_end - 1] == b'\r' {
        f_line_end -= 1;
    }
    if !formatted[f_line_start..f_first].trim().is_empty() {
        return None;
    }
    let tail = formatted[f_last_end..f_line_end].trim();
    if !tail.is_empty() && tail != "," {
        return None;
    }
    Some(&formatted[f_line_start..f_line_end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameter_labels_split_at_top_level_commas() {
        let label = "fn f(a: Map<K, V>, b: i32): i32";
        let spans = parameter_labels(label);
        let texts: Vec<&str> = spans.iter().map(|(a, b)| &label[*a as usize..*b as usize]).collect();
        assert_eq!(texts, vec!["a: Map<K, V>", "b: i32"]);
        assert!(parameter_labels("fn g()").is_empty());
    }

    #[test]
    fn offsets_map_around_one_edit() {
        let old = "let a = 1\nlet b = a\n";
        let new = "let a = 1\nlet b = a.\n";
        assert_eq!(map_to_old(old, new, 4), Some(4));
        assert_eq!(map_to_old(old, new, new.len() as u32), Some(old.len() as u32));
    }
}
