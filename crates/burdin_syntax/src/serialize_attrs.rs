//! Parsing and validation of `std.serialize` derive annotations (spec/serialization.md, SER17).

use crate::ast::*;
use burdin_diag::{Code, Diagnostics, Span};
use std::collections::HashSet;

/// Case-conversion rules for `#[rename_all("...")]` and `#[rename_all_fields("...")]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub(crate) enum RenameRule {
    LowerCase,
    UpperCase,
    PascalCase,
    CamelCase,
    SnakeCase,
    ScreamingSnakeCase,
    KebabCase,
    ScreamingKebabCase,
}

impl RenameRule {
    pub(crate) fn parse(s: &str) -> Option<Self> {
        match s {
            "lowercase" => Some(Self::LowerCase),
            "UPPERCASE" => Some(Self::UpperCase),
            "PascalCase" => Some(Self::PascalCase),
            "camelCase" => Some(Self::CamelCase),
            "snake_case" => Some(Self::SnakeCase),
            "SCREAMING_SNAKE_CASE" => Some(Self::ScreamingSnakeCase),
            "kebab-case" => Some(Self::KebabCase),
            "SCREAMING-KEBAB-CASE" => Some(Self::ScreamingKebabCase),
            _ => None,
        }
    }

    pub(crate) fn apply(self, name: &str) -> String {
        let words = split_words(name);
        if words.is_empty() {
            return name.to_string();
        }
        match self {
            Self::LowerCase => words.iter().map(|w| w.to_lowercase()).collect::<String>(),
            Self::UpperCase => words.iter().map(|w| w.to_uppercase()).collect::<String>(),
            Self::PascalCase => words.iter().map(|w| capitalize(w)).collect::<String>(),
            Self::CamelCase => {
                let mut out = String::new();
                for (i, w) in words.iter().enumerate() {
                    if i == 0 {
                        out.push_str(&w.to_lowercase());
                    } else {
                        out.push_str(&capitalize(w));
                    }
                }
                out
            }
            Self::SnakeCase => words.iter().map(|w| w.to_lowercase()).collect::<Vec<_>>().join("_"),
            Self::ScreamingSnakeCase => words.iter().map(|w| w.to_uppercase()).collect::<Vec<_>>().join("_"),
            Self::KebabCase => words.iter().map(|w| w.to_lowercase()).collect::<Vec<_>>().join("-"),
            Self::ScreamingKebabCase => words.iter().map(|w| w.to_uppercase()).collect::<Vec<_>>().join("-"),
        }
    }
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => {
            let mut out = String::new();
            for c in first.to_uppercase() {
                out.push(c);
            }
            for c in chars {
                for lc in c.to_lowercase() {
                    out.push(lc);
                }
            }
            out
        }
    }
}

fn split_words(name: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = name.chars().collect();
    for i in 0..chars.len() {
        let c = chars[i];
        if c == '_' || c == '-' {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        if c.is_uppercase() && !current.is_empty() {
            let prev_lower = chars[i - 1].is_lowercase() || chars[i - 1].is_ascii_digit();
            let next_lower = i + 1 < chars.len() && chars[i + 1].is_lowercase();
            if prev_lower || next_lower {
                words.push(std::mem::take(&mut current));
            }
        }
        current.push(c);
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// Container-level serialization annotations (on `struct` or `enum`).
#[derive(Debug, Default, Clone)]
pub(crate) struct ContainerAttrs {
    pub rename_ser: Option<String>,
    pub rename_de: Option<String>,
    pub rename_all: Option<RenameRule>,
    pub rename_all_fields: Option<RenameRule>,
    pub deny_unknown_fields: bool,
    pub default: Option<Option<String>>,
    pub tag: Option<(String, Span)>,
    pub content: Option<(String, Span)>,
    pub untagged: Option<Span>,
    pub transparent: Option<Span>,
    pub from: Option<String>,
    pub try_from: Option<String>,
    pub into: Option<String>,
    pub expecting: Option<String>,
    pub bound_ser: Option<String>,
    pub bound_de: Option<String>,
    pub variant_identifier: bool,
    pub field_identifier: bool,
}

/// Field-level serialization annotations (on `field`).
#[derive(Debug, Default, Clone)]
pub(crate) struct FieldAttrs {
    pub rename_ser: Option<String>,
    pub rename_de: Option<String>,
    pub aliases: Vec<(String, Span)>,
    pub default: Option<Option<String>>,
    pub skip_ser: bool,
    pub skip_de: bool,
    pub skip_ser_if: Option<String>,
    pub flatten: Option<Span>,
    pub serialize_with: Option<String>,
    pub deserialize_with: Option<String>,
    pub getter: Option<String>,
    pub bound_ser: Option<String>,
    pub bound_de: Option<String>,
}

/// Variant-level serialization annotations (on `variant`).
#[derive(Debug, Default, Clone)]
pub(crate) struct VariantAttrs {
    pub rename_ser: Option<String>,
    pub rename_de: Option<String>,
    pub rename_all: Option<RenameRule>,
    pub aliases: Vec<(String, Span)>,
    pub skip_ser: bool,
    pub skip_de: bool,
    pub other: Option<Span>,
    pub untagged: Option<Span>,
    pub serialize_with: Option<String>,
    pub deserialize_with: Option<String>,
}

/// Extracts a string literal argument from an annotation, if present.
fn str_arg(ann: &Annotation) -> Option<String> {
    let arg = ann.args.first()?;
    match &arg.expr.kind {
        ExprKind::Str(s) => Some(s.clone()),
        _ => None,
    }
}

fn non_empty_str(ann: &Annotation, what: &str, diags: &mut Diagnostics) -> Option<String> {
    let s = str_arg(ann)?;
    if s.trim().is_empty() {
        let d = diags.error(
            Code::INVALID_SERIALIZE_ATTR,
            ann.span,
            format!("`#[{}]` requires a non-empty {what}", ann.name.name),
        );
        d.label(ann.span, format!("empty {what}"));
        return None;
    }
    Some(s)
}

pub(crate) fn parse_container_attrs(
    annotations: &[Annotation],
    is_enum: bool,
    diags: &mut Diagnostics,
) -> ContainerAttrs {
    let mut attrs = ContainerAttrs::default();
    for ann in annotations {
        match ann.name.name.as_str() {
            "rename" => {
                if let Some(s) = str_arg(ann) {
                    attrs.rename_ser = Some(s.clone());
                    attrs.rename_de = Some(s);
                }
            }
            "rename_serialize" => {
                if let Some(s) = str_arg(ann) {
                    attrs.rename_ser = Some(s);
                }
            }
            "rename_deserialize" => {
                if let Some(s) = str_arg(ann) {
                    attrs.rename_de = Some(s);
                }
            }
            "rename_all" => {
                if let Some(s) = str_arg(ann) {
                    match RenameRule::parse(&s) {
                        Some(rule) => attrs.rename_all = Some(rule),
                        None => {
                            let d = diags.error(
                                Code::INVALID_SERIALIZE_ATTR,
                                ann.span,
                                format!("unknown `rename_all` case convention `{s}`"),
                            );
                            d.label(ann.span, "unknown case convention");
                            d.help(
                                "expected one of: lowercase, UPPERCASE, PascalCase, camelCase, snake_case, \
                                 SCREAMING_SNAKE_CASE, kebab-case, SCREAMING-KEBAB-CASE",
                            );
                        }
                    }
                }
            }
            "rename_all_fields" => {
                if let Some(s) = str_arg(ann) {
                    match RenameRule::parse(&s) {
                        Some(rule) => attrs.rename_all_fields = Some(rule),
                        None => {
                            let d = diags.error(
                                Code::INVALID_SERIALIZE_ATTR,
                                ann.span,
                                format!("unknown `rename_all_fields` case convention `{s}`"),
                            );
                            d.label(ann.span, "unknown case convention");
                        }
                    }
                }
            }
            "deny_unknown_fields" => attrs.deny_unknown_fields = true,
            "default" => {
                if ann.args.is_empty() {
                    attrs.default = Some(None);
                } else if let Some(p) = non_empty_str(ann, "function path", diags) {
                    attrs.default = Some(Some(p));
                }
            }
            "tag" => {
                if let Some(s) = non_empty_str(ann, "tag field name", diags) {
                    attrs.tag = Some((s, ann.span));
                }
            }
            "content" => {
                if let Some(s) = non_empty_str(ann, "content field name", diags) {
                    attrs.content = Some((s, ann.span));
                }
            }
            "untagged" => attrs.untagged = Some(ann.span),
            "transparent" => attrs.transparent = Some(ann.span),
            "from" => attrs.from = non_empty_str(ann, "type name", diags),
            "try_from" => attrs.try_from = non_empty_str(ann, "type name", diags),
            "into" => attrs.into = non_empty_str(ann, "type name", diags),
            "expecting" => attrs.expecting = str_arg(ann),
            "bound" => {
                if let Some(s) = str_arg(ann) {
                    attrs.bound_ser = Some(s.clone());
                    attrs.bound_de = Some(s);
                }
            }
            "bound_serialize" => attrs.bound_ser = str_arg(ann),
            "bound_deserialize" => attrs.bound_de = str_arg(ann),
            "variant_identifier" => attrs.variant_identifier = true,
            "field_identifier" => attrs.field_identifier = true,
            _ => {}
        }
    }
    if is_enum {
        if let (Some((_, tag_span)), Some(untagged_span)) = (&attrs.tag, attrs.untagged) {
            let d = diags.error(
                Code::INVALID_SERIALIZE_ATTR,
                untagged_span,
                "`#[untagged]` cannot be combined with `#[tag]`",
            );
            d.label(untagged_span, "conflicts with `#[tag]`");
            d.label(*tag_span, "`#[tag]` specified here");
        }
        if let (None, Some((_, content_span))) = (&attrs.tag, &attrs.content) {
            let d = diags.error(
                Code::INVALID_SERIALIZE_ATTR,
                *content_span,
                "`#[content]` requires `#[tag]` on the same enum",
            );
            d.label(*content_span, "missing `#[tag]`");
        }
    }
    attrs
}

pub(crate) fn parse_field_attrs(annotations: &[Annotation], diags: &mut Diagnostics) -> FieldAttrs {
    let mut attrs = FieldAttrs::default();
    for ann in annotations {
        match ann.name.name.as_str() {
            "rename" => {
                if let Some(s) = str_arg(ann) {
                    attrs.rename_ser = Some(s.clone());
                    attrs.rename_de = Some(s);
                }
            }
            "rename_serialize" => {
                if let Some(s) = str_arg(ann) {
                    attrs.rename_ser = Some(s);
                }
            }
            "rename_deserialize" => {
                if let Some(s) = str_arg(ann) {
                    attrs.rename_de = Some(s);
                }
            }
            "alias" => {
                if let Some(s) = str_arg(ann) {
                    attrs.aliases.push((s, ann.span));
                }
            }
            "default" => {
                if ann.args.is_empty() {
                    attrs.default = Some(None);
                } else if let Some(p) = non_empty_str(ann, "function path", diags) {
                    attrs.default = Some(Some(p));
                }
            }
            "skip" => {
                attrs.skip_ser = true;
                attrs.skip_de = true;
            }
            "skip_serializing" => attrs.skip_ser = true,
            "skip_deserializing" => attrs.skip_de = true,
            "skip_serializing_if" => attrs.skip_ser_if = non_empty_str(ann, "predicate path", diags),
            "flatten" => attrs.flatten = Some(ann.span),
            "serialize_with" => attrs.serialize_with = non_empty_str(ann, "function path", diags),
            "deserialize_with" => attrs.deserialize_with = non_empty_str(ann, "function path", diags),
            "with" => {
                if let Some(m) = non_empty_str(ann, "module path", diags) {
                    attrs.serialize_with = Some(format!("{m}.serialize"));
                    attrs.deserialize_with = Some(format!("{m}.deserialize"));
                }
            }
            "getter" => attrs.getter = non_empty_str(ann, "getter path", diags),
            "bound" => {
                if let Some(s) = str_arg(ann) {
                    attrs.bound_ser = Some(s.clone());
                    attrs.bound_de = Some(s);
                }
            }
            "bound_serialize" => attrs.bound_ser = str_arg(ann),
            "bound_deserialize" => attrs.bound_de = str_arg(ann),
            _ => {}
        }
    }
    attrs
}

pub(crate) fn parse_variant_attrs(annotations: &[Annotation], diags: &mut Diagnostics) -> VariantAttrs {
    let mut attrs = VariantAttrs::default();
    for ann in annotations {
        match ann.name.name.as_str() {
            "rename" => {
                if let Some(s) = str_arg(ann) {
                    attrs.rename_ser = Some(s.clone());
                    attrs.rename_de = Some(s);
                }
            }
            "rename_serialize" => {
                if let Some(s) = str_arg(ann) {
                    attrs.rename_ser = Some(s);
                }
            }
            "rename_deserialize" => {
                if let Some(s) = str_arg(ann) {
                    attrs.rename_de = Some(s);
                }
            }
            "rename_all" => {
                if let Some(s) = str_arg(ann) {
                    match RenameRule::parse(&s) {
                        Some(rule) => attrs.rename_all = Some(rule),
                        None => {
                            let d = diags.error(
                                Code::INVALID_SERIALIZE_ATTR,
                                ann.span,
                                format!("unknown `rename_all` case convention `{s}`"),
                            );
                            d.label(ann.span, "unknown case convention");
                        }
                    }
                }
            }
            "alias" => {
                if let Some(s) = str_arg(ann) {
                    attrs.aliases.push((s, ann.span));
                }
            }
            "skip" => {
                attrs.skip_ser = true;
                attrs.skip_de = true;
            }
            "skip_serializing" => attrs.skip_ser = true,
            "skip_deserializing" => attrs.skip_de = true,
            "other" => attrs.other = Some(ann.span),
            "untagged" => attrs.untagged = Some(ann.span),
            "serialize_with" => attrs.serialize_with = non_empty_str(ann, "function path", diags),
            "deserialize_with" => attrs.deserialize_with = non_empty_str(ann, "function path", diags),
            "with" => {
                if let Some(m) = non_empty_str(ann, "module path", diags) {
                    attrs.serialize_with = Some(format!("{m}.serialize"));
                    attrs.deserialize_with = Some(format!("{m}.deserialize"));
                }
            }
            _ => {}
        }
    }
    attrs
}

/// Computes the serialized name of a field.
pub(crate) fn field_ser_name(field: &FieldDecl, attrs: &FieldAttrs, rename_all: Option<RenameRule>) -> String {
    if let Some(ref r) = attrs.rename_ser {
        return r.clone();
    }
    if let Some(rule) = rename_all {
        return rule.apply(&field.name.name);
    }
    field.name.name.clone()
}

/// Computes the deserialized name of a field.
pub(crate) fn field_de_name(field: &FieldDecl, attrs: &FieldAttrs, rename_all: Option<RenameRule>) -> String {
    if let Some(ref r) = attrs.rename_de {
        return r.clone();
    }
    if let Some(rule) = rename_all {
        return rule.apply(&field.name.name);
    }
    field.name.name.clone()
}

/// Computes the serialized name of a variant.
pub(crate) fn variant_ser_name(variant: &Variant, attrs: &VariantAttrs, rename_all: Option<RenameRule>) -> String {
    if let Some(ref r) = attrs.rename_ser {
        return r.clone();
    }
    if let Some(rule) = rename_all {
        return rule.apply(&variant.name.name);
    }
    variant.name.name.clone()
}

/// Computes the deserialized name of a variant.
pub(crate) fn variant_de_name(variant: &Variant, attrs: &VariantAttrs, rename_all: Option<RenameRule>) -> String {
    if let Some(ref r) = attrs.rename_de {
        return r.clone();
    }
    if let Some(rule) = rename_all {
        return rule.apply(&variant.name.name);
    }
    variant.name.name.clone()
}

/// Validates struct fields for duplicate names and `#[transparent]` constraints.
pub(crate) fn validate_struct(s: &StructDecl, cattrs: &ContainerAttrs, fattrs: &[FieldAttrs], diags: &mut Diagnostics) {
    if let Some(span) = cattrs.transparent {
        let active: Vec<usize> =
            fattrs.iter().enumerate().filter(|(_, fa)| !(fa.skip_ser && fa.skip_de)).map(|(i, _)| i).collect();
        if active.len() != 1 {
            let d = diags.error(
                Code::INVALID_SERIALIZE_ATTR,
                span,
                format!(
                    "`#[transparent]` requires a struct with exactly one non-skipped field, found {}",
                    active.len()
                ),
            );
            d.label(span, "invalid `#[transparent]`");
        }
    }
    validate_field_names(&s.fields, fattrs, cattrs.rename_all, diags);
}

pub(crate) fn validate_field_names(
    fields: &[FieldDecl],
    fattrs: &[FieldAttrs],
    rename_all: Option<RenameRule>,
    diags: &mut Diagnostics,
) {
    let mut ser_seen: HashSet<String> = HashSet::new();
    let mut de_seen: HashSet<String> = HashSet::new();
    for (f, fa) in fields.iter().zip(fattrs.iter()) {
        if fa.flatten.is_some() {
            continue;
        }
        if !fa.skip_ser {
            let name = field_ser_name(f, fa, rename_all);
            if !ser_seen.insert(name.clone()) {
                let d = diags.error(
                    Code::INVALID_SERIALIZE_ATTR,
                    f.name.span,
                    format!("duplicate serialized field name `{name}`"),
                );
                d.label(f.name.span, "duplicate serialized name");
            }
        }
        if !fa.skip_de {
            let name = field_de_name(f, fa, rename_all);
            if !de_seen.insert(name.clone()) {
                let d = diags.error(
                    Code::INVALID_SERIALIZE_ATTR,
                    f.name.span,
                    format!("duplicate deserialized field name `{name}`"),
                );
                d.label(f.name.span, "duplicate deserialized name");
            }
            for (alias, span) in &fa.aliases {
                if !de_seen.insert(alias.clone()) {
                    let d = diags.error(
                        Code::INVALID_SERIALIZE_ATTR,
                        *span,
                        format!("duplicate deserialized field name or alias `{alias}`"),
                    );
                    d.label(*span, "duplicate alias");
                }
            }
        }
    }
}

/// Validates enum variants for duplicate names and `#[other]` constraints.
pub(crate) fn validate_enum(e: &EnumDecl, cattrs: &ContainerAttrs, vattrs: &[VariantAttrs], diags: &mut Diagnostics) {
    let mut ser_seen: HashSet<String> = HashSet::new();
    let mut de_seen: HashSet<String> = HashSet::new();
    let mut other_seen: Option<Span> = None;
    let is_ident = cattrs.variant_identifier || cattrs.field_identifier;
    for (v, va) in e.variants.iter().zip(vattrs.iter()) {
        if let Some(span) = va.other {
            if let Some(first) = other_seen {
                let d = diags.error(
                    Code::INVALID_SERIALIZE_ATTR,
                    span,
                    "only one variant of an enum can be marked `#[other]`",
                );
                d.label(span, "duplicate `#[other]`");
                d.label(first, "first `#[other]` here");
            } else {
                other_seen = Some(span);
            }
            let valid_other = match &v.kind {
                VariantKind::Unit => true,
                VariantKind::Tuple(ts) if is_ident && ts.len() == 1 => true,
                _ => false,
            };
            if !valid_other {
                let d =
                    diags.error(Code::INVALID_SERIALIZE_ATTR, span, "`#[other]` can only be applied to a unit variant");
                d.label(span, "variant has a payload");
            }
        }
        if !va.skip_ser && va.untagged.is_none() {
            let name = variant_ser_name(v, va, cattrs.rename_all);
            if !ser_seen.insert(name.clone()) {
                let d = diags.error(
                    Code::INVALID_SERIALIZE_ATTR,
                    v.name.span,
                    format!("duplicate serialized variant name `{name}`"),
                );
                d.label(v.name.span, "duplicate serialized name");
            }
        }
        if !va.skip_de && va.untagged.is_none() {
            let name = variant_de_name(v, va, cattrs.rename_all);
            if !de_seen.insert(name.clone()) {
                let d = diags.error(
                    Code::INVALID_SERIALIZE_ATTR,
                    v.name.span,
                    format!("duplicate deserialized variant name `{name}`"),
                );
                d.label(v.name.span, "duplicate deserialized name");
            }
            for (alias, span) in &va.aliases {
                if !de_seen.insert(alias.clone()) {
                    let d = diags.error(
                        Code::INVALID_SERIALIZE_ATTR,
                        *span,
                        format!("duplicate deserialized variant name or alias `{alias}`"),
                    );
                    d.label(*span, "duplicate alias");
                }
            }
        }
    }
}
