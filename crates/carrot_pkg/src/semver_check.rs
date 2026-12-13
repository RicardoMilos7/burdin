//! SemVer compatibility checking (`spec/packages.md`, PKG54; issue #359): compare a package's public API with
//! the last published version's and warn about breaking changes under a patch or minor bump. It is a lint, not
//! a hard failure: `carrot publish` prints the warning and publishes anyway.
//!
//! The public API of a package is the set of its top-level declarations that are not `priv`: functions (by
//! normalized signature), structs (by field names and types), enums (by variants), type aliases, and constants
//! (by type). A change is breaking when an item disappears, a function's signature changes, a struct field is
//! removed or changes type, an enum variant is removed or changes payload, or a type or constant changes.

use carrot_query::semver::Version;
use std::collections::BTreeMap;

/// The public API of `(path, text)` source files: item key (`fn name`, `struct name`, ...) to a normalized
/// description of the item (its signature, fields, or variants).
pub fn extract_api(files: &[(String, String)]) -> BTreeMap<String, String> {
    let mut api = BTreeMap::new();
    let mut lines: Vec<String> = Vec::new();
    for (_, text) in files {
        lines.extend(text.lines().map(|line| carrot_query::package::strip_comment(line).trim().to_string()));
    }
    let mut depth = 0i64;
    let mut index = 0usize;
    while index < lines.len() {
        let line = lines[index].clone();
        index += 1;
        let is_top = depth == 0 && !line.is_empty();
        if is_top && let Some((key, value, consumed)) = parse_item(&lines, index - 1) {
            // `consumed` counts the lines past the declaration line this item spans (its block included).
            api.insert(key, value);
            if consumed > 0 {
                for skipped in &lines[index - 1..index - 1 + consumed + 1] {
                    depth += brace_delta(skipped);
                }
                if depth < 0 {
                    depth = 0;
                }
                index += consumed;
                continue;
            }
        }
        depth += brace_delta(&line);
        if depth < 0 {
            depth = 0;
        }
    }
    api
}

/// Parses one top-level declaration starting at `lines[start]`; returns its key, value, and how many further
/// lines its block spans. `None` when the line declares nothing public.
fn parse_item(lines: &[String], start: usize) -> Option<(String, String, usize)> {
    let line = lines[start].trim();
    if line.starts_with("priv ") || line.starts_with("//") {
        return None;
    }
    let (kind, rest) = if let Some(rest) = line.strip_prefix("fn ") {
        ("fn", rest)
    } else if let Some(rest) = line.strip_prefix("struct ") {
        ("struct", rest)
    } else if let Some(rest) = line.strip_prefix("enum ") {
        ("enum", rest)
    } else if let Some(rest) = line.strip_prefix("type ") {
        ("type", rest)
    } else {
        let rest = line.strip_prefix("const ")?;
        ("const", rest)
    };
    let name = take_ident(rest)?;
    let key = format!("{kind} {name}");
    match kind {
        "fn" => {
            // The signature runs to the opening brace of the body (or to `=` for a bodyless declaration).
            let mut text = line.to_string();
            let mut consumed = 0usize;
            while !text.contains('{') && !text.contains('=') && start + consumed + 1 < lines.len() {
                consumed += 1;
                text.push(' ');
                text.push_str(lines[start + consumed].trim());
            }
            let signature = text.split('{').next().unwrap_or(&text);
            Some((key, normalize(signature), consumed))
        }
        "struct" | "enum" => {
            // The members are the text between the declaration's outer braces, on the same line or below.
            let mut inner = String::new();
            let mut consumed = 0usize;
            let mut depth = 0i64;
            let mut started = false;
            'scan: for (offset, text_line) in lines[start..].iter().enumerate() {
                consumed = offset;
                for c in text_line.chars() {
                    if !started {
                        if c == '{' {
                            started = true;
                            depth = 1;
                        }
                        continue;
                    }
                    match c {
                        '{' => {
                            depth += 1;
                            inner.push(c);
                        }
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break 'scan;
                            }
                            inner.push(c);
                        }
                        _ => inner.push(c),
                    }
                }
                inner.push(' ');
            }
            if !started {
                // A tuple struct or a declaration without a block: the line is the whole description.
                return Some((key, normalize(line), 0));
            }
            let members: Vec<String> = split_members(&inner)
                .iter()
                .filter_map(|member| {
                    let member = normalize(member);
                    if member.is_empty() || member.starts_with("priv ") || member.starts_with("#[") {
                        None
                    } else {
                        Some(member)
                    }
                })
                .collect();
            Some((key, members.join("; "), consumed))
        }
        "type" | "const" => {
            let mut text = line.to_string();
            let mut consumed = 0usize;
            let whole = |text: &str| {
                let opens = text.matches(['(', '[', '<']).count();
                let closes = text.matches([')', ']', '>']).count();
                opens <= closes
            };
            while !whole(&text) && start + consumed + 1 < lines.len() {
                consumed += 1;
                text.push(' ');
                text.push_str(lines[start + consumed].trim());
            }
            let value = if kind == "const" {
                // The type is the part that a breaking change alters; the initializer may change freely.
                text.split('=').next().unwrap_or(&text).to_string()
            } else {
                text
            };
            Some((key, normalize(&value), consumed))
        }
        _ => None,
    }
}

/// Splits block text into members on the commas that are not inside `<...>`, `(...)`, or `[...]`.
fn split_members(text: &str) -> Vec<String> {
    let mut members = Vec::new();
    let mut depth = 0i64;
    let mut current = String::new();
    for c in text.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                members.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    if !current.trim().is_empty() {
        members.push(current);
    }
    members
}

/// The leading identifier of `text`, when it has one.
fn take_ident(text: &str) -> Option<String> {
    let ident: String = text.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    if ident.is_empty() || ident.chars().next().is_some_and(|c| c.is_ascii_digit()) { None } else { Some(ident) }
}

/// Whitespace-collapsed text, so formatting differences are not API differences.
fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The net brace delta of one source line, ignoring braces in strings and char literals.
fn brace_delta(line: &str) -> i64 {
    let mut delta = 0i64;
    let mut in_string = false;
    let mut in_char = false;
    let mut escaped = false;
    for c in line.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if in_string || in_char => escaped = true,
            '"' if !in_char => in_string = !in_string,
            '\'' if !in_string => in_char = !in_char,
            '{' if !in_string && !in_char => delta += 1,
            '}' if !in_string && !in_char => delta -= 1,
            _ => {}
        }
    }
    delta
}

/// The breaking changes from `old` to `new`, one entry each, in item order (PKG54).
pub fn breaking_changes(old: &BTreeMap<String, String>, new: &BTreeMap<String, String>) -> Vec<String> {
    let mut breaking = Vec::new();
    for (key, old_value) in old {
        match new.get(key) {
            None => breaking.push(format!("{key} was removed")),
            Some(new_value) if new_value != old_value => {
                if let Some(kind) = key.split(' ').next()
                    && (kind == "struct" || kind == "enum")
                {
                    let new_members: std::collections::BTreeSet<&str> =
                        new_value.split("; ").filter(|m| !m.is_empty()).collect();
                    for member in old_value.split("; ").filter(|m| !m.is_empty()) {
                        if !new_members.contains(member) {
                            // A field whose type changed reads as a removal plus an addition; name it once.
                            let field = member.split(':').next().unwrap_or(member).trim();
                            let changed = new_members.iter().any(|m| m.split(':').next().unwrap_or(m).trim() == field);
                            if changed {
                                breaking.push(format!("{key}: `{field}` changed type"));
                            } else if kind == "struct" {
                                breaking.push(format!("{key}: field `{field}` was removed"));
                            } else {
                                breaking.push(format!("{key}: variant `{field}` was removed"));
                            }
                        }
                    }
                } else {
                    breaking.push(format!("{key} changed: `{old_value}` -> `{new_value}`"));
                }
            }
            _ => {}
        }
    }
    breaking
}

/// The warning for `breaking` changes published as `current` after `previous`, or `None` when the bump is
/// allowed to break (PKG54): a major bump always may; under `0.x` a minor bump may; a patch bump, and a minor
/// bump at `>= 1.0`, may not hide a breaking change. A version that is not newer never warns.
pub fn bump_warning(previous: &Version, current: &Version, breaking: &[String]) -> Option<String> {
    if breaking.is_empty() || current <= previous {
        return None;
    }
    let allowed_to_break =
        current.major > previous.major || (previous.major == 0 && current.major == 0 && current.minor > previous.minor);
    if allowed_to_break {
        return None;
    }
    let kind = if current.minor == previous.minor { "patch" } else { "minor" };
    Some(format!("breaking API change under a {kind} bump from {previous} to {current}: {}", breaking.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn api(source: &str) -> BTreeMap<String, String> {
        extract_api(&[("src/lib.ct".to_string(), source.to_string())])
    }

    #[test]
    fn public_items_are_extracted_and_private_ones_are_not() {
        let api =
            api("fn add(a: i64, b: i64) -> i64 { a + b }\npriv fn helper() {}\nstruct Point { x: i64, y: i64 }\n\
             enum Shape { Dot, Circle(i64) }\nconst LIMIT: i64 = 3\ntype Name = String\n");
        assert_eq!(api["fn add"], "fn add(a: i64, b: i64) -> i64");
        assert!(!api.contains_key("fn helper"));
        assert_eq!(api["struct Point"], "x: i64; y: i64");
        assert_eq!(api["enum Shape"], "Dot; Circle(i64)");
        assert_eq!(api["const LIMIT"], "const LIMIT: i64");
        assert_eq!(api["type Name"], "type Name = String");
    }

    #[test]
    fn breaking_changes_name_removals_and_signature_changes() {
        let old = api("fn keep() {}\nfn gone() {}\nfn sig(a: i64) {}\nstruct S { a: i64, b: i64 }\n");
        let new = api("fn keep() {}\nfn sig(a: String) {}\nstruct S { a: i64 }\nfn added() {}\n");
        let breaking = breaking_changes(&old, &new);
        assert!(breaking.iter().any(|b| b.contains("fn gone was removed")), "{breaking:?}");
        assert!(breaking.iter().any(|b| b.contains("fn sig changed")), "{breaking:?}");
        assert!(breaking.iter().any(|b| b.contains("field `b` was removed")), "{breaking:?}");
        assert_eq!(breaking.len(), 3, "{breaking:?}");
    }

    #[test]
    fn a_field_type_change_is_one_breaking_change() {
        let old = api("struct S { a: i64 }\n");
        let new = api("struct S { a: String }\n");
        let breaking = breaking_changes(&old, &new);
        assert_eq!(breaking, ["struct S: `a` changed type"]);
    }

    #[test]
    fn bump_kinds_follow_semver() {
        let breaking = vec!["fn gone was removed".to_string()];
        let v = |s: &str| Version::parse(s).unwrap();
        assert!(bump_warning(&v("1.2.3"), &v("1.2.4"), &breaking).unwrap().contains("patch bump"));
        assert!(bump_warning(&v("1.2.3"), &v("1.3.0"), &breaking).unwrap().contains("minor bump"));
        assert!(bump_warning(&v("0.1.2"), &v("0.1.3"), &breaking).is_some());
        assert!(bump_warning(&v("2.0.0"), &v("1.2.4"), &breaking).is_none(), "not newer");
        assert!(bump_warning(&v("1.2.3"), &v("2.0.0"), &breaking).is_none(), "major may break");
        assert!(bump_warning(&v("0.1.2"), &v("0.2.0"), &breaking).is_none(), "0.x minor may break");
        assert!(bump_warning(&v("1.2.3"), &v("1.2.4"), &[]).is_none());
    }
}
