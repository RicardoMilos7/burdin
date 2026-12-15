//! `derives (Debug, Serialize, Deserialize)`: the generated impl blocks (spec/derives.md and
//! spec/serialization.md).
//!
//! Each impl is written as Carrot source text, parsed with the ordinary parser, and added to the file's items, so
//! a derived impl is the same thing as one written by hand. Every token of the generated text carries the span of
//! the derive in the `: A, B` list, which is where a diagnostic about the generated code is reported.

use crate::ast::*;
use crate::lexer::lex;
use crate::parser::parse_file;
use crate::serialize_attrs::*;
use carrot_diag::{Diagnostics, FileId, Span};

/// Appends the impl block of every struct and enum that derives `Debug`, `Serialize`, or `Deserialize`.
pub fn expand_derives(file: &mut File, id: FileId, diags: &mut Diagnostics) {
    let mut generated: Vec<(String, Span)> = Vec::new();
    for item in &file.items {
        match item {
            Item::Struct(s) => {
                if let Some(span) = derive_span(&s.derives, "Debug") {
                    generated.push((struct_impl(s), span));
                }
                let ser_span = derive_span(&s.derives, "Serialize");
                let de_span = derive_span(&s.derives, "Deserialize");
                if ser_span.is_some() || de_span.is_some() {
                    let cattrs = parse_container_attrs(&s.annotations, false, diags);
                    let fattrs: Vec<FieldAttrs> =
                        s.fields.iter().map(|f| parse_field_attrs(&f.annotations, diags)).collect();
                    validate_struct(s, &cattrs, &fattrs, diags);
                    if let Some(span) = ser_span {
                        generated.push((serialize_struct_impl_with(s, &cattrs, &fattrs), span));
                    }
                    if let Some(span) = de_span {
                        generated.push((deserialize_struct_impl_with(s, &cattrs, &fattrs), span));
                    }
                }
            }
            Item::Enum(e) => {
                if let Some(span) = derive_span(&e.derives, "Debug") {
                    generated.push((enum_impl(e), span));
                }
                let ser_span = derive_span(&e.derives, "Serialize");
                let de_span = derive_span(&e.derives, "Deserialize");
                if ser_span.is_some() || de_span.is_some() {
                    let cattrs = parse_container_attrs(&e.annotations, true, diags);
                    let vattrs: Vec<VariantAttrs> =
                        e.variants.iter().map(|v| parse_variant_attrs(&v.annotations, diags)).collect();
                    validate_enum(e, &cattrs, &vattrs, diags);
                    if let Some(span) = ser_span {
                        generated.push((serialize_enum_impl_with(e, &cattrs, &vattrs), span));
                    }
                    if let Some(span) = de_span {
                        generated.push((deserialize_enum_impl_with(e, &cattrs, &vattrs), span));
                    }
                }
            }
            _ => {}
        }
    }
    for (text, span) in generated {
        // The generated text is lexed and parsed like a file of its own; only its spans are replaced, so that
        // they point into the real file.
        let mut scratch = Diagnostics::default();
        let mut lexed = lex(id, &text, &mut scratch);
        for token in &mut lexed.tokens {
            token.span = span;
        }
        let mut parsed = parse_file(id, lexed, &mut scratch);
        crate::spans::map_spans(&mut parsed, &mut |s| *s = span);
        debug_assert!(!scratch.has_errors(), "generated impl does not parse:\n{text}");
        file.items.append(&mut parsed.items);
    }
}

/// The span of the derive named `name` in a declaration's `: A, B` list, if it is there.
fn derive_span(derives: &[Type], name: &str) -> Option<Span> {
    derives.iter().find_map(|t| match &t.kind {
        TypeKind::Path(segs) if segs.len() == 1 && segs[0].args.is_empty() && segs[0].name.name == name => Some(t.span),
        _ => None,
    })
}

/// `Name<A, B>: Iface where A: Iface, B: Iface`.
fn head(name: &str, generics: &[GenericParam], iface: &str) -> String {
    head_with_bound(name, generics, iface, None)
}

fn head_with_bound(name: &str, generics: &[GenericParam], iface: &str, custom_bound: Option<&str>) -> String {
    let type_head = if generics.is_empty() {
        format!("{name}: {iface}")
    } else {
        let params: Vec<&str> = generics.iter().map(|g| g.name.name.as_str()).collect();
        format!("{name}<{}>: {iface}", params.join(", "))
    };
    if let Some(clause) = custom_bound {
        let trimmed = clause.trim();
        if trimmed.is_empty() {
            return type_head;
        }
        return format!("{type_head} where {trimmed}");
    }
    // A const parameter is a number: it has nothing to implement.
    let wheres: Vec<String> =
        generics.iter().filter(|g| g.const_ty.is_none()).map(|g| format!("{}: {iface}", g.name.name)).collect();
    if wheres.is_empty() {
        return type_head;
    }
    format!("{type_head} where {}", wheres.join(", "))
}

// ----- Debug ---------------------------------------------------------------------------------------------------

/// The statements that write `fields` as `Name { a: .., b: .. }`, each value read with `value(index)`.
fn named_fields(name: &str, fields: &[String], value: &dyn Fn(usize) -> String) -> String {
    if fields.is_empty() {
        return format!("        f.write_str(\"{name}\")\n");
    }
    let mut out = String::new();
    for (i, field) in fields.iter().enumerate() {
        let lead = if i == 0 { format!("{name} {{{{ ") } else { ", ".to_string() };
        out.push_str(&format!("        f.write_str(\"{lead}{field}: \")\n"));
        out.push_str(&format!("        {}.debug(mut f)\n", value(i)));
    }
    out.push_str("        f.write_str(\" }}\")\n");
    out
}

fn tuple_fields(name: &str, count: usize, value: &dyn Fn(usize) -> String) -> String {
    let mut out = format!("        f.write_str(\"{name}(\")\n");
    for i in 0..count {
        if i > 0 {
            out.push_str("        f.write_str(\", \")\n");
        }
        out.push_str(&format!("        {}.debug(mut f)\n", value(i)));
    }
    out.push_str("        f.write_str(\")\")\n");
    out
}

fn struct_impl(s: &StructDecl) -> String {
    let name = &s.name.name;
    let fields: Vec<String> = s.fields.iter().map(|f| f.name.name.clone()).collect();
    let body = named_fields(name, &fields, &|i| format!("self.{}", fields[i]));
    format!("{} {{\n    fn debug(self, mut f: Formatter) {{\n{body}    }}\n}}\n", head(name, &s.generics, "Debug"))
}

fn enum_impl(e: &EnumDecl) -> String {
    let name = &e.name.name;
    let mut arms = String::new();
    for v in &e.variants {
        let variant = &v.name.name;
        match &v.kind {
            VariantKind::Unit => {
                arms.push_str(&format!(
                    "        {name}.{variant} => {{\n            f.write_str(\"{variant}\")\n        }}\n"
                ));
            }
            VariantKind::Tuple(types) => {
                let binds: Vec<String> = (0..types.len()).map(|i| format!("__a{i}")).collect();
                let body = tuple_fields(variant, types.len(), &|i| format!("__a{i}"));
                arms.push_str(&format!("        {name}.{variant}({}) => {{\n{body}        }}\n", binds.join(", ")));
            }
            VariantKind::Struct(fields) => {
                let names: Vec<String> = fields.iter().map(|f| f.name.name.clone()).collect();
                let binds: Vec<String> = names.iter().enumerate().map(|(i, n)| format!("{n}: __a{i}")).collect();
                let body = named_fields(variant, &names, &|i| format!("__a{i}"));
                arms.push_str(&format!(
                    "        {name}.{variant} {{ {} }} => {{\n{body}        }}\n",
                    binds.join(", ")
                ));
            }
        }
    }
    if e.variants.is_empty() {
        arms.push_str("        else => {}\n");
    }
    format!(
        "{} {{\n    fn debug(self, mut f: Formatter) {{\n        match self {{\n{arms}        }}\n    }}\n}}\n",
        head(name, &e.generics, "Debug")
    )
}

// ----- Serialize -----------------------------------------------------------------------------------------------

/// The source text of a type, as written, for the annotations the generated reader needs.
fn type_text(t: &Type) -> String {
    match &t.kind {
        TypeKind::Path(segs) => segs
            .iter()
            .map(|seg| {
                if seg.args.is_empty() {
                    seg.name.name.clone()
                } else {
                    let args: Vec<String> = seg.args.iter().map(type_text).collect();
                    format!("{}<{}>", seg.name.name, args.join(", "))
                }
            })
            .collect::<Vec<_>>()
            .join("."),
        TypeKind::Unit => "()".to_string(),
        TypeKind::Infer => "_".to_string(),
        TypeKind::Tuple(items) => {
            let items: Vec<String> = items.iter().map(type_text).collect();
            format!("({})", items.join(", "))
        }
        TypeKind::Array(item, len) => format!("[{}; {}]", type_text(item), expr_text(len)),
        TypeKind::Slice(item) => format!("[{}]", type_text(item)),
        TypeKind::Ref { mutable, ty } => {
            if *mutable {
                format!("&mut {}", type_text(ty))
            } else {
                format!("&{}", type_text(ty))
            }
        }
        TypeKind::SelfType => "Self".to_string(),
        TypeKind::Projection(p) => match &p.iface {
            Some(iface) => format!("<{} as {}>.{}", type_text(&p.self_ty), type_text(iface), p.name.name),
            None => format!("{}.{}", type_text(&p.self_ty), p.name.name),
        },
        TypeKind::Any(inner) => format!("any {}", type_text(inner)),
        TypeKind::Impl(inner) => format!("impl {}", type_text(inner)),
        TypeKind::Fn { .. } => "Fn(..)".to_string(),
        TypeKind::Const(e) => expr_text(e),
        TypeKind::Never => "!".to_string(),
    }
}

/// The text of a constant argument, for an array's length.
fn expr_text(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Int(n) => n.to_string(),
        ExprKind::Name { name, .. } => name.name.clone(),
        _ => "0".to_string(),
    }
}

/// A single-segment path with no arguments, the shape the built-in type names take.
fn bare_name(t: &Type) -> Option<&str> {
    match &t.kind {
        TypeKind::Path(segs) if segs.len() == 1 && segs[0].args.is_empty() => Some(segs[0].name.name.as_str()),
        _ => None,
    }
}

/// The scalar helper's suffix, for a type written as a scalar name: `i32` gives `i32`.
fn scalar_helper(t: &Type) -> Option<&str> {
    let name = bare_name(t)?;
    matches!(
        name,
        "bool"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "isize"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "usize"
            | "f32"
            | "f64"
            | "char"
    )
    .then_some(name)
}

/// The built-in container shapes a field can be written as (spec/serialization.md, SER2).
enum Container {
    List,
    Map,
    Option,
    Result,
    Tuple2,
    Tuple3,
    Tuple4,
}

/// The container a type is written as, if any.
fn container(t: &Type) -> Option<Container> {
    match &t.kind {
        TypeKind::Path(segs) if segs.len() == 1 => {
            let seg = &segs[0];
            match (seg.name.name.as_str(), seg.args.len()) {
                ("List", 1) => Some(Container::List),
                ("Map", 2) => Some(Container::Map),
                ("Option", 1) => Some(Container::Option),
                ("Result", 2) => Some(Container::Result),
                _ => None,
            }
        }
        TypeKind::Tuple(items) => match items.len() {
            2 => Some(Container::Tuple2),
            3 => Some(Container::Tuple3),
            4 => Some(Container::Tuple4),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `t` is `List<u8>`, the bytes shape (spec/serialization.md, SER2).
fn is_bytes(t: &Type) -> bool {
    let TypeKind::Path(segs) = &t.kind else { return false };
    segs.len() == 1
        && segs[0].name.name == "List"
        && segs[0].args.len() == 1
        && bare_name(&segs[0].args[0]) == Some("u8")
}

/// The expression that writes `value` (a place of type `t`) with `s`, without the trailing `?`.
fn write_call(t: &Type, value: &str) -> String {
    if let Some(name) = scalar_helper(t) {
        return format!("serialize_{name}(mut s, {value})");
    }
    if bare_name(t) == Some("String") {
        return format!("serialize_str(mut s, {value}.as_str())");
    }
    if matches!(t.kind, TypeKind::Unit) {
        return "serialize_unit(mut s)".to_string();
    }
    if is_bytes(t) {
        return format!("serialize_bytes(mut s, {value}.as_slice())");
    }
    // A path to a user type, a type alias, or a type parameter: that type implements `Serialize`.
    format!("{value}.serialize(mut s)")
}

/// The expression that reads a value of type `t` from `d`, without the trailing `?`. Only the scalars, strings,
/// bytes, unit, and a type that implements `Deserialize` itself: the containers are written out by `write_value`
/// and `read_value`.
fn read_call(t: &Type) -> String {
    if let Some(name) = scalar_helper(t) {
        return format!("deserialize_{name}(mut d)");
    }
    if bare_name(t) == Some("String") {
        return "deserialize_str(mut d)".to_string();
    }
    if matches!(t.kind, TypeKind::Unit) {
        return "deserialize_unit(mut d)".to_string();
    }
    if is_bytes(t) {
        return "deserialize_bytes(mut d)".to_string();
    }
    format!("{}.deserialize(mut d)", type_text(t))
}

/// The type arguments of a one-segment path, or an empty slice.
fn path_args(t: &Type) -> &[Type] {
    match &t.kind {
        TypeKind::Path(segs) if segs.len() == 1 => &segs[0].args,
        _ => &[],
    }
}

/// The statements that write `value` (a place of type `t`) at `indent`, each ending in a newline.
///
/// A scalar, a string, bytes, or a type that implements `Serialize` calls its helper or method. A built-in container
/// is written out here instead of through `serialize_list` and its friends: those helpers require their element or
/// part types to implement `Serialize`, and the compiler does not provide the primitive impls yet (SER12). Writing
/// the shape directly keeps the derive usable in this phase, and it produces the same sequence of serializer calls.
fn write_value(t: &Type, value: &str, indent: &str) -> String {
    // `List<u8>` is the bytes shape, not a sequence (SER2), so it goes through `serialize_bytes`.
    let shape = if is_bytes(t) { None } else { container(t) };
    match shape {
        Some(Container::List) => {
            let elem = &path_args(t)[0];
            let mut out = format!("{indent}s.begin_seq({value}.len())?\n");
            out.push_str(&format!("{indent}for __item in {value} {{\n"));
            out.push_str(&write_value(elem, "__item", &format!("{indent}    ")));
            out.push_str(&format!("{indent}}}\n"));
            out.push_str(&format!("{indent}s.end_seq()?\n"));
            out
        }
        Some(Container::Map) => {
            let value_ty = &path_args(t)[1];
            let mut out = format!("{indent}s.begin_map({value}.len())?\n");
            out.push_str(&format!("{indent}for (__key, __value) in {value} {{\n"));
            out.push_str(&format!("{indent}    s.map_key(__key.as_str())?\n"));
            out.push_str(&write_value(value_ty, "__value", &format!("{indent}    ")));
            out.push_str(&format!("{indent}}}\n"));
            out.push_str(&format!("{indent}s.end_map()?\n"));
            out
        }
        Some(Container::Option) => {
            let inner = &path_args(t)[0];
            let mut out = format!("{indent}match {value} {{\n");
            out.push_str(&format!("{indent}    Option.Some(__inner) => {{\n"));
            out.push_str(&format!("{indent}        s.begin_variant(\"Option\", \"Some\", 0, 1)?\n"));
            out.push_str(&write_value(inner, "__inner", &format!("{indent}        ")));
            out.push_str(&format!("{indent}        s.end_variant(1)?\n"));
            out.push_str(&format!("{indent}    }}\n"));
            out.push_str(&format!("{indent}    Option.None => {{\n"));
            out.push_str(&format!("{indent}        s.begin_variant(\"Option\", \"None\", 1, 0)?\n"));
            out.push_str(&format!("{indent}        s.end_variant(0)?\n"));
            out.push_str(&format!("{indent}    }}\n"));
            out.push_str(&format!("{indent}}}\n"));
            out
        }
        Some(Container::Result) => {
            let args = path_args(t);
            let mut out = format!("{indent}match {value} {{\n");
            out.push_str(&format!("{indent}    Result.Ok(__inner) => {{\n"));
            out.push_str(&format!("{indent}        s.begin_variant(\"Result\", \"Ok\", 0, 1)?\n"));
            out.push_str(&write_value(&args[0], "__inner", &format!("{indent}        ")));
            out.push_str(&format!("{indent}        s.end_variant(1)?\n"));
            out.push_str(&format!("{indent}    }}\n"));
            out.push_str(&format!("{indent}    Result.Err(__inner) => {{\n"));
            out.push_str(&format!("{indent}        s.begin_variant(\"Result\", \"Err\", 1, 1)?\n"));
            out.push_str(&write_value(&args[1], "__inner", &format!("{indent}        ")));
            out.push_str(&format!("{indent}        s.end_variant(1)?\n"));
            out.push_str(&format!("{indent}    }}\n"));
            out.push_str(&format!("{indent}}}\n"));
            out
        }
        Some(Container::Tuple2) | Some(Container::Tuple3) | Some(Container::Tuple4) => {
            let TypeKind::Tuple(items) = &t.kind else { unreachable!() };
            let mut out = format!("{indent}s.begin_seq({})?\n", items.len());
            for (i, item) in items.iter().enumerate() {
                out.push_str(&write_value(item, &format!("{value}.{i}"), indent));
            }
            out.push_str(&format!("{indent}s.end_seq()?\n"));
            out
        }
        None => format!("{indent}{}?\n", write_call(t, value)),
    }
}

/// `match <call> { Ok(_) => {}, Err(e) => return Err(e<wrap>) }` at `indent`.
fn try_unit(call: &str, wrap: &str, indent: &str) -> String {
    format!(
        "{indent}match {call} {{\n\
         {indent}    Result.Ok(_) => {{}}\n\
         {indent}    Result.Err(e) => return Result.Err(e{wrap}),\n\
         {indent}}}\n"
    )
}

/// `let <target> = match <call> { Ok(value) => value, Err(e) => return Err(e<wrap>) }` at `indent`.
fn try_value(call: &str, target: &str, wrap: &str, indent: &str) -> String {
    format!(
        "{indent}let {target} = match {call} {{\n\
         {indent}    Result.Ok(value) => value,\n\
         {indent}    Result.Err(e) => return Result.Err(e{wrap}),\n\
         {indent}}}\n"
    )
}

/// The statements that read a value of type `t` from `d` into a new local `target` at `indent`. An error is
/// returned with `wrap` attached, so a field, an element, or a payload value reaches the caller with its path.
fn read_value(t: &Type, target: &str, wrap: &str, indent: &str) -> String {
    // `List<u8>` is the bytes shape, not a sequence (SER2), so it goes through `deserialize_bytes`.
    let shape = if is_bytes(t) { None } else { container(t) };
    match shape {
        Some(Container::List) => {
            let elem = &path_args(t)[0];
            let ty = type_text(t);
            let mut out = try_unit("d.begin_seq()", wrap, indent);
            out.push_str(&format!("{indent}let mut __items: {ty} = {ty}.new()\n"));
            out.push_str(&format!("{indent}let mut __index: usize = 0\n"));
            out.push_str(&format!("{indent}loop {{\n"));
            let inner = format!("{indent}    ");
            out.push_str(&try_value("d.has_next_seq_element()", "__more", wrap, &inner));
            out.push_str(&format!("{inner}if !__more {{\n{inner}    break\n{inner}}}\n"));
            let elem_wrap = format!(".index(__index){wrap}");
            out.push_str(&read_value(elem, "__item", &elem_wrap, &inner));
            out.push_str(&format!("{inner}__items.push(__item)\n"));
            out.push_str(&format!("{inner}__index = __index + 1\n"));
            out.push_str(&format!("{indent}}}\n"));
            out.push_str(&try_unit("d.end_seq()", wrap, indent));
            out.push_str(&format!("{indent}let {target}: {ty} = __items\n"));
            out
        }
        Some(Container::Map) => {
            let value_ty = &path_args(t)[1];
            let ty = type_text(t);
            let mut out = try_unit("d.begin_map()", wrap, indent);
            out.push_str(&format!("{indent}let mut __items: {ty} = {ty}.new()\n"));
            out.push_str(&format!("{indent}loop {{\n"));
            let inner = format!("{indent}    ");
            out.push_str(&try_value("d.has_next_map_entry()", "__more", wrap, &inner));
            out.push_str(&format!("{inner}if !__more {{\n{inner}    break\n{inner}}}\n"));
            out.push_str(&try_value("d.map_key()", "__key", wrap, &inner));
            // The key's text is needed only on an error path, but a borrow of `__key` in that arm is treated
            // as live where the key is moved into the map, so the path holds its own copy.
            out.push_str(&format!("{inner}let __key_path = __key.clone()\n"));
            let value_wrap = format!(".key(__key_path.as_str()){wrap}");
            out.push_str(&read_value(value_ty, "__item", &value_wrap, &inner));
            out.push_str(&format!("{inner}__items.insert(__key, __item)\n"));
            out.push_str(&format!("{indent}}}\n"));
            out.push_str(&try_unit("d.end_map()", wrap, indent));
            out.push_str(&format!("{indent}let {target}: {ty} = __items\n"));
            out
        }
        Some(Container::Option) => {
            let inner = &path_args(t)[0];
            let ty = type_text(t);
            let mut out = try_unit("d.begin_enum(\"Option\")", wrap, indent);
            let arm = format!("{indent}        ");
            out.push_str(&format!("{indent}let {target}: {ty} = if d.is_positional() {{\n"));
            out.push_str(&try_value("d.variant_index()", "__idx", wrap, &format!("{indent}    ")));
            out.push_str(&format!("{indent}    if __idx == 0 {{\n"));
            out.push_str(&try_unit("d.begin_variant_payload(1)", wrap, &arm));
            out.push_str(&try_unit("d.variant_payload_field(0)", wrap, &arm));
            out.push_str(&read_value(inner, "__inner", &format!(".variant(\"Some\"){wrap}"), &arm));
            out.push_str(&try_unit("d.end_variant_payload(1)", wrap, &arm));
            out.push_str(&format!("{arm}Option.Some(__inner)\n"));
            out.push_str(&format!("{indent}    }} else if __idx == 1 {{\n"));
            out.push_str(&try_unit("d.begin_variant_payload(0)", wrap, &arm));
            out.push_str(&try_unit("d.end_variant_payload(0)", wrap, &arm));
            out.push_str(&format!("{arm}Option.None\n"));
            out.push_str(&format!("{indent}    }} else {{\n"));
            out.push_str(&format!(
                "{arm}let failure = unknown_variant(\"Option\", format(\"{{}}\", __idx).as_str())\n"
            ));
            out.push_str(&format!("{arm}return Result.Err(failure{wrap})\n"));
            out.push_str(&format!("{indent}    }}\n"));
            out.push_str(&format!("{indent}}} else {{\n"));
            out.push_str(&try_value("d.variant_name()", "__variant", wrap, &format!("{indent}    ")));
            out.push_str(&format!("{indent}    if __variant.as_str() == \"Some\" {{\n"));
            out.push_str(&try_unit("d.begin_variant_payload(1)", wrap, &arm));
            out.push_str(&try_unit("d.variant_payload_field(0)", wrap, &arm));
            out.push_str(&read_value(inner, "__inner", &format!(".variant(\"Some\"){wrap}"), &arm));
            out.push_str(&try_unit("d.end_variant_payload(1)", wrap, &arm));
            out.push_str(&format!("{arm}Option.Some(__inner)\n"));
            out.push_str(&format!("{indent}    }} else if __variant.as_str() == \"None\" {{\n"));
            out.push_str(&try_unit("d.begin_variant_payload(0)", wrap, &arm));
            out.push_str(&try_unit("d.end_variant_payload(0)", wrap, &arm));
            out.push_str(&format!("{arm}Option.None\n"));
            out.push_str(&format!("{indent}    }} else {{\n"));
            out.push_str(&format!("{arm}let failure = unknown_variant(\"Option\", __variant.as_str())\n"));
            out.push_str(&format!("{arm}return Result.Err(failure.variant(__variant.as_str()){wrap})\n"));
            out.push_str(&format!("{indent}    }}\n"));
            out.push_str(&format!("{indent}}}\n"));
            out
        }
        Some(Container::Result) => {
            let args = path_args(t);
            let ty = type_text(t);
            let mut out = try_unit("d.begin_enum(\"Result\")", wrap, indent);
            let arm = format!("{indent}        ");
            out.push_str(&format!("{indent}let {target}: {ty} = if d.is_positional() {{\n"));
            out.push_str(&try_value("d.variant_index()", "__idx", wrap, &format!("{indent}    ")));
            out.push_str(&format!("{indent}    if __idx == 0 {{\n"));
            out.push_str(&try_unit("d.begin_variant_payload(1)", wrap, &arm));
            out.push_str(&try_unit("d.variant_payload_field(0)", wrap, &arm));
            out.push_str(&read_value(&args[0], "__inner", &format!(".variant(\"Ok\"){wrap}"), &arm));
            out.push_str(&try_unit("d.end_variant_payload(1)", wrap, &arm));
            out.push_str(&format!("{arm}Result.Ok(__inner)\n"));
            out.push_str(&format!("{indent}    }} else if __idx == 1 {{\n"));
            out.push_str(&try_unit("d.begin_variant_payload(1)", wrap, &arm));
            out.push_str(&try_unit("d.variant_payload_field(0)", wrap, &arm));
            out.push_str(&read_value(&args[1], "__inner", &format!(".variant(\"Err\"){wrap}"), &arm));
            out.push_str(&try_unit("d.end_variant_payload(1)", wrap, &arm));
            out.push_str(&format!("{arm}Result.Err(__inner)\n"));
            out.push_str(&format!("{indent}    }} else {{\n"));
            out.push_str(&format!(
                "{arm}let failure = unknown_variant(\"Result\", format(\"{{}}\", __idx).as_str())\n"
            ));
            out.push_str(&format!("{arm}return Result.Err(failure{wrap})\n"));
            out.push_str(&format!("{indent}    }}\n"));
            out.push_str(&format!("{indent}}} else {{\n"));
            out.push_str(&try_value("d.variant_name()", "__variant", wrap, &format!("{indent}    ")));
            out.push_str(&format!("{indent}    if __variant.as_str() == \"Ok\" {{\n"));
            out.push_str(&try_unit("d.begin_variant_payload(1)", wrap, &arm));
            out.push_str(&try_unit("d.variant_payload_field(0)", wrap, &arm));
            out.push_str(&read_value(&args[0], "__inner", &format!(".variant(\"Ok\"){wrap}"), &arm));
            out.push_str(&try_unit("d.end_variant_payload(1)", wrap, &arm));
            out.push_str(&format!("{arm}Result.Ok(__inner)\n"));
            out.push_str(&format!("{indent}    }} else if __variant.as_str() == \"Err\" {{\n"));
            out.push_str(&try_unit("d.begin_variant_payload(1)", wrap, &arm));
            out.push_str(&try_unit("d.variant_payload_field(0)", wrap, &arm));
            out.push_str(&read_value(&args[1], "__inner", &format!(".variant(\"Err\"){wrap}"), &arm));
            out.push_str(&try_unit("d.end_variant_payload(1)", wrap, &arm));
            out.push_str(&format!("{arm}Result.Err(__inner)\n"));
            out.push_str(&format!("{indent}    }} else {{\n"));
            out.push_str(&format!("{arm}let failure = unknown_variant(\"Result\", __variant.as_str())\n"));
            out.push_str(&format!("{arm}return Result.Err(failure.variant(__variant.as_str()){wrap})\n"));
            out.push_str(&format!("{indent}    }}\n"));
            out.push_str(&format!("{indent}}}\n"));
            out
        }
        Some(Container::Tuple2) | Some(Container::Tuple3) | Some(Container::Tuple4) => {
            let TypeKind::Tuple(items) = &t.kind else { unreachable!() };
            let ty = type_text(t);
            let mut out = try_unit("d.begin_seq()", wrap, indent);
            for (i, item) in items.iter().enumerate() {
                // A fixed-arity sequence still places a separator between its values: consume it before each
                // part after the first (the list loop consumes it through `has_next_seq_element`).
                if i > 0 {
                    out.push_str(&format!(
                        "{indent}let _ = match d.has_next_seq_element() {{\n\
                         {indent}    Result.Ok(value) => value,\n\
                         {indent}    Result.Err(e) => return Result.Err(e{wrap}),\n\
                         {indent}}}\n"
                    ));
                }
                out.push_str(&read_value(item, &format!("__p{i}"), &format!(".index({i}){wrap}"), indent));
            }
            out.push_str(&try_unit("d.end_seq()", wrap, indent));
            let parts: Vec<String> = (0..items.len()).map(|i| format!("__p{i}")).collect();
            out.push_str(&format!("{indent}let {target}: {ty} = ({})\n", parts.join(", ")));
            out
        }
        None => {
            let ty = type_text(t);
            let call = read_call(t);
            format!(
                "{indent}let {target}: {ty} = match {call} {{\n\
                 {indent}    Result.Ok(value) => value,\n\
                 {indent}    Result.Err(e) => return Result.Err(e{wrap}),\n\
                 {indent}}}\n"
            )
        }
    }
}

fn map_value_type(ty: &Type) -> Option<&Type> {
    if let TypeKind::Path(segs) = &ty.kind
        && segs.len() == 1
        && segs[0].name.name == "Map"
        && segs[0].args.len() >= 2
    {
        return Some(&segs[0].args[1]);
    }
    None
}

fn default_expr(
    ty: &Type,
    field_default: &Option<Option<String>>,
    container_has_default: bool,
    field_name: &str,
) -> Option<String> {
    match field_default {
        Some(Some(path)) => Some(format!("{path}()")),
        Some(None) => Some(format!("{}.default()", type_text(ty))),
        None if container_has_default => Some(format!("__default_val.{field_name}")),
        None => None,
    }
}

fn skipped_default_expr(
    ty: &Type,
    field_default: &Option<Option<String>>,
    container_has_default: bool,
    field_name: &str,
) -> String {
    default_expr(ty, field_default, container_has_default, field_name)
        .unwrap_or_else(|| format!("{}.default()", type_text(ty)))
}

fn escape_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
fn serialize_struct_impl(s: &StructDecl) -> String {
    let cattrs = ContainerAttrs::default();
    let fattrs = vec![FieldAttrs::default(); s.fields.len()];
    serialize_struct_impl_with(s, &cattrs, &fattrs)
}

fn serialize_struct_impl_with(s: &StructDecl, cattrs: &ContainerAttrs, fattrs: &[FieldAttrs]) -> String {
    let name = &s.name.name;
    let header = head_with_bound(name, &s.generics, "Serialize", cattrs.bound_ser.as_deref());
    if let Some(ref into_ty) = cattrs.into {
        let body = format!("        let __converted = {into_ty}.from(self)\n        __converted.serialize(mut s)\n");
        return format!(
            "{header} {{\n    fn serialize<__S: Serializer>(self, mut s: __S): Result<(), DeError> {{\n{body}    }}\n}}\n"
        );
    }
    if cattrs.transparent.is_some()
        && let Some((f, fa)) = s.fields.iter().zip(fattrs.iter()).find(|(_, fa)| !(fa.skip_ser && fa.skip_de))
    {
        let field = &f.name.name;
        let val_expr = match &fa.getter {
            Some(g) => format!("{g}(self)"),
            None => format!("self.{field}"),
        };
        let body = if let Some(ref sw) = fa.serialize_with {
            format!("        {sw}({val_expr}, mut s)\n")
        } else {
            let mut b = write_value(&f.ty, &val_expr, "        ");
            b.push_str("        Result.Ok(())\n");
            b
        };
        return format!(
            "{header} {{\n    fn serialize<__S: Serializer>(self, mut s: __S): Result<(), DeError> {{\n{body}    }}\n}}\n"
        );
    }
    let ser_struct_name = escape_str(cattrs.rename_ser.as_deref().unwrap_or(name));
    let has_dynamic_len = fattrs.iter().any(|fa| !fa.skip_ser && (fa.skip_ser_if.is_some() || fa.flatten.is_some()));
    let mut body = String::new();
    if has_dynamic_len {
        let fixed_count =
            fattrs.iter().filter(|fa| !fa.skip_ser && fa.skip_ser_if.is_none() && fa.flatten.is_none()).count();
        body.push_str(&format!("        let mut __len: usize = {fixed_count}\n"));
        for (f, fa) in s.fields.iter().zip(fattrs.iter()) {
            if fa.skip_ser {
                continue;
            }
            let field = &f.name.name;
            if let Some(ref pred) = fa.skip_ser_if {
                body.push_str(&format!(
                    "        if !{pred}(self.{field}) {{\n            __len = __len + 1\n        }}\n"
                ));
            } else if fa.flatten.is_some() && map_value_type(&f.ty).is_some() {
                body.push_str(&format!("        __len = __len + self.{field}.len()\n"));
            }
        }
        body.push_str(&format!("        s.begin_struct(\"{ser_struct_name}\", __len)?\n"));
    } else {
        let count = fattrs.iter().filter(|fa| !fa.skip_ser).count();
        body.push_str(&format!("        s.begin_struct(\"{ser_struct_name}\", {count})?\n"));
    }
    for (f, fa) in s.fields.iter().zip(fattrs.iter()) {
        if fa.skip_ser {
            continue;
        }
        let field = &f.name.name;
        if fa.flatten.is_some()
            && let Some(v_ty) = map_value_type(&f.ty)
        {
            body.push_str(&format!("        for (__fk, __fv) in self.{field} {{\n"));
            body.push_str("            s.struct_field(__fk.as_str())?\n");
            body.push_str(&write_value(v_ty, "__fv", "            "));
            body.push_str("        }\n");
            continue;
        }
        let ser_name = escape_str(&field_ser_name(f, fa, cattrs.rename_all));
        let val_expr = match &fa.getter {
            Some(g) => format!("{g}(self)"),
            None => format!("self.{field}"),
        };
        let indent = if fa.skip_ser_if.is_some() { "            " } else { "        " };
        if let Some(ref pred) = fa.skip_ser_if {
            body.push_str(&format!("        if !{pred}(self.{field}) {{\n"));
        }
        body.push_str(&format!("{indent}s.struct_field(\"{ser_name}\")?\n"));
        if let Some(ref sw) = fa.serialize_with {
            body.push_str(&format!("{indent}{sw}({val_expr}, mut s)?\n"));
        } else {
            body.push_str(&write_value(&f.ty, &val_expr, indent));
        }
        if fa.skip_ser_if.is_some() {
            body.push_str("        }\n");
        }
    }
    body.push_str("        s.end_struct()\n");
    format!(
        "{header} {{\n    fn serialize<__S: Serializer>(self, mut s: __S): Result<(), DeError> {{\n{body}    }}\n}}\n"
    )
}

#[cfg(test)]
fn serialize_enum_impl(e: &EnumDecl) -> String {
    let cattrs = ContainerAttrs::default();
    let vattrs = vec![VariantAttrs::default(); e.variants.len()];
    serialize_enum_impl_with(e, &cattrs, &vattrs)
}

fn serialize_enum_impl_with(e: &EnumDecl, cattrs: &ContainerAttrs, vattrs: &[VariantAttrs]) -> String {
    let name = &e.name.name;
    let header = head_with_bound(name, &e.generics, "Serialize", cattrs.bound_ser.as_deref());
    if let Some(ref into_ty) = cattrs.into {
        let body = format!("        let __converted = {into_ty}.from(self)\n        __converted.serialize(mut s)\n");
        return format!(
            "{header} {{\n    fn serialize<__S: Serializer>(self, mut s: __S): Result<(), DeError> {{\n{body}    }}\n}}\n"
        );
    }
    let ser_enum_name = escape_str(cattrs.rename_ser.as_deref().unwrap_or(name));
    let mut arms = String::new();
    for (index, (v, va)) in e.variants.iter().zip(vattrs.iter()).enumerate() {
        let variant = &v.name.name;
        let var_ser_name = escape_str(&variant_ser_name(v, va, cattrs.rename_all));
        let (pattern, types) = match &v.kind {
            VariantKind::Unit => (format!("{name}.{variant}"), Vec::new()),
            VariantKind::Tuple(types) => {
                let binds: Vec<String> = (0..types.len()).map(|i| format!("__a{i}")).collect();
                (format!("{name}.{variant}({})", binds.join(", ")), types.clone())
            }
            VariantKind::Struct(fields) => {
                let binds: Vec<String> =
                    fields.iter().enumerate().map(|(i, f)| format!("{}: __a{i}", f.name.name)).collect();
                let types: Vec<Type> = fields.iter().map(|f| f.ty.clone()).collect();
                (format!("{name}.{variant} {{ {} }}", binds.join(", ")), types)
            }
        };
        if va.skip_ser {
            arms.push_str(&format!(
                "            {pattern} => Result.Err(DeError.new(\"cannot serialize skipped variant '{variant}'\")),\n"
            ));
            continue;
        }
        if cattrs.variant_identifier || cattrs.field_identifier {
            if va.other.is_some() && matches!(&v.kind, VariantKind::Tuple(ts) if ts.len() == 1) {
                arms.push_str(&format!("            {pattern} => s.serialize_str(__a0.as_str()),\n"));
            } else {
                arms.push_str(&format!("            {pattern} => s.serialize_str(\"{var_ser_name}\"),\n"));
            }
            continue;
        }
        if let Some(ref sw) = va.serialize_with {
            let arg = if types.is_empty() { "()" } else { "__a0" };
            arms.push_str(&format!("            {pattern} => {sw}({arg}, mut s),\n"));
            continue;
        }
        let field_rule = va.rename_all.or(cattrs.rename_all_fields);
        if let Some((ref tag_name, _)) = cattrs.tag {
            let tag_esc = escape_str(tag_name);
            if let Some((ref content_name, _)) = cattrs.content {
                // Adjacently tagged
                let content_esc = escape_str(content_name);
                let mut arm = format!("            {pattern} => {{\n");
                match &v.kind {
                    VariantKind::Unit => {
                        arm.push_str(&format!("                s.begin_struct(\"{ser_enum_name}\", 1)?\n"));
                        arm.push_str(&format!("                s.struct_field(\"{tag_esc}\")?\n"));
                        arm.push_str(&format!("                s.serialize_str(\"{var_ser_name}\")?\n"));
                        arm.push_str("                s.end_struct()\n");
                    }
                    VariantKind::Tuple(ts) if ts.len() == 1 => {
                        arm.push_str(&format!("                s.begin_struct(\"{ser_enum_name}\", 2)?\n"));
                        arm.push_str(&format!("                s.struct_field(\"{tag_esc}\")?\n"));
                        arm.push_str(&format!("                s.serialize_str(\"{var_ser_name}\")?\n"));
                        arm.push_str(&format!("                s.struct_field(\"{content_esc}\")?\n"));
                        arm.push_str(&write_value(&ts[0], "__a0", "                "));
                        arm.push_str("                s.end_struct()\n");
                    }
                    VariantKind::Tuple(ts) => {
                        arm.push_str(&format!("                s.begin_struct(\"{ser_enum_name}\", 2)?\n"));
                        arm.push_str(&format!("                s.struct_field(\"{tag_esc}\")?\n"));
                        arm.push_str(&format!("                s.serialize_str(\"{var_ser_name}\")?\n"));
                        arm.push_str(&format!("                s.struct_field(\"{content_esc}\")?\n"));
                        arm.push_str(&format!("                s.begin_seq({})?\n", ts.len()));
                        for (i, ty) in ts.iter().enumerate() {
                            arm.push_str(&write_value(ty, &format!("__a{i}"), "                "));
                        }
                        arm.push_str("                s.end_seq()?\n");
                        arm.push_str("                s.end_struct()\n");
                    }
                    VariantKind::Struct(fields) => {
                        let mut dummy = Diagnostics::default();
                        let vfa: Vec<FieldAttrs> =
                            fields.iter().map(|f| parse_field_attrs(&f.annotations, &mut dummy)).collect();
                        let active = vfa.iter().filter(|fa| !fa.skip_ser).count();
                        arm.push_str(&format!("                s.begin_struct(\"{ser_enum_name}\", 2)?\n"));
                        arm.push_str(&format!("                s.struct_field(\"{tag_esc}\")?\n"));
                        arm.push_str(&format!("                s.serialize_str(\"{var_ser_name}\")?\n"));
                        arm.push_str(&format!("                s.struct_field(\"{content_esc}\")?\n"));
                        arm.push_str(&format!("                s.begin_struct(\"{var_ser_name}\", {active})?\n"));
                        for (i, (f, fa)) in fields.iter().zip(vfa.iter()).enumerate() {
                            if fa.skip_ser {
                                continue;
                            }
                            let fnm = escape_str(&field_ser_name(f, fa, field_rule));
                            arm.push_str(&format!("                s.struct_field(\"{fnm}\")?\n"));
                            arm.push_str(&write_value(&f.ty, &format!("__a{i}"), "                "));
                        }
                        arm.push_str("                s.end_struct()?\n");
                        arm.push_str("                s.end_struct()\n");
                    }
                }
                arm.push_str("            }\n");
                arms.push_str(&arm);
                continue;
            }
            // Internally tagged
            let mut arm = format!("            {pattern} => {{\n");
            match &v.kind {
                VariantKind::Unit => {
                    arm.push_str(&format!("                s.begin_struct(\"{ser_enum_name}\", 1)?\n"));
                    arm.push_str(&format!("                s.struct_field(\"{tag_esc}\")?\n"));
                    arm.push_str(&format!("                s.serialize_str(\"{var_ser_name}\")?\n"));
                    arm.push_str("                s.end_struct()\n");
                }
                VariantKind::Struct(fields) => {
                    let mut dummy = Diagnostics::default();
                    let vfa: Vec<FieldAttrs> =
                        fields.iter().map(|f| parse_field_attrs(&f.annotations, &mut dummy)).collect();
                    let active = vfa.iter().filter(|fa| !fa.skip_ser).count();
                    arm.push_str(&format!("                s.begin_struct(\"{ser_enum_name}\", {})?\n", active + 1));
                    arm.push_str(&format!("                s.struct_field(\"{tag_esc}\")?\n"));
                    arm.push_str(&format!("                s.serialize_str(\"{var_ser_name}\")?\n"));
                    for (i, (f, fa)) in fields.iter().zip(vfa.iter()).enumerate() {
                        if fa.skip_ser {
                            continue;
                        }
                        let fnm = escape_str(&field_ser_name(f, fa, field_rule));
                        arm.push_str(&format!("                s.struct_field(\"{fnm}\")?\n"));
                        arm.push_str(&write_value(&f.ty, &format!("__a{i}"), "                "));
                    }
                    arm.push_str("                s.end_struct()\n");
                }
                VariantKind::Tuple(ts) => {
                    arm.push_str(&format!("                s.begin_struct(\"{ser_enum_name}\", {})?\n", ts.len() + 1));
                    arm.push_str(&format!("                s.struct_field(\"{tag_esc}\")?\n"));
                    arm.push_str(&format!("                s.serialize_str(\"{var_ser_name}\")?\n"));
                    for (i, ty) in ts.iter().enumerate() {
                        arm.push_str(&format!("                s.struct_field(\"_{i}\")?\n"));
                        arm.push_str(&write_value(ty, &format!("__a{i}"), "                "));
                    }
                    arm.push_str("                s.end_struct()\n");
                }
            }
            arm.push_str("            }\n");
            arms.push_str(&arm);
            continue;
        }
        if cattrs.untagged.is_some() || va.untagged.is_some() {
            let mut arm = format!("            {pattern} => {{\n");
            match &v.kind {
                VariantKind::Unit => {
                    arm.push_str("                s.serialize_unit()\n");
                }
                VariantKind::Tuple(ts) if ts.len() == 1 => {
                    arm.push_str(&write_value(&ts[0], "__a0", "                "));
                    arm.push_str("                Result.Ok(())\n");
                }
                VariantKind::Tuple(ts) => {
                    arm.push_str(&format!("                s.begin_seq({})?\n", ts.len()));
                    for (i, ty) in ts.iter().enumerate() {
                        arm.push_str(&write_value(ty, &format!("__a{i}"), "                "));
                    }
                    arm.push_str("                s.end_seq()\n");
                }
                VariantKind::Struct(fields) => {
                    let mut dummy = Diagnostics::default();
                    let vfa: Vec<FieldAttrs> =
                        fields.iter().map(|f| parse_field_attrs(&f.annotations, &mut dummy)).collect();
                    let active = vfa.iter().filter(|fa| !fa.skip_ser).count();
                    arm.push_str(&format!("                s.begin_struct(\"{var_ser_name}\", {active})?\n"));
                    for (i, (f, fa)) in fields.iter().zip(vfa.iter()).enumerate() {
                        if fa.skip_ser {
                            continue;
                        }
                        let fnm = escape_str(&field_ser_name(f, fa, field_rule));
                        arm.push_str(&format!("                s.struct_field(\"{fnm}\")?\n"));
                        arm.push_str(&write_value(&f.ty, &format!("__a{i}"), "                "));
                    }
                    arm.push_str("                s.end_struct()\n");
                }
            }
            arm.push_str("            }\n");
            arms.push_str(&arm);
            continue;
        }
        // Default: externally tagged (SER8)
        let arity = types.len();
        let mut arm = format!(
            "            {pattern} => {{\n                s.begin_variant(\"{ser_enum_name}\", \"{var_ser_name}\", {index}, {arity})?\n"
        );
        for (i, ty) in types.iter().enumerate() {
            arm.push_str(&write_value(ty, &format!("__a{i}"), "                "));
        }
        arm.push_str(&format!("                s.end_variant({arity})\n            }}\n"));
        arms.push_str(&arm);
    }
    let body = if e.variants.is_empty() {
        // An empty enum has no value to write; the `else` arm keeps the match well-formed.
        "        match self {\n            else => {}\n        }\n        Result.Ok(())\n".to_string()
    } else {
        format!("        match self {{\n{arms}        }}\n")
    };
    format!(
        "{header} {{\n    fn serialize<__S: Serializer>(self, mut s: __S): Result<(), DeError> {{\n{body}    }}\n}}\n"
    )
}

// ----- Deserialize ---------------------------------------------------------------------------------------------

#[cfg(test)]
fn deserialize_struct_impl(s: &StructDecl) -> String {
    let cattrs = ContainerAttrs::default();
    let fattrs = vec![FieldAttrs::default(); s.fields.len()];
    deserialize_struct_impl_with(s, &cattrs, &fattrs)
}

fn deserialize_struct_impl_with(s: &StructDecl, cattrs: &ContainerAttrs, fattrs: &[FieldAttrs]) -> String {
    let name = &s.name.name;
    let header = head_with_bound(name, &s.generics, "Deserialize", cattrs.bound_de.as_deref());
    if let Some(ref from_ty) = cattrs.from {
        let body = format!("        let __raw = {from_ty}.deserialize(mut d)?\n        Result.Ok(Self.from(__raw))\n");
        return format!(
            "{header} {{\n    fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {{\n{body}    }}\n}}\n"
        );
    }
    if let Some(ref try_from_ty) = cattrs.try_from {
        let body = format!(
            "        let __raw = {try_from_ty}.deserialize(mut d)?\n\
             \x20       match Self.try_from(__raw) {{\n\
             \x20           Result.Ok(__v) => Result.Ok(__v),\n\
             \x20           Result.Err(__e) => Result.Err(DeError.new(format(\"{{}}\", __e))),\n\
             \x20       }}\n"
        );
        return format!(
            "{header} {{\n    fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {{\n{body}    }}\n}}\n"
        );
    }
    if cattrs.transparent.is_some()
        && let Some((idx, (f, fa))) =
            s.fields.iter().zip(fattrs.iter()).enumerate().find(|(_, (_, fa))| !(fa.skip_ser && fa.skip_de))
    {
        let mut body = String::new();
        if let Some(ref dw) = fa.deserialize_with {
            body.push_str(&format!("        let __v{idx} = {dw}(mut d)?\n"));
        } else {
            body.push_str(&read_value(&f.ty, &format!("__v{idx}"), "", "        "));
        }
        for (i, (of, ofa)) in s.fields.iter().zip(fattrs.iter()).enumerate() {
            if i == idx {
                continue;
            }
            let def = skipped_default_expr(&of.ty, &ofa.default, false, &of.name.name);
            body.push_str(&format!("        let __v{i} = {def}\n"));
        }
        let init: Vec<String> = s.fields.iter().enumerate().map(|(i, f)| format!("{}: __v{i}", f.name.name)).collect();
        body.push_str(&format!("        Result.Ok({name} {{ {} }})\n", init.join(", ")));
        return format!(
            "{header} {{\n    fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {{\n{body}    }}\n}}\n"
        );
    }
    let de_struct_name = escape_str(cattrs.rename_de.as_deref().unwrap_or(name));
    let mut body = format!("        d.begin_struct(\"{de_struct_name}\")?\n");
    body.push_str("        if d.is_positional() {\n");
    for (i, (f, fa)) in s.fields.iter().zip(fattrs.iter()).enumerate() {
        let field = &f.name.name;
        if fa.skip_de {
            let def = skipped_default_expr(&f.ty, &fa.default, false, field);
            body.push_str(&format!("            let __v{i} = {def}\n"));
            continue;
        }
        let de_name = escape_str(&field_de_name(f, fa, cattrs.rename_all));
        if let Some(ref dw) = fa.deserialize_with {
            body.push_str(&format!(
                "            let __v{i} = match {dw}(mut d) {{\n\
                 \x20               Result.Ok(value) => value,\n\
                 \x20               Result.Err(e) => return Result.Err(e.field(\"{de_name}\")),\n\
                 \x20           }}\n"
            ));
        } else if matches!(container(&f.ty), Some(Container::Option)) {
            let ty = type_text(&f.ty);
            body.push_str(&format!("            let __v{i}: {ty} = if d.has_next_field()? {{\n"));
            body.push_str(&read_value(&f.ty, "__opt", &format!(".field(\"{de_name}\")"), "                "));
            body.push_str("                __opt\n");
            body.push_str("            } else {\n");
            body.push_str("                Option.None\n");
            body.push_str("            }\n");
        } else {
            body.push_str(&read_value(&f.ty, &format!("__v{i}"), &format!(".field(\"{de_name}\")"), "            "));
        }
    }
    body.push_str("            d.end_struct()?\n");
    let pos_init: Vec<String> = s.fields.iter().enumerate().map(|(i, f)| format!("{}: __v{i}", f.name.name)).collect();
    body.push_str(&format!("            return Result.Ok({name} {{ {} }})\n", pos_init.join(", ")));
    body.push_str("        }\n");

    let flatten_map_idx = s
        .fields
        .iter()
        .zip(fattrs.iter())
        .enumerate()
        .find(|(_, (f, fa))| !fa.skip_de && fa.flatten.is_some() && map_value_type(&f.ty).is_some())
        .map(|(i, _)| i);

    for (i, (f, fa)) in s.fields.iter().zip(fattrs.iter()).enumerate() {
        if fa.skip_de {
            continue;
        }
        if Some(i) == flatten_map_idx {
            body.push_str(&format!("        let mut __f{i}: {} = Map.new()\n", type_text(&f.ty)));
        } else {
            body.push_str(&format!("        let mut __f{i}: Option<{}> = Option.None\n", type_text(&f.ty)));
        }
    }
    body.push_str("        loop {\n");
    body.push_str("            let __more = d.has_next_field()?\n");
    body.push_str("            if !__more {\n");
    body.push_str("                break\n");
    body.push_str("            }\n");
    body.push_str("            let __name = d.field_name()?\n");
    let named_fields: Vec<(usize, &FieldDecl, &FieldAttrs)> = s
        .fields
        .iter()
        .zip(fattrs.iter())
        .enumerate()
        .filter(|(i, (_, fa))| !fa.skip_de && Some(*i) != flatten_map_idx)
        .map(|(i, (f, fa))| (i, f, fa))
        .collect();
    if named_fields.is_empty() {
        if let Some(fi) = flatten_map_idx {
            let v_ty = map_value_type(&s.fields[fi].ty).unwrap();
            body.push_str("            let __fname_path = __name.clone()\n");
            body.push_str(&read_value(v_ty, "__fval", ".field(__fname_path.as_str())", "            "));
            body.push_str(&format!("            __f{fi}.insert(__name.clone(), __fval)\n"));
        } else {
            body.push_str("            let failure = unknown_field(__name.as_str())\n");
            body.push_str("            return Result.Err(failure.field(__name.as_str()))\n");
        }
    } else {
        for (pos, &(i, f, fa)) in named_fields.iter().enumerate() {
            let de_name = escape_str(&field_de_name(f, fa, cattrs.rename_all));
            let mut cond = format!("__name.as_str() == \"{de_name}\"");
            for (alias, _) in &fa.aliases {
                let a_esc = escape_str(alias);
                cond.push_str(&format!(" || __name.as_str() == \"{a_esc}\""));
            }
            if pos == 0 {
                body.push_str(&format!("            if {cond} {{\n"));
            } else {
                body.push_str(&format!(" else if {cond} {{\n"));
            }
            body.push_str(&format!("                if __f{i}.is_some() {{\n"));
            body.push_str(&format!("                    let failure = duplicate_field(\"{de_name}\")\n"));
            body.push_str(&format!("                    return Result.Err(failure.field(\"{de_name}\"))\n"));
            body.push_str("                }\n");
            if let Some(ref dw) = fa.deserialize_with {
                body.push_str(&format!(
                    "                let __value = match {dw}(mut d) {{\n\
                     \x20                   Result.Ok(value) => value,\n\
                     \x20                   Result.Err(e) => return Result.Err(e.field(\"{de_name}\")),\n\
                     \x20               }}\n"
                ));
            } else {
                body.push_str(&read_value(&f.ty, "__value", &format!(".field(\"{de_name}\")"), "                "));
            }
            body.push_str(&format!("                __f{i} = Option.Some(__value)\n"));
            body.push_str("            }");
        }
        body.push_str(" else {\n");
        if let Some(fi) = flatten_map_idx {
            let v_ty = map_value_type(&s.fields[fi].ty).unwrap();
            body.push_str("                let __fname_path = __name.clone()\n");
            body.push_str(&read_value(v_ty, "__fval", ".field(__fname_path.as_str())", "                "));
            body.push_str(&format!("                __f{fi}.insert(__name.clone(), __fval)\n"));
        } else {
            body.push_str("                let failure = unknown_field(__name.as_str())\n");
            body.push_str("                return Result.Err(failure.field(__name.as_str()))\n");
        }
        body.push_str("            }\n");
    }
    body.push_str("        }\n");
    body.push_str("        d.end_struct()?\n");
    let container_has_default = cattrs.default.is_some();
    if let Some(ref cdef) = cattrs.default {
        match cdef {
            Some(path) => body.push_str(&format!("        let __default_val = {path}()\n")),
            None => body.push_str("        let __default_val = Self.default()\n"),
        }
    }
    for (i, (f, fa)) in s.fields.iter().zip(fattrs.iter()).enumerate() {
        let field = &f.name.name;
        if fa.skip_de {
            let def = skipped_default_expr(&f.ty, &fa.default, container_has_default, field);
            body.push_str(&format!("        let __v{i} = {def}\n"));
            continue;
        }
        if Some(i) == flatten_map_idx {
            body.push_str(&format!("        let __v{i} = __f{i}\n"));
            continue;
        }
        let de_name = escape_str(&field_de_name(f, fa, cattrs.rename_all));
        body.push_str(&format!("        let __v{i} = match __f{i} {{\n"));
        body.push_str("            Option.Some(value) => value,\n");
        if let Some(def) = default_expr(&f.ty, &fa.default, container_has_default, field) {
            body.push_str(&format!("            Option.None => {def},\n"));
        } else {
            body.push_str("            Option.None => {\n");
            body.push_str(&format!("                let failure = missing_field(\"{de_name}\")\n"));
            body.push_str("                return Result.Err(failure)\n");
            body.push_str("            }\n");
        }
        body.push_str("        }\n");
    }
    let init: Vec<String> = s.fields.iter().enumerate().map(|(i, f)| format!("{}: __v{i}", f.name.name)).collect();
    body.push_str(&format!("        Result.Ok({name} {{ {} }})\n", init.join(", ")));
    format!(
        "{header} {{\n    fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {{\n{body}    }}\n}}\n"
    )
}

#[cfg(test)]
fn deserialize_enum_impl(e: &EnumDecl) -> String {
    let cattrs = ContainerAttrs::default();
    let vattrs = vec![VariantAttrs::default(); e.variants.len()];
    deserialize_enum_impl_with(e, &cattrs, &vattrs)
}

fn deserialize_struct_variant_fields(
    enum_name: &str,
    variant_name: &str,
    fields: &[FieldDecl],
    field_rule: Option<RenameRule>,
    indent: &str,
    already_in_struct: bool,
) -> String {
    let mut dummy = Diagnostics::default();
    let vfa: Vec<FieldAttrs> = fields.iter().map(|f| parse_field_attrs(&f.annotations, &mut dummy)).collect();
    let mut out = String::new();
    if !already_in_struct {
        out.push_str(&format!("{indent}d.begin_struct(\"{variant_name}\")?\n"));
    }
    for (i, (f, fa)) in fields.iter().zip(vfa.iter()).enumerate() {
        if fa.skip_de {
            continue;
        }
        out.push_str(&format!("{indent}let mut __f{i}: Option<{}> = Option.None\n", type_text(&f.ty)));
    }
    out.push_str(&format!("{indent}loop {{\n"));
    out.push_str(&format!("{indent}    let __more = d.has_next_field()?\n"));
    out.push_str(&format!("{indent}    if !__more {{\n{indent}        break\n{indent}    }}\n"));
    out.push_str(&format!("{indent}    let __fname = d.field_name()?\n"));
    let active: Vec<(usize, &FieldDecl, &FieldAttrs)> = fields
        .iter()
        .zip(vfa.iter())
        .enumerate()
        .filter(|(_, (_, fa))| !fa.skip_de)
        .map(|(i, (f, fa))| (i, f, fa))
        .collect();
    if active.is_empty() {
        out.push_str(&format!("{indent}    let failure = unknown_field(__fname.as_str())\n"));
        out.push_str(&format!("{indent}    return Result.Err(failure.field(__fname.as_str()))\n"));
    } else {
        for (pos, &(i, f, fa)) in active.iter().enumerate() {
            let de_name = escape_str(&field_de_name(f, fa, field_rule));
            let mut cond = format!("__fname.as_str() == \"{de_name}\"");
            for (alias, _) in &fa.aliases {
                let a_esc = escape_str(alias);
                cond.push_str(&format!(" || __fname.as_str() == \"{a_esc}\""));
            }
            if pos == 0 {
                out.push_str(&format!("{indent}    if {cond} {{\n"));
            } else {
                out.push_str(&format!(" else if {cond} {{\n"));
            }
            out.push_str(&format!("{indent}        if __f{i}.is_some() {{\n"));
            out.push_str(&format!("{indent}            let failure = duplicate_field(\"{de_name}\")\n"));
            out.push_str(&format!("{indent}            return Result.Err(failure.field(\"{de_name}\"))\n"));
            out.push_str(&format!("{indent}        }}\n"));
            out.push_str(&read_value(
                &f.ty,
                "__value",
                &format!(".field(\"{de_name}\")"),
                &format!("{indent}        "),
            ));
            out.push_str(&format!("{indent}        __f{i} = Option.Some(__value)\n"));
            out.push_str(&format!("{indent}    }}"));
        }
        out.push_str(" else {\n");
        out.push_str(&format!("{indent}        let failure = unknown_field(__fname.as_str())\n"));
        out.push_str(&format!("{indent}        return Result.Err(failure.field(__fname.as_str()))\n"));
        out.push_str(&format!("{indent}    }}\n"));
    }
    out.push_str(&format!("{indent}}}\n"));
    out.push_str(&format!("{indent}d.end_struct()?\n"));
    for (i, (f, fa)) in fields.iter().zip(vfa.iter()).enumerate() {
        let field = &f.name.name;
        if fa.skip_de {
            let def = skipped_default_expr(&f.ty, &fa.default, false, field);
            out.push_str(&format!("{indent}let __v{i} = {def}\n"));
            continue;
        }
        let de_name = escape_str(&field_de_name(f, fa, field_rule));
        out.push_str(&format!("{indent}let __v{i} = match __f{i} {{\n"));
        out.push_str(&format!("{indent}    Option.Some(value) => value,\n"));
        if let Some(def) = default_expr(&f.ty, &fa.default, false, field) {
            out.push_str(&format!("{indent}    Option.None => {def},\n"));
        } else {
            out.push_str(&format!("{indent}    Option.None => return Result.Err(missing_field(\"{de_name}\")),\n"));
        }
        out.push_str(&format!("{indent}}}\n"));
    }
    let init: Vec<String> = fields.iter().enumerate().map(|(i, f)| format!("{}: __v{i}", f.name.name)).collect();
    out.push_str(&format!("{indent}Result.Ok({enum_name}.{variant_name} {{ {} }})\n", init.join(", ")));
    out
}

fn deserialize_enum_impl_with(e: &EnumDecl, cattrs: &ContainerAttrs, vattrs: &[VariantAttrs]) -> String {
    let name = &e.name.name;
    let header = head_with_bound(name, &e.generics, "Deserialize", cattrs.bound_de.as_deref());
    if let Some(ref from_ty) = cattrs.from {
        let body = format!("        let __raw = {from_ty}.deserialize(mut d)?\n        Result.Ok(Self.from(__raw))\n");
        return format!(
            "{header} {{\n    fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {{\n{body}    }}\n}}\n"
        );
    }
    if let Some(ref try_from_ty) = cattrs.try_from {
        let body = format!(
            "        let __raw = {try_from_ty}.deserialize(mut d)?\n\
             \x20       match Self.try_from(__raw) {{\n\
             \x20           Result.Ok(__v) => Result.Ok(__v),\n\
             \x20           Result.Err(__e) => Result.Err(DeError.new(format(\"{{}}\", __e))),\n\
             \x20       }}\n"
        );
        return format!(
            "{header} {{\n    fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {{\n{body}    }}\n}}\n"
        );
    }
    let de_enum_name = escape_str(cattrs.rename_de.as_deref().unwrap_or(name));
    let other_variant = e.variants.iter().zip(vattrs.iter()).find(|(_, va)| va.other.is_some());

    // #[variant_identifier] / #[field_identifier]
    if cattrs.variant_identifier || cattrs.field_identifier {
        let mut body = String::from("        let __variant = d.deserialize_str()?\n");
        let active: Vec<(&Variant, &VariantAttrs)> =
            e.variants.iter().zip(vattrs.iter()).filter(|(_, va)| !va.skip_de && va.other.is_none()).collect();
        for (pos, &(v, va)) in active.iter().enumerate() {
            let variant = &v.name.name;
            let de_name = escape_str(&variant_de_name(v, va, cattrs.rename_all));
            let mut cond = format!("__variant.as_str() == \"{de_name}\"");
            for (alias, _) in &va.aliases {
                cond.push_str(&format!(" || __variant.as_str() == \"{}\"", escape_str(alias)));
            }
            if pos == 0 {
                body.push_str(&format!("        if {cond} {{\n            Result.Ok({name}.{variant})\n        }}"));
            } else {
                body.push_str(&format!(" else if {cond} {{\n            Result.Ok({name}.{variant})\n        }}"));
            }
        }
        let fallback = if let Some((ov, _)) = other_variant {
            let ov_name = &ov.name.name;
            match &ov.kind {
                VariantKind::Tuple(ts) if ts.len() == 1 => format!("Result.Ok({name}.{ov_name}(__variant))"),
                _ => format!("Result.Ok({name}.{ov_name})"),
            }
        } else {
            format!("Result.Err(unknown_variant(\"{de_enum_name}\", __variant.as_str()))")
        };
        if active.is_empty() {
            body.push_str(&format!("        {fallback}\n"));
        } else {
            body.push_str(&format!(" else {{\n            {fallback}\n        }}\n"));
        }
        return format!(
            "{header} {{\n    fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {{\n{body}    }}\n}}\n"
        );
    }

    // #[tag("...")] and #[tag("..."), content("...")]
    if let Some((ref tag_name, _)) = cattrs.tag {
        let tag_esc = escape_str(tag_name);
        let mut body = format!("        d.begin_struct(\"{de_enum_name}\")?\n");
        body.push_str("        if !d.has_next_field()? {\n");
        body.push_str(&format!("            return Result.Err(missing_field(\"{tag_esc}\"))\n"));
        body.push_str("        }\n");
        body.push_str("        let __tag_field = d.field_name()?\n");
        body.push_str(&format!("        if __tag_field.as_str() != \"{tag_esc}\" {{\n"));
        body.push_str(&format!("            return Result.Err(missing_field(\"{tag_esc}\"))\n"));
        body.push_str("        }\n");
        body.push_str("        let __variant = d.deserialize_str()?\n");
        let active: Vec<(&Variant, &VariantAttrs)> =
            e.variants.iter().zip(vattrs.iter()).filter(|(_, va)| !va.skip_de && va.other.is_none()).collect();
        for (pos, &(v, va)) in active.iter().enumerate() {
            let variant = &v.name.name;
            let de_name = escape_str(&variant_de_name(v, va, cattrs.rename_all));
            let mut cond = format!("__variant.as_str() == \"{de_name}\"");
            for (alias, _) in &va.aliases {
                cond.push_str(&format!(" || __variant.as_str() == \"{}\"", escape_str(alias)));
            }
            if pos == 0 {
                body.push_str(&format!("        if {cond} {{\n"));
            } else {
                body.push_str(&format!(" else if {cond} {{\n"));
            }
            let field_rule = va.rename_all.or(cattrs.rename_all_fields);
            if let Some((ref content_name, _)) = cattrs.content {
                let content_esc = escape_str(content_name);
                match &v.kind {
                    VariantKind::Unit => {
                        body.push_str("            d.end_struct()?\n");
                        body.push_str(&format!("            Result.Ok({name}.{variant})\n"));
                    }
                    VariantKind::Tuple(ts) if ts.len() == 1 => {
                        body.push_str("            if !d.has_next_field()? {\n");
                        body.push_str(&format!(
                            "                return Result.Err(missing_field(\"{content_esc}\"))\n"
                        ));
                        body.push_str("            }\n");
                        body.push_str("            let __cf = d.field_name()?\n");
                        body.push_str(&format!("            if __cf.as_str() != \"{content_esc}\" {{\n"));
                        body.push_str(&format!(
                            "                return Result.Err(missing_field(\"{content_esc}\"))\n"
                        ));
                        body.push_str("            }\n");
                        body.push_str(&read_value(
                            &ts[0],
                            "__val",
                            &format!(".field(\"{content_esc}\")"),
                            "            ",
                        ));
                        body.push_str("            d.end_struct()?\n");
                        body.push_str(&format!("            Result.Ok({name}.{variant}(__val))\n"));
                    }
                    VariantKind::Tuple(ts) => {
                        body.push_str("            if !d.has_next_field()? {\n");
                        body.push_str(&format!(
                            "                return Result.Err(missing_field(\"{content_esc}\"))\n"
                        ));
                        body.push_str("            }\n");
                        body.push_str("            let __cf = d.field_name()?\n");
                        body.push_str(&format!("            if __cf.as_str() != \"{content_esc}\" {{\n"));
                        body.push_str(&format!(
                            "                return Result.Err(missing_field(\"{content_esc}\"))\n"
                        ));
                        body.push_str("            }\n");
                        body.push_str("            d.begin_seq()?\n");
                        for (i, ty) in ts.iter().enumerate() {
                            body.push_str("            if !d.has_next_seq_element()? {\n");
                            body.push_str(&format!(
                                "                return Result.Err(DeError.new(\"expected {} elements\"))\n",
                                ts.len()
                            ));
                            body.push_str("            }\n");
                            body.push_str(&read_value(ty, &format!("__v{i}"), &format!(".index({i})"), "            "));
                        }
                        body.push_str("            d.end_seq()?\n");
                        body.push_str("            d.end_struct()?\n");
                        let args: Vec<String> = (0..ts.len()).map(|i| format!("__v{i}")).collect();
                        body.push_str(&format!("            Result.Ok({name}.{variant}({}))\n", args.join(", ")));
                    }
                    VariantKind::Struct(fields) => {
                        body.push_str("            if !d.has_next_field()? {\n");
                        body.push_str(&format!(
                            "                return Result.Err(missing_field(\"{content_esc}\"))\n"
                        ));
                        body.push_str("            }\n");
                        body.push_str("            let __cf = d.field_name()?\n");
                        body.push_str(&format!("            if __cf.as_str() != \"{content_esc}\" {{\n"));
                        body.push_str(&format!(
                            "                return Result.Err(missing_field(\"{content_esc}\"))\n"
                        ));
                        body.push_str("            }\n");
                        body.push_str(&deserialize_struct_variant_fields(
                            name,
                            variant,
                            fields,
                            field_rule,
                            "            ",
                            false,
                        ));
                        // Note: outer end_struct is called after inner struct; wrap inner result.
                        // Replace trailing `Result.Ok(...)` with `let __res = ...; d.end_struct()?; Result.Ok(__res)`
                        let suffix = format!("            Result.Ok({name}.{variant} {{ ");
                        if let Some(idx) = body.rfind(&suffix) {
                            let rest = body.split_off(idx);
                            let inner = rest
                                .trim_start()
                                .strip_prefix("Result.Ok(")
                                .unwrap()
                                .trim_end()
                                .strip_suffix(')')
                                .unwrap();
                            body.push_str(&format!("            let __res = {inner}\n"));
                            body.push_str("            d.end_struct()?\n");
                            body.push_str("            Result.Ok(__res)\n");
                        }
                    }
                }
            } else {
                // Internally tagged
                match &v.kind {
                    VariantKind::Unit => {
                        body.push_str("            d.end_struct()?\n");
                        body.push_str(&format!("            Result.Ok({name}.{variant})\n"));
                    }
                    VariantKind::Struct(fields) => {
                        body.push_str(&deserialize_struct_variant_fields(
                            name,
                            variant,
                            fields,
                            field_rule,
                            "            ",
                            true,
                        ));
                    }
                    VariantKind::Tuple(ts) => {
                        for (i, ty) in ts.iter().enumerate() {
                            body.push_str("            if !d.has_next_field()? {\n");
                            body.push_str(&format!("                return Result.Err(missing_field(\"_{i}\"))\n"));
                            body.push_str("            }\n");
                            body.push_str("            let _ = d.field_name()?\n");
                            body.push_str(&read_value(
                                ty,
                                &format!("__v{i}"),
                                &format!(".field(\"_{i}\")"),
                                "            ",
                            ));
                        }
                        body.push_str("            d.end_struct()?\n");
                        let args: Vec<String> = (0..ts.len()).map(|i| format!("__v{i}")).collect();
                        body.push_str(&format!("            Result.Ok({name}.{variant}({}))\n", args.join(", ")));
                    }
                }
            }
            body.push_str("        }");
        }
        let fallback = if let Some((ov, _)) = other_variant {
            format!("d.end_struct()?\n            Result.Ok({name}.{})", ov.name.name)
        } else {
            format!("Result.Err(unknown_variant(\"{de_enum_name}\", __variant.as_str()))")
        };
        if active.is_empty() {
            body.push_str(&format!("        {fallback}\n"));
        } else {
            body.push_str(&format!(" else {{\n            {fallback}\n        }}\n"));
        }
        return format!(
            "{header} {{\n    fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {{\n{body}    }}\n}}\n"
        );
    }

    // #[untagged]
    if cattrs.untagged.is_some() {
        let expecting =
            escape_str(cattrs.expecting.as_deref().unwrap_or(&format!("data did not match any variant of {name}")));
        let mut body = String::new();
        for (v, va) in e.variants.iter().zip(vattrs.iter()) {
            if va.skip_de {
                continue;
            }
            let variant = &v.name.name;
            match &v.kind {
                VariantKind::Unit => {
                    body.push_str(&format!(
                        "        match d.deserialize_unit() {{\n            Result.Ok(_) => return Result.Ok({name}.{variant}),\n            Result.Err(_) => {{}}\n        }}\n"
                    ));
                }
                VariantKind::Tuple(ts) if ts.len() == 1 => {
                    let call = read_call(&ts[0]);
                    body.push_str(&format!(
                        "        match {call} {{\n            Result.Ok(__v) => return Result.Ok({name}.{variant}(__v)),\n            Result.Err(_) => {{}}\n        }}\n"
                    ));
                }
                _ => {}
            }
        }
        body.push_str(&format!("        Result.Err(DeError.new(\"{expecting}\"))\n"));
        return format!(
            "{header} {{\n    fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {{\n{body}    }}\n}}\n"
        );
    }

    // Default: externally tagged (SER8)
    let mut body = format!("        d.begin_enum(\"{de_enum_name}\")?\n");
    body.push_str("        if d.is_positional() {\n");
    body.push_str("            let __idx = d.variant_index()?\n");
    if e.variants.is_empty() {
        body.push_str(&format!(
            "            let failure = unknown_variant(\"{de_enum_name}\", format(\"{{}}\", __idx).as_str())\n"
        ));
        body.push_str("            return Result.Err(failure)\n");
    } else {
        for (vi, (v, va)) in e.variants.iter().zip(vattrs.iter()).enumerate() {
            let variant = &v.name.name;
            if vi == 0 {
                body.push_str(&format!("            if __idx == {vi} {{\n"));
            } else {
                body.push_str(&format!(" else if __idx == {vi} {{\n"));
            }
            if va.skip_de {
                body.push_str(&format!(
                    "                return Result.Err(unknown_variant(\"{de_enum_name}\", \"{variant}\"))\n            }}"
                ));
                continue;
            }
            let (ctor, types): (String, Vec<Type>) = match &v.kind {
                VariantKind::Unit => (format!("{name}.{variant}"), Vec::new()),
                VariantKind::Tuple(types) => {
                    let values: Vec<String> = (0..types.len()).map(|i| format!("__value{i}")).collect();
                    (format!("{name}.{variant}({})", values.join(", ")), types.clone())
                }
                VariantKind::Struct(fields) => {
                    let values: Vec<String> =
                        fields.iter().enumerate().map(|(i, f)| format!("{}: __value{i}", f.name.name)).collect();
                    let types: Vec<Type> = fields.iter().map(|f| f.ty.clone()).collect();
                    (format!("{name}.{variant} {{ {} }}", values.join(", ")), types)
                }
            };
            let arity = types.len();
            body.push_str(&format!("                d.begin_variant_payload({arity})?\n"));
            for (i, ty) in types.iter().enumerate() {
                body.push_str(&format!("                d.variant_payload_field({i})?\n"));
                let wrap = format!(".index({i}).variant(\"{variant}\")");
                body.push_str(&read_value(ty, &format!("__value{i}"), &wrap, "                "));
            }
            body.push_str(&format!("                d.end_variant_payload({arity})?\n"));
            body.push_str(&format!("                return Result.Ok({ctor})\n"));
            body.push_str("            }");
        }
        body.push_str(" else {\n");
        body.push_str(&format!(
            "                let failure = unknown_variant(\"{de_enum_name}\", format(\"{{}}\", __idx).as_str())\n"
        ));
        body.push_str("                return Result.Err(failure)\n");
        body.push_str("            }\n");
    }
    body.push_str("        }\n");
    body.push_str("        let __variant = d.variant_name()?\n");
    let active_variants: Vec<(&Variant, &VariantAttrs)> =
        e.variants.iter().zip(vattrs.iter()).filter(|(_, va)| !va.skip_de && va.other.is_none()).collect();
    if active_variants.is_empty() {
        if let Some((ov, _)) = other_variant {
            body.push_str("        d.begin_variant_payload(0)?\n");
            body.push_str("        d.end_variant_payload(0)?\n");
            body.push_str(&format!("        Result.Ok({name}.{})\n", ov.name.name));
        } else {
            body.push_str(&format!("        let failure = unknown_variant(\"{de_enum_name}\", __variant.as_str())\n"));
            body.push_str("        Result.Err(failure)\n");
        }
    } else {
        for (pos, &(v, va)) in active_variants.iter().enumerate() {
            let variant = &v.name.name;
            let var_de_name = escape_str(&variant_de_name(v, va, cattrs.rename_all));
            let mut cond = format!("__variant.as_str() == \"{var_de_name}\"");
            for (alias, _) in &va.aliases {
                cond.push_str(&format!(" || __variant.as_str() == \"{}\"", escape_str(alias)));
            }
            if pos == 0 {
                body.push_str(&format!("        if {cond} {{\n"));
            } else {
                body.push_str(&format!(" else if {cond} {{\n"));
            }
            if let Some(ref dw) = va.deserialize_with {
                body.push_str(&format!("            {dw}(mut d)\n        }}"));
                continue;
            }
            let (ctor, types): (String, Vec<Type>) = match &v.kind {
                VariantKind::Unit => (format!("{name}.{variant}"), Vec::new()),
                VariantKind::Tuple(types) => {
                    let values: Vec<String> = (0..types.len()).map(|i| format!("__value{i}")).collect();
                    (format!("{name}.{variant}({})", values.join(", ")), types.clone())
                }
                VariantKind::Struct(fields) => {
                    let values: Vec<String> =
                        fields.iter().enumerate().map(|(i, f)| format!("{}: __value{i}", f.name.name)).collect();
                    let types: Vec<Type> = fields.iter().map(|f| f.ty.clone()).collect();
                    (format!("{name}.{variant} {{ {} }}", values.join(", ")), types)
                }
            };
            let arity = types.len();
            body.push_str(&format!("            d.begin_variant_payload({arity})?\n"));
            for (i, ty) in types.iter().enumerate() {
                body.push_str(&format!("            d.variant_payload_field({i})?\n"));
                let wrap = format!(".index({i}).variant(\"{var_de_name}\")");
                body.push_str(&read_value(ty, &format!("__value{i}"), &wrap, "            "));
            }
            body.push_str(&format!("            d.end_variant_payload({arity})?\n"));
            body.push_str(&format!("            Result.Ok({ctor})\n"));
            body.push_str("        }");
        }
        body.push_str(" else {\n");
        if let Some((ov, _)) = other_variant {
            body.push_str("            d.begin_variant_payload(0)?\n");
            body.push_str("            d.end_variant_payload(0)?\n");
            body.push_str(&format!("            Result.Ok({name}.{})\n", ov.name.name));
        } else {
            body.push_str(&format!(
                "            let failure = unknown_variant(\"{de_enum_name}\", __variant.as_str())\n"
            ));
            body.push_str("            Result.Err(failure)\n");
        }
        body.push_str("        }\n");
    }
    format!(
        "{header} {{\n    fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {{\n{body}    }}\n}}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    fn parsed(src: &str) -> File {
        let mut diags = Diagnostics::default();
        let file = parse(FileId(0), src, &mut diags);
        assert!(!diags.has_errors());
        file
    }

    fn derived(src: &str) -> usize {
        parsed(src).items.iter().filter(|i| matches!(i, Item::Impl(_))).count()
    }

    fn only_struct(src: &str) -> StructDecl {
        match parsed(src).into_tree().items.into_iter().next() {
            Some(Item::Struct(s)) => s,
            other => panic!("expected a struct, got {other:?}"),
        }
    }

    fn only_enum(src: &str) -> EnumDecl {
        match parsed(src).into_tree().items.into_iter().next() {
            Some(Item::Enum(e)) => e,
            other => panic!("expected an enum, got {other:?}"),
        }
    }

    #[test]
    fn adds_one_impl_per_derive() {
        assert_eq!(derived("struct P: Debug {\n x: i32\n y: i32\n}\n"), 1);
        assert_eq!(derived("enum E: Debug, Eq {\n A\n B(i32, i32)\n C { w: i32 }\n}\n"), 1);
        assert_eq!(derived("struct W<T>: Debug {\n v: T\n}\nstruct Q: Eq {\n a: i32\n}\n"), 1);
        assert_eq!(derived("struct E0: Debug {\n}\n"), 1);
    }

    #[test]
    fn adds_two_impls_for_the_serialization_derives() {
        assert_eq!(derived("struct P: Serialize {\n x: i32\n}\n"), 1);
        assert_eq!(derived("struct P: Deserialize {\n x: i32\n}\n"), 1);
        assert_eq!(derived("struct P: Serialize, Deserialize {\n x: i32\n}\n"), 2);
        assert_eq!(derived("enum E: Serialize, Deserialize {\n A\n B(i32)\n}\n"), 2);
        assert_eq!(derived("struct P: Debug, Serialize, Deserialize {\n x: i32\n}\n"), 3);
    }

    #[test]
    fn struct_text_is_pinned() {
        let s = only_struct("struct Point: Serialize, Deserialize {\n x: i32\n y: i32\n}\n");
        assert_eq!(
            serialize_struct_impl(&s),
            "Point: Serialize {\n\
             \x20   fn serialize<__S: Serializer>(self, mut s: __S): Result<(), DeError> {\n\
             \x20       s.begin_struct(\"Point\", 2)?\n\
             \x20       s.struct_field(\"x\")?\n\
             \x20       serialize_i32(mut s, self.x)?\n\
             \x20       s.struct_field(\"y\")?\n\
             \x20       serialize_i32(mut s, self.y)?\n\
             \x20       s.end_struct()\n\
             \x20   }\n\
             }\n"
        );
        assert_eq!(
            deserialize_struct_impl(&s),
            "Point: Deserialize {\n\
             \x20   fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {\n\
             \x20       d.begin_struct(\"Point\")?\n\
             \x20       if d.is_positional() {\n\
             \x20           let __v0: i32 = match deserialize_i32(mut d) {\n\
             \x20               Result.Ok(value) => value,\n\
             \x20               Result.Err(e) => return Result.Err(e.field(\"x\")),\n\
             \x20           }\n\
             \x20           let __v1: i32 = match deserialize_i32(mut d) {\n\
             \x20               Result.Ok(value) => value,\n\
             \x20               Result.Err(e) => return Result.Err(e.field(\"y\")),\n\
             \x20           }\n\
             \x20           d.end_struct()?\n\
             \x20           return Result.Ok(Point { x: __v0, y: __v1 })\n\
             \x20       }\n\
             \x20       let mut __f0: Option<i32> = Option.None\n\
             \x20       let mut __f1: Option<i32> = Option.None\n\
             \x20       loop {\n\
             \x20           let __more = d.has_next_field()?\n\
             \x20           if !__more {\n\
             \x20               break\n\
             \x20           }\n\
             \x20           let __name = d.field_name()?\n\
             \x20           if __name.as_str() == \"x\" {\n\
             \x20               if __f0.is_some() {\n\
             \x20                   let failure = duplicate_field(\"x\")\n\
             \x20                   return Result.Err(failure.field(\"x\"))\n\
             \x20               }\n\
             \x20               let __value: i32 = match deserialize_i32(mut d) {\n\
             \x20                   Result.Ok(value) => value,\n\
             \x20                   Result.Err(e) => return Result.Err(e.field(\"x\")),\n\
             \x20               }\n\
             \x20               __f0 = Option.Some(__value)\n\
             \x20           } else if __name.as_str() == \"y\" {\n\
             \x20               if __f1.is_some() {\n\
             \x20                   let failure = duplicate_field(\"y\")\n\
             \x20                   return Result.Err(failure.field(\"y\"))\n\
             \x20               }\n\
             \x20               let __value: i32 = match deserialize_i32(mut d) {\n\
             \x20                   Result.Ok(value) => value,\n\
             \x20                   Result.Err(e) => return Result.Err(e.field(\"y\")),\n\
             \x20               }\n\
             \x20               __f1 = Option.Some(__value)\n\
             \x20           } else {\n\
             \x20               let failure = unknown_field(__name.as_str())\n\
             \x20               return Result.Err(failure.field(__name.as_str()))\n\
             \x20           }\n\
             \x20       }\n\
             \x20       d.end_struct()?\n\
             \x20       let __v0 = match __f0 {\n\
             \x20           Option.Some(value) => value,\n\
             \x20           Option.None => {\n\
             \x20               let failure = missing_field(\"x\")\n\
             \x20               return Result.Err(failure)\n\
             \x20           }\n\
             \x20       }\n\
             \x20       let __v1 = match __f1 {\n\
             \x20           Option.Some(value) => value,\n\
             \x20           Option.None => {\n\
             \x20               let failure = missing_field(\"y\")\n\
             \x20               return Result.Err(failure)\n\
             \x20           }\n\
             \x20       }\n\
             \x20       Result.Ok(Point { x: __v0, y: __v1 })\n\
             \x20   }\n\
             }\n"
        );
    }

    #[test]
    fn generic_struct_text_is_pinned() {
        let s = only_struct("struct Pair<T>: Serialize, Deserialize {\n a: T\n b: T\n}\n");
        assert_eq!(
            serialize_struct_impl(&s),
            "Pair<T>: Serialize where T: Serialize {\n\
             \x20   fn serialize<__S: Serializer>(self, mut s: __S): Result<(), DeError> {\n\
             \x20       s.begin_struct(\"Pair\", 2)?\n\
             \x20       s.struct_field(\"a\")?\n\
             \x20       self.a.serialize(mut s)?\n\
             \x20       s.struct_field(\"b\")?\n\
             \x20       self.b.serialize(mut s)?\n\
             \x20       s.end_struct()\n\
             \x20   }\n\
             }\n"
        );
        assert_eq!(
            deserialize_struct_impl(&s),
            "Pair<T>: Deserialize where T: Deserialize {\n\
             \x20   fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {\n\
             \x20       d.begin_struct(\"Pair\")?\n\
             \x20       if d.is_positional() {\n\
             \x20           let __v0: T = match T.deserialize(mut d) {\n\
             \x20               Result.Ok(value) => value,\n\
             \x20               Result.Err(e) => return Result.Err(e.field(\"a\")),\n\
             \x20           }\n\
             \x20           let __v1: T = match T.deserialize(mut d) {\n\
             \x20               Result.Ok(value) => value,\n\
             \x20               Result.Err(e) => return Result.Err(e.field(\"b\")),\n\
             \x20           }\n\
             \x20           d.end_struct()?\n\
             \x20           return Result.Ok(Pair { a: __v0, b: __v1 })\n\
             \x20       }\n\
             \x20       let mut __f0: Option<T> = Option.None\n\
             \x20       let mut __f1: Option<T> = Option.None\n\
             \x20       loop {\n\
             \x20           let __more = d.has_next_field()?\n\
             \x20           if !__more {\n\
             \x20               break\n\
             \x20           }\n\
             \x20           let __name = d.field_name()?\n\
             \x20           if __name.as_str() == \"a\" {\n\
             \x20               if __f0.is_some() {\n\
             \x20                   let failure = duplicate_field(\"a\")\n\
             \x20                   return Result.Err(failure.field(\"a\"))\n\
             \x20               }\n\
             \x20               let __value: T = match T.deserialize(mut d) {\n\
             \x20                   Result.Ok(value) => value,\n\
             \x20                   Result.Err(e) => return Result.Err(e.field(\"a\")),\n\
             \x20               }\n\
             \x20               __f0 = Option.Some(__value)\n\
             \x20           } else if __name.as_str() == \"b\" {\n\
             \x20               if __f1.is_some() {\n\
             \x20                   let failure = duplicate_field(\"b\")\n\
             \x20                   return Result.Err(failure.field(\"b\"))\n\
             \x20               }\n\
             \x20               let __value: T = match T.deserialize(mut d) {\n\
             \x20                   Result.Ok(value) => value,\n\
             \x20                   Result.Err(e) => return Result.Err(e.field(\"b\")),\n\
             \x20               }\n\
             \x20               __f1 = Option.Some(__value)\n\
             \x20           } else {\n\
             \x20               let failure = unknown_field(__name.as_str())\n\
             \x20               return Result.Err(failure.field(__name.as_str()))\n\
             \x20           }\n\
             \x20       }\n\
             \x20       d.end_struct()?\n\
             \x20       let __v0 = match __f0 {\n\
             \x20           Option.Some(value) => value,\n\
             \x20           Option.None => {\n\
             \x20               let failure = missing_field(\"a\")\n\
             \x20               return Result.Err(failure)\n\
             \x20           }\n\
             \x20       }\n\
             \x20       let __v1 = match __f1 {\n\
             \x20           Option.Some(value) => value,\n\
             \x20           Option.None => {\n\
             \x20               let failure = missing_field(\"b\")\n\
             \x20               return Result.Err(failure)\n\
             \x20           }\n\
             \x20       }\n\
             \x20       Result.Ok(Pair { a: __v0, b: __v1 })\n\
             \x20   }\n\
             }\n"
        );
    }

    #[test]
    fn enum_text_is_pinned() {
        let e = only_enum("enum E: Serialize, Deserialize {\n A\n B(i32, String)\n C { x: bool, y: f64 }\n}\n");
        assert_eq!(
            serialize_enum_impl(&e),
            "E: Serialize {\n\
             \x20   fn serialize<__S: Serializer>(self, mut s: __S): Result<(), DeError> {\n\
             \x20       match self {\n\
             \x20           E.A => {\n\
             \x20               s.begin_variant(\"E\", \"A\", 0, 0)?\n\
             \x20               s.end_variant(0)\n\
             \x20           }\n\
             \x20           E.B(__a0, __a1) => {\n\
             \x20               s.begin_variant(\"E\", \"B\", 1, 2)?\n\
             \x20               serialize_i32(mut s, __a0)?\n\
             \x20               serialize_str(mut s, __a1.as_str())?\n\
             \x20               s.end_variant(2)\n\
             \x20           }\n\
             \x20           E.C { x: __a0, y: __a1 } => {\n\
             \x20               s.begin_variant(\"E\", \"C\", 2, 2)?\n\
             \x20               serialize_bool(mut s, __a0)?\n\
             \x20               serialize_f64(mut s, __a1)?\n\
             \x20               s.end_variant(2)\n\
             \x20           }\n\
             \x20       }\n\
             \x20   }\n\
             }\n"
        );
        assert_eq!(
            deserialize_enum_impl(&e),
            "E: Deserialize {\n\
             \x20   fn deserialize<__D: Deserializer>(mut d: __D): Result<Self, DeError> {\n\
             \x20       d.begin_enum(\"E\")?\n\
             \x20       if d.is_positional() {\n\
             \x20           let __idx = d.variant_index()?\n\
             \x20           if __idx == 0 {\n\
             \x20               d.begin_variant_payload(0)?\n\
             \x20               d.end_variant_payload(0)?\n\
             \x20               return Result.Ok(E.A)\n\
             \x20           } else if __idx == 1 {\n\
             \x20               d.begin_variant_payload(2)?\n\
             \x20               d.variant_payload_field(0)?\n\
             \x20               let __value0: i32 = match deserialize_i32(mut d) {\n\
             \x20                   Result.Ok(value) => value,\n\
             \x20                   Result.Err(e) => return Result.Err(e.index(0).variant(\"B\")),\n\
             \x20               }\n\
             \x20               d.variant_payload_field(1)?\n\
             \x20               let __value1: String = match deserialize_str(mut d) {\n\
             \x20                   Result.Ok(value) => value,\n\
             \x20                   Result.Err(e) => return Result.Err(e.index(1).variant(\"B\")),\n\
             \x20               }\n\
             \x20               d.end_variant_payload(2)?\n\
             \x20               return Result.Ok(E.B(__value0, __value1))\n\
             \x20           } else if __idx == 2 {\n\
             \x20               d.begin_variant_payload(2)?\n\
             \x20               d.variant_payload_field(0)?\n\
             \x20               let __value0: bool = match deserialize_bool(mut d) {\n\
             \x20                   Result.Ok(value) => value,\n\
             \x20                   Result.Err(e) => return Result.Err(e.index(0).variant(\"C\")),\n\
             \x20               }\n\
             \x20               d.variant_payload_field(1)?\n\
             \x20               let __value1: f64 = match deserialize_f64(mut d) {\n\
             \x20                   Result.Ok(value) => value,\n\
             \x20                   Result.Err(e) => return Result.Err(e.index(1).variant(\"C\")),\n\
             \x20               }\n\
             \x20               d.end_variant_payload(2)?\n\
             \x20               return Result.Ok(E.C { x: __value0, y: __value1 })\n\
             \x20           } else {\n\
             \x20               let failure = unknown_variant(\"E\", format(\"{}\", __idx).as_str())\n\
             \x20               return Result.Err(failure)\n\
             \x20           }\n\
             \x20       }\n\
             \x20       let __variant = d.variant_name()?\n\
             \x20       if __variant.as_str() == \"A\" {\n\
             \x20           d.begin_variant_payload(0)?\n\
             \x20           d.end_variant_payload(0)?\n\
             \x20           Result.Ok(E.A)\n\
             \x20       } else if __variant.as_str() == \"B\" {\n\
             \x20           d.begin_variant_payload(2)?\n\
             \x20           d.variant_payload_field(0)?\n\
             \x20           let __value0: i32 = match deserialize_i32(mut d) {\n\
             \x20               Result.Ok(value) => value,\n\
             \x20               Result.Err(e) => return Result.Err(e.index(0).variant(\"B\")),\n\
             \x20           }\n\
             \x20           d.variant_payload_field(1)?\n\
             \x20           let __value1: String = match deserialize_str(mut d) {\n\
             \x20               Result.Ok(value) => value,\n\
             \x20               Result.Err(e) => return Result.Err(e.index(1).variant(\"B\")),\n\
             \x20           }\n\
             \x20           d.end_variant_payload(2)?\n\
             \x20           Result.Ok(E.B(__value0, __value1))\n\
             \x20       } else if __variant.as_str() == \"C\" {\n\
             \x20           d.begin_variant_payload(2)?\n\
             \x20           d.variant_payload_field(0)?\n\
             \x20           let __value0: bool = match deserialize_bool(mut d) {\n\
             \x20               Result.Ok(value) => value,\n\
             \x20               Result.Err(e) => return Result.Err(e.index(0).variant(\"C\")),\n\
             \x20           }\n\
             \x20           d.variant_payload_field(1)?\n\
             \x20           let __value1: f64 = match deserialize_f64(mut d) {\n\
             \x20               Result.Ok(value) => value,\n\
             \x20               Result.Err(e) => return Result.Err(e.index(1).variant(\"C\")),\n\
             \x20           }\n\
             \x20           d.end_variant_payload(2)?\n\
             \x20           Result.Ok(E.C { x: __value0, y: __value1 })\n\
             \x20       } else {\n\
             \x20           let failure = unknown_variant(\"E\", __variant.as_str())\n\
             \x20           Result.Err(failure)\n\
             \x20       }\n\
             \x20   }\n\
             }\n"
        );
    }
}
