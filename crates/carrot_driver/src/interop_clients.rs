//! Typed source facades for the generated JSON runner. The runtime clients own
//! process and file handling; generated types contain only the selected wire values.
use super::{Bindings, Fields};
use std::fmt::Write as _;

#[derive(Clone, Copy)]
enum Host {
    Swift,
    Csharp,
    Kotlin,
}

impl Host {
    fn ty(self, input: &str) -> String {
        if let Some(inner) = input.strip_prefix("List<").and_then(|s| s.strip_suffix('>')) {
            let item = self.ty(inner);
            return match self {
                Self::Swift => format!("[{item}]"),
                Self::Csharp => format!("System.Collections.Generic.IReadOnlyList<{item}>"),
                Self::Kotlin => format!("List<{item}>"),
            };
        }
        if let Some(inner) = input.strip_prefix("Option<").and_then(|s| s.strip_suffix('>')) {
            return format!("{}?", self.ty(inner));
        }
        let name = match (self, input) {
            (Self::Swift, "i32") => "Int32",
            (Self::Swift, "i64") => "Int64",
            (Self::Swift, "f64") => "Double",
            (Self::Swift, "bool") => "Bool",
            (Self::Swift, "String") => "String",
            (Self::Swift, "()") => "CarrotNull",
            (Self::Csharp, "i32") => "int",
            (Self::Csharp, "i64") => "long",
            (Self::Csharp, "f64") => "double",
            (Self::Csharp, "bool") => "bool",
            (Self::Csharp, "String") => "string",
            (Self::Csharp, "()") => "object?",
            (Self::Kotlin, "i32") => "Int",
            (Self::Kotlin, "i64") => "Long",
            (Self::Kotlin, "f64") => "Double",
            (Self::Kotlin, "bool") => "Boolean",
            (Self::Kotlin, "String") => "String",
            (Self::Kotlin, "()") => "kotlinx.serialization.json.JsonElement",
            _ => return format!("Dto_{input}"),
        };
        name.into()
    }

    fn ident(self, name: &str) -> String {
        match self {
            Self::Csharp => format!("@{name}"),
            Self::Kotlin => format!("`{name}`"),
            Self::Swift
                if matches!(
                    name,
                    "associatedtype"
                        | "class"
                        | "deinit"
                        | "enum"
                        | "extension"
                        | "fileprivate"
                        | "func"
                        | "import"
                        | "init"
                        | "inout"
                        | "internal"
                        | "let"
                        | "open"
                        | "operator"
                        | "private"
                        | "protocol"
                        | "public"
                        | "rethrows"
                        | "static"
                        | "struct"
                        | "subscript"
                        | "typealias"
                        | "var"
                        | "break"
                        | "case"
                        | "continue"
                        | "default"
                        | "defer"
                        | "do"
                        | "else"
                        | "fallthrough"
                        | "for"
                        | "guard"
                        | "if"
                        | "in"
                        | "repeat"
                        | "return"
                        | "switch"
                        | "where"
                        | "while"
                        | "as"
                        | "Any"
                        | "catch"
                        | "false"
                        | "is"
                        | "nil"
                        | "self"
                        | "Self"
                        | "super"
                        | "throw"
                        | "throws"
                        | "true"
                        | "try"
                        | "actor"
                        | "async"
                        | "await"
                ) =>
            {
                format!("`{name}`")
            }
            Self::Swift => name.to_owned(),
        }
    }

    fn parameters(self, fields: &Fields) -> String {
        fields
            .iter()
            .map(|(name, ty)| {
                let name = self.ident(name);
                let ty = self.ty(ty);
                match self {
                    Self::Csharp => format!("{ty} {name}"),
                    Self::Kotlin | Self::Swift => format!("{name}: {ty}"),
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn argument_values(self, fields: &Fields) -> String {
        fields
            .iter()
            .map(|(name, _)| {
                let id = self.ident(name);
                if matches!(self, Self::Swift) { format!("{id}: {id}") } else { id }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn swift_record(out: &mut String, name: &str, fields: &Fields, public: bool) {
    let v = if public { "public" } else { "private" };
    let _ = writeln!(out, "    {v} struct {name}: Codable {{");
    for (field, ty) in fields {
        let visibility = if public { "public " } else { "" };
        let _ = writeln!(out, "        {visibility}let {}: {}", Host::Swift.ident(field), Host::Swift.ty(ty));
    }
    if public {
        let _ = writeln!(out, "        public init({}) {{", Host::Swift.parameters(fields));
        for (field, _) in fields {
            let id = Host::Swift.ident(field);
            let _ = writeln!(out, "            self.{id} = {id}");
        }
        let _ = writeln!(out, "        }}");
    }
    // Codable synthesis omits nil keyed fields. Carrot expects the field to be
    // present with a JSON null to distinguish it from a missing argument.
    if fields.iter().any(|(_, ty)| ty.starts_with("Option<")) {
        let visibility = if public { "public " } else { "" };
        let _ = writeln!(out, "        private enum CodingKeys: String, CodingKey {{");
        for (field, _) in fields {
            let _ = writeln!(out, "            case {}", Host::Swift.ident(field));
        }
        let _ = writeln!(out, "        }}");
        let _ = writeln!(
            out,
            "        {visibility}func encode(to encoder: Encoder) throws {{\n            var box = encoder.container(keyedBy: CodingKeys.self)"
        );
        for (field, _) in fields {
            let id = Host::Swift.ident(field);
            let _ = writeln!(out, "            try box.encode(self.{id}, forKey: .{id})");
        }
        let _ = writeln!(out, "        }}");
    }
    let _ = writeln!(out, "    }}");
}

fn swift(bindings: &Bindings) -> String {
    let mut out = String::from(
        r#"// Generated by carrot interop; compile alongside GeneratedCarrotModule.swift.
import Foundation

public struct CarrotExports {
    private let runner: GeneratedCarrotModule

    public init(executable: URL) throws {
        self.runner = try GeneratedCarrotModule(executable: executable)
    }

    public struct CarrotNull: Codable {
        public init() {}
        public init(from decoder: Decoder) throws {
            let container = try decoder.singleValueContainer()
            guard container.decodeNil() else {
                throw DecodingError.typeMismatch(Self.self, .init(codingPath: decoder.codingPath, debugDescription: "Expected null"))
            }
        }
        public func encode(to encoder: Encoder) throws {
            var container = encoder.singleValueContainer()
            try container.encodeNil()
        }
    }
"#,
    );
    for (name, fields) in &bindings.types {
        swift_record(&mut out, &format!("Dto_{name}"), fields, true);
    }
    for (index, f) in bindings.functions.iter().enumerate() {
        swift_record(&mut out, &format!("Args{index}"), &f.params, false);
        let params = Host::Swift.parameters(&f.params);
        let args = Host::Swift.argument_values(&f.params);
        let id = Host::Swift.ident(&f.name);
        let ty = Host::Swift.ty(&f.result);
        let _ = writeln!(
            out,
            r#"    public func {id}({params}) throws -> {ty} {{
        try runner.invoke("{}", Args{index}({args}), as: ({ty}).self)
    }}"#,
            f.name
        );
    }
    out.push_str(
        "}
",
    );
    out
}

fn cs_record(out: &mut String, name: &str, fields: &Fields, public: bool) {
    let v = if public { "public" } else { "private" };
    if fields.is_empty() {
        let _ = writeln!(out, "    {v} sealed record {name} {{ }}");
        return;
    }
    let fields = fields
        .iter()
        .map(|(name, ty)| {
            format!(r#"[property: JsonPropertyName("{name}")] {} {}"#, Host::Csharp.ty(ty), Host::Csharp.ident(name))
        })
        .collect::<Vec<_>>()
        .join(", ");
    let _ = writeln!(out, "    {v} sealed record {name}({fields});");
}

fn csharp(bindings: &Bindings) -> String {
    let mut out = String::from(
        "// Generated by carrot interop; compile alongside CarrotModule.cs.
#nullable enable
using System.Text.Json.Serialization;
using Carrot.Interop;

public sealed class CarrotExports(CarrotModule runner)
{
",
    );
    for (name, fields) in &bindings.types {
        cs_record(&mut out, &format!("Dto_{name}"), fields, true);
    }
    for (index, f) in bindings.functions.iter().enumerate() {
        cs_record(&mut out, &format!("Args{index}"), &f.params, false);
        let params = Host::Csharp.parameters(&f.params);
        let args = Host::Csharp.argument_values(&f.params);
        let id = Host::Csharp.ident(&f.name);
        let ty = Host::Csharp.ty(&f.result);
        let _ = writeln!(
            out,
            r#"    public {ty} {id}({params}) => runner.Invoke<Args{index}, {ty}>("{}", new Args{index}({args}));"#,
            f.name
        );
    }
    out.push_str(
        "}
",
    );
    out
}

fn kotlin_record(out: &mut String, name: &str, fields: &Fields, public: bool) {
    let v = if public { "" } else { "private " };
    let _ = writeln!(out, "    @Serializable");
    if fields.is_empty() {
        let _ = writeln!(out, "    {v}class {name}");
        return;
    }
    let fields = fields
        .iter()
        .map(|(name, ty)| format!("val {}: {}", Host::Kotlin.ident(name), Host::Kotlin.ty(ty)))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = writeln!(out, "    {v}data class {name}({fields})");
}

fn kotlin(bindings: &Bindings) -> String {
    let mut out = String::from(
        "// Generated by carrot interop; compile with the Kotlin serialization plugin and Runner.kt.
import carrot.kotlin.Runner
import kotlinx.serialization.Serializable

class CarrotExports(private val runner: Runner) {
",
    );
    for (name, fields) in &bindings.types {
        kotlin_record(&mut out, &format!("Dto_{name}"), fields, true);
    }
    for (index, f) in bindings.functions.iter().enumerate() {
        kotlin_record(&mut out, &format!("Args{index}"), &f.params, false);
        let params = Host::Kotlin.parameters(&f.params);
        let args = Host::Kotlin.argument_values(&f.params);
        let id = Host::Kotlin.ident(&f.name);
        let ty = Host::Kotlin.ty(&f.result);
        let _ = writeln!(out, r#"    fun {id}({params}): {ty} = runner.invoke("{}", Args{index}({args}))"#, f.name);
    }
    out.push_str(
        "}
",
    );
    out
}

pub(super) fn host_source(lang: &str, bindings: &Bindings) -> Option<(&'static str, String)> {
    match lang {
        "swift" => Some(("CarrotExports.swift", swift(bindings))),
        "csharp" => Some(("CarrotExports.cs", csharp(bindings))),
        "kotlin" => Some(("CarrotExports.kt", kotlin(bindings))),
        _ => None,
    }
}
