//! Lightweight syntax highlighting for Burdin source pages and Burdin doc code blocks.
//!
//! Produces escaped HTML with small `<span class="hl-*">` tokens so both code examples and `Source` pages match the
//! docs.rs / rustdoc aesthetic with zero external dependencies.

use crate::markdown::escape;
use std::fmt::Write;

const KEYWORDS: &[&str] = &[
    "annotation",
    "as",
    "break",
    "const",
    "continue",
    "derives",
    "else",
    "enum",
    "error",
    "extern",
    "false",
    "fn",
    "for",
    "from",
    "if",
    "impl",
    "in",
    "interface",
    "let",
    "loop",
    "match",
    "mod",
    "mut",
    "priv",
    "pub",
    "ref",
    "return",
    "self",
    "Self",
    "struct",
    "test",
    "true",
    "type",
    "unsafe",
    "use",
    "where",
    "while",
];

const PRIMITIVES: &[&str] =
    &["bool", "char", "f32", "f64", "i8", "i16", "i32", "i64", "isize", "str", "u8", "u16", "u32", "u64", "usize"];

/// Highlights a single line or multi-line snippet of Burdin source code as escaped HTML.
pub fn burdin(source: &str) -> String {
    let mut out = String::with_capacity(source.len() + source.len() / 4);
    let chars: Vec<char> = source.chars().collect();
    let n = chars.len();
    let mut i = 0;
    let mut prev_kw: Option<&str> = None;

    while i < n {
        let c = chars[i];

        // Line comment (`//!`, `///`, `//`)
        if c == '/' && i + 1 < n && chars[i + 1] == '/' {
            let start = i;
            let is_doc =
                i + 2 < n && (chars[i + 2] == '!' || (chars[i + 2] == '/' && (i + 3 >= n || chars[i + 3] != '/')));
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            let slice: String = chars[start..i].iter().collect();
            let cls = if is_doc { "hl-doc" } else { "hl-comment" };
            let _ = write!(out, "<span class=\"{cls}\">{}</span>", escape(&slice));
            prev_kw = None;
            continue;
        }

        // Block comment (`/* ... */`)
        if c == '/' && i + 1 < n && chars[i + 1] == '*' {
            let start = i;
            i += 2;
            let mut depth = 1usize;
            while i < n && depth > 0 {
                if chars[i] == '/' && i + 1 < n && chars[i + 1] == '*' {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && i + 1 < n && chars[i + 1] == '/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let slice: String = chars[start..i].iter().collect();
            let _ = write!(out, "<span class=\"hl-comment\">{}</span>", escape(&slice));
            continue;
        }

        // String or char literal
        if c == '"' || c == '\'' {
            let quote = c;
            let start = i;
            i += 1;
            while i < n {
                if chars[i] == '\\' && i + 1 < n {
                    i += 2;
                } else if chars[i] == quote {
                    i += 1;
                    break;
                } else if chars[i] == '\n' && quote == '\'' {
                    break;
                } else {
                    i += 1;
                }
            }
            let slice: String = chars[start..i].iter().collect();
            let _ = write!(out, "<span class=\"hl-str\">{}</span>", escape(&slice));
            prev_kw = None;
            continue;
        }

        // Number literal
        if c.is_ascii_digit() {
            let start = i;
            while i < n
                && (chars[i].is_ascii_alphanumeric()
                    || chars[i] == '_'
                    || (chars[i] == '.' && i + 1 < n && chars[i + 1].is_ascii_digit()))
            {
                i += 1;
            }
            let slice: String = chars[start..i].iter().collect();
            let _ = write!(out, "<span class=\"hl-num\">{}</span>", escape(&slice));
            prev_kw = None;
            continue;
        }

        // Attribute (`@foo`)
        if c == '@' && i + 1 < n && (chars[i + 1].is_ascii_alphabetic() || chars[i + 1] == '_') {
            let start = i;
            i += 1;
            while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let slice: String = chars[start..i].iter().collect();
            let _ = write!(out, "<span class=\"hl-attr\">{}</span>", escape(&slice));
            prev_kw = None;
            continue;
        }

        // Identifier / keyword / type / function
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let mut look = i;
            while look < n && chars[look] == ' ' {
                look += 1;
            }
            let followed_by_paren = look < n && chars[look] == '(';
            let followed_by_bang = i < n && chars[i] == '!';

            if let Some(&kw) = KEYWORDS.iter().find(|&&k| k == word) {
                let _ = write!(out, "<span class=\"hl-kw\">{}</span>", escape(&word));
                prev_kw = Some(kw);
            } else if PRIMITIVES.contains(&word.as_str()) {
                let _ = write!(out, "<span class=\"hl-type\">{}</span>", escape(&word));
                prev_kw = None;
            } else if followed_by_bang {
                i += 1;
                let _ = write!(out, "<span class=\"hl-macro\">{}!</span>", escape(&word));
                prev_kw = None;
            } else if prev_kw == Some("fn")
                || followed_by_paren && word.chars().next().is_some_and(|ch| ch.is_ascii_lowercase() || ch == '_')
            {
                let _ = write!(out, "<span class=\"hl-fn\">{}</span>", escape(&word));
                prev_kw = None;
            } else if word.chars().next().is_some_and(|ch| ch.is_ascii_uppercase()) {
                let _ = write!(out, "<span class=\"hl-type\">{}</span>", escape(&word));
                prev_kw = None;
            } else {
                out.push_str(&escape(&word));
                prev_kw = None;
            }
            continue;
        }

        if !c.is_whitespace() {
            prev_kw = None;
        }
        out.push_str(&escape(&c.to_string()));
        i += 1;
    }

    out
}

/// Highlights any `<pre><code class="language-burdin">...</code></pre>` blocks inside rendered doc HTML.
pub fn highlight_doc_code_blocks(html: &str) -> String {
    const OPEN: &str = "<pre><code class=\"language-burdin\">";
    const CLOSE: &str = "</code></pre>";
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find(OPEN) {
        out.push_str(&rest[..start]);
        out.push_str(OPEN);
        let after_open = &rest[start + OPEN.len()..];
        let Some(end) = after_open.find(CLOSE) else {
            out.push_str(after_open);
            return out;
        };
        let raw = unescape(&after_open[..end]);
        out.push_str(&burdin(&raw));
        out.push_str(CLOSE);
        rest = &after_open[end + CLOSE.len()..];
    }
    out.push_str(rest);
    out
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&gt;", ">").replace("&lt;", "<").replace("&amp;", "&")
}
