//! `burdin fmt`: the formatter (issue #229, `spec/fmt.md`). It has no options: one style, 4-space indentation, lines of
//! at most 120 columns, and every comment kept. It reads source with the compiler's lexer, lays it out with its own
//! parser (which keeps what the compiler's syntax tree throws away: comments, parentheses, the order of `use`
//! declarations, how a `select` was written), and checks its own output with the compiler's parser before returning
//! it.

mod blocks;
mod cursor;
pub mod doc;
mod docs;
mod exprs;
mod items;
mod layout;
mod trivia;
mod types;
mod uses;
mod verify;

use burdin_diag::{Diagnostics, FileId};
use cursor::Fmt;
use doc::Doc;
use items::Unit;

pub use uses::UseGroups;

/// The width of a line in columns.
pub const WIDTH: usize = 120;

/// How many times the layout may be repeated before the formatter gives up on reaching a fixed point.
const MAX_ROUNDS: usize = 4;

/// What the formatter needs to know besides the source. There is no style to choose.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Which names a `use` declaration may start with to count as the standard library or a dependency, for grouping.
    pub groups: UseGroups,
}

pub enum FormatError {
    /// The source does not parse. Nothing is formatted; these are the compiler's own diagnostics.
    Syntax(Diagnostics),
    /// The source parses but the formatter could not lay it out, or its output was not the same program. This is a
    /// bug in the formatter; the file must be left alone.
    Internal(String),
}

impl std::fmt::Debug for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FormatError::Syntax(_) => write!(f, "the source has syntax errors"),
            FormatError::Internal(message) => write!(f, "internal formatter error: {message}"),
        }
    }
}

/// Formats one source file. The result ends with exactly one line break (an empty file stays empty) and uses the
/// line endings of the input.
pub fn format_source(src: &str, options: &Options) -> Result<String, FormatError> {
    format_with(src, options, None)
}

/// The result of [`format_partial`]: either the file had no syntax errors, or it had syntax errors and the valid
/// items were formatted while broken items were kept verbatim.
pub enum PartialFormat {
    Syntax { diags: Diagnostics, output: Option<String> },
    Internal(String),
}

/// Formats a file even when it contains syntax errors: valid top-level items before and after a broken item are
/// formatted, while broken items are left as written (issue #778). Returns `Ok(formatted)` when the whole file
/// parsed, or `Err(PartialFormat::Syntax { diags, output })` when there were syntax errors.
pub fn format_partial(src: &str, options: &Options) -> Result<String, PartialFormat> {
    let (text, crlf) = normalize(src);
    let mut diags = Diagnostics::default();
    burdin_syntax::parse(FileId(0), &text, &mut diags);
    if !diags.has_errors() {
        return format_source(src, options).map_err(|e| match e {
            FormatError::Syntax(d) => PartialFormat::Syntax { diags: d, output: None },
            FormatError::Internal(m) => PartialFormat::Internal(m),
        });
    }
    let error_spans: Vec<(usize, usize)> = diags
        .iter()
        .filter(|d| d.severity == burdin_diag::Severity::Error)
        .map(|d| (d.span.lo as usize, d.span.hi as usize))
        .collect();
    let output = layout_partial(&text, options, WIDTH, &error_spans)
        .ok()
        .map(|out| if crlf { out.replace('\n', "\r\n") } else { out });
    Err(PartialFormat::Syntax { diags, output })
}

/// Formats the items (or statements/members inside a function body or `impl` block) that overlap the byte range
/// `lo..hi` and leaves the rest of the file as it is (FM11).
pub fn format_range(src: &str, lo: usize, hi: usize, options: &Options) -> Result<String, FormatError> {
    format_with(src, options, Some((lo, hi)))
}

/// A minimal byte-range edit produced by [`format_range_edits`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeEdit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// Formats the items, statements, or members overlapping `lo..hi` and returns the minimal byte-range edit in `src`, or
/// `None` if nothing changed.
pub fn format_range_edits(
    src: &str,
    lo: usize,
    hi: usize,
    options: &Options,
) -> Result<Option<RangeEdit>, FormatError> {
    let formatted = format_range(src, lo, hi, options)?;
    if formatted == src {
        return Ok(None);
    }
    let prefix = src.bytes().zip(formatted.bytes()).take_while(|(a, b)| a == b).count();
    let mut prefix = prefix;
    while !src.is_char_boundary(prefix) || !formatted.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let suffix = src[prefix..].bytes().rev().zip(formatted[prefix..].bytes().rev()).take_while(|(a, b)| a == b).count();
    let mut suffix = suffix;
    while !src.is_char_boundary(src.len() - suffix) || !formatted.is_char_boundary(formatted.len() - suffix) {
        suffix -= 1;
    }
    let end = src.len() - suffix;
    let new_end = formatted.len() - suffix;
    Ok(Some(RangeEdit { start: prefix, end, text: formatted[prefix..new_end].to_string() }))
}

/// The layout of `src` without the checks of [`format_source`], for debugging the formatter itself.
#[doc(hidden)]
pub fn format_unverified(src: &str, options: &Options) -> Result<String, String> {
    layout_impl(src, options, WIDTH, true, None)
}

/// The source text in the form the formatter works on: line breaks are `\n`. Returns whether the file used `\r\n`.
fn normalize(src: &str) -> (String, bool) {
    let crlf = src.contains("\r\n") && !src.replace("\r\n", "").contains('\n');
    if crlf { (src.replace("\r\n", "\n"), true) } else { (src.to_string(), false) }
}

fn format_with(src: &str, options: &Options, range: Option<(usize, usize)>) -> Result<String, FormatError> {
    let (text, crlf) = normalize(src);
    let range = range.map(|(lo, hi)| {
        // Offsets are into the original text; `\r` bytes before them do not exist in the normalized text.
        let shift = |at: usize| if crlf { at - src[..at.min(src.len())].matches('\r').count() } else { at };
        (shift(lo.min(src.len())), shift(hi.min(src.len())))
    });
    let mut diags = Diagnostics::default();
    burdin_syntax::parse(FileId(0), &text, &mut diags);
    if diags.has_errors() {
        return Err(FormatError::Syntax(diags));
    }
    let mut out = layout_impl(&text, options, WIDTH, true, range).map_err(FormatError::Internal)?;
    if let Err(message) = verify::same_program(&text, &out) {
        return Err(FormatError::Internal(message));
    }
    if range.is_none() {
        // A comment in an odd place can move to where it reads differently the second time (it was between two
        // tokens, and is now at the end of a line). Laying the output out again until it stops changing makes the
        // result a fixed point (FM1) however the source was written; every round is checked against the source.
        let mut rounds = 0;
        loop {
            let next = layout_impl(&out, options, WIDTH, true, None).map_err(FormatError::Internal)?;
            if next == out {
                break;
            }
            if let Err(message) = verify::same_program(&text, &next) {
                return Err(FormatError::Internal(message));
            }
            rounds += 1;
            if rounds >= MAX_ROUNDS {
                return Err(FormatError::Internal("the layout does not settle: it changes on every pass".to_string()));
            }
            out = next;
        }
    }
    Ok(if crlf { out.replace('\n', "\r\n") } else { out })
}

/// Lays out a whole file at `width` columns. `docs` says whether the code blocks of doc comments are formatted too.
fn layout_text(text: &str, options: &Options, width: usize, docs: bool) -> Result<String, String> {
    layout_impl(text, options, width, docs, None)
}

fn layout_impl(
    text: &str,
    options: &Options,
    width: usize,
    docs: bool,
    range: Option<(usize, usize)>,
) -> Result<String, String> {
    let lexed = trivia::lex(text)?;
    let mut fmt = Fmt::new(text, lexed.toks, lexed.raw, width);
    fmt.docs = docs;
    fmt.range = range;
    let (units, eof) = fmt.file().map_err(|e| e.0)?;
    if units.is_empty() && eof.is_empty() {
        return Ok(if range.is_some() { text.to_string() } else { String::new() });
    }
    let out = match range {
        None => render_units(units, eof, &options.groups, width),
        Some(_) => apply_patches(text, fmt.patches, width),
    };
    Ok(out)
}

fn layout_partial(
    text: &str,
    options: &Options,
    width: usize,
    error_spans: &[(usize, usize)],
) -> Result<String, String> {
    let lexed = trivia::lex(text)?;
    let mut fmt = Fmt::new(text, lexed.toks, lexed.raw, width);
    let (units, eof) = fmt.file_partial(error_spans);
    if units.is_empty() && eof.is_empty() {
        return Ok(String::new());
    }
    Ok(render_units(units, eof, &options.groups, width))
}

fn render_units(units: Vec<Unit>, eof: Vec<trivia::Comment>, groups: &UseGroups, width: usize) -> String {
    let mut parts: Vec<(bool, Doc)> = arrange_units(units, groups);
    let mut last_end_comments = Vec::new();
    for c in &eof {
        last_end_comments.push((c.nl_before >= 2, c.text.clone()));
    }
    let mut doc_parts = Vec::new();
    for (i, (blank, d)) in parts.drain(..).enumerate() {
        if i > 0 {
            doc_parts.push(Doc::Hard);
            if blank {
                doc_parts.push(Doc::Hard);
            }
        }
        doc_parts.push(d);
    }
    let had_content = !doc_parts.is_empty();
    for (i, (blank, comment)) in last_end_comments.into_iter().enumerate() {
        if had_content || i > 0 {
            doc_parts.push(Doc::Hard);
            if blank {
                doc_parts.push(Doc::Hard);
            }
        }
        doc_parts.push(if comment.contains('\n') { Doc::Verbatim(comment) } else { doc::text(comment) });
    }
    let mut whole = doc::concat(doc_parts);
    doc::prepare(&mut whole);
    let mut out = doc::print(&whole, width);
    while out.ends_with('\n') || out.ends_with(' ') {
        out.pop();
    }
    out.push('\n');
    out
}

/// Turns the units of a file into documents in order, sorting and grouping each run of `use` declarations of one
/// visibility. The flag is whether a blank line goes before the document.
fn arrange_units(units: Vec<Unit>, groups: &UseGroups) -> Vec<(bool, Doc)> {
    let mut out = Vec::new();
    let mut run: Vec<uses::UseEntry> = Vec::new();
    let mut run_blank = false;
    let mut run_priv = false;
    let flush = |run: &mut Vec<uses::UseEntry>, blank: bool, out: &mut Vec<(bool, Doc)>| {
        if run.is_empty() {
            return;
        }
        for (i, (new_group, doc)) in uses::arrange(std::mem::take(run), groups).into_iter().enumerate() {
            out.push((if i == 0 { blank } else { new_group }, doc));
        }
    };
    for unit in units {
        match unit.use_entry {
            Some(entry) => {
                if !run.is_empty() && entry.info.is_priv != run_priv {
                    flush(&mut run, run_blank, &mut out);
                }
                if run.is_empty() {
                    run_blank = unit.blank_before;
                    run_priv = entry.info.is_priv;
                }
                run.push(entry);
            }
            None => {
                flush(&mut run, run_blank, &mut out);
                out.push((unit.blank_before, unit.doc));
            }
        }
    }
    flush(&mut run, run_blank, &mut out);
    out
}

/// Range formatting: each collected patch is formatted at its context indentation, and everything outside is copied
/// verbatim.
fn apply_patches(text: &str, mut patches: Vec<cursor::RangePatch>, width: usize) -> String {
    patches.sort_by_key(|p| (p.start, p.end));
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    for patch in patches {
        if patch.start < cursor {
            continue;
        }
        let line_start = text[..patch.start].rfind('\n').map_or(0, |n| n + 1);
        let at_line_start =
            line_start >= cursor && text[line_start..patch.start].bytes().all(|b| b == b' ' || b == b'\t');
        let replace_start = if at_line_start && patch.indent > 0 { line_start } else { patch.start };
        out.push_str(&text[cursor..replace_start]);
        let mut doc = patch.doc;
        for _ in 0..(patch.indent / doc::INDENT) {
            doc = doc::indent(doc);
        }
        if at_line_start && patch.indent > 0 {
            doc = doc::concat(vec![doc::text(" ".repeat(patch.indent)), doc]);
        }
        doc::prepare(&mut doc);
        out.push_str(doc::print(&doc, width).trim_end());
        cursor = patch.end;
    }
    out.push_str(&text[cursor..]);
    out
}
