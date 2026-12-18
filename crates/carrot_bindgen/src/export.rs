//! Writes a C header for what a Carrot package exports (`spec/bindgen.md`, BG10).
//!
//! The driver reads the checked program and builds an [`ExportHeader`]; this module only prints it. It knows C's
//! spelling of each type, the order structs must appear in, the include guard, and the `extern "C"` wrapper for C++.

/// A C type as the header spells it.
#[derive(Clone, Debug, PartialEq)]
pub enum CType {
    Void,
    /// An arithmetic type: `int32_t`, `size_t`, `double`, `bool`, ...
    Scalar(&'static str),
    Pointer(Box<CType>),
    /// A struct the header declares, by name.
    Struct(String),
    Union(String),
    Array(Box<CType>, u64),
    Function {
        params: Vec<CType>,
        ret: Box<CType>,
        variadic: bool,
    },
}

impl CType {
    /// The type as the specifier before a declarator name; an array is declared with its length after the name, so
    /// `declare` is the one to use for a field or parameter.
    pub fn spelling(&self) -> String {
        match self {
            CType::Function { .. } => self.declare(""),
            CType::Void => "void".to_string(),
            CType::Scalar(name) => (*name).to_string(),
            CType::Pointer(inner) => match inner.as_ref() {
                CType::Pointer(_) => format!("{}*", inner.spelling()),
                other => format!("{} *", other.spelling()),
            },
            CType::Union(name) => format!("union {name}"),
            CType::Struct(name) => format!("struct {name}"),
            CType::Array(element, len) => format!("{}[{len}]", element.spelling()),
        }
    }

    /// `type name` for a field or a parameter.
    pub fn declare(&self, name: &str) -> String {
        match self {
            CType::Array(element, len) => element.declare(&format!("{name}[{len}]")),
            CType::Function { params, ret, variadic } => {
                let mut args = params.iter().map(|p| p.declare("").trim().to_string()).collect::<Vec<_>>();
                if *variadic {
                    args.push("...".into());
                }
                if args.is_empty() {
                    args.push("void".into());
                }
                ret.declare(&format!("(*{name})({})", args.join(", ")))
            }
            CType::Pointer(inner) if matches!(**inner, CType::Array(..) | CType::Function { .. }) => {
                inner.declare(&format!("(*{name})"))
            }
            CType::Pointer(inner) if matches!(inner.as_ref(), CType::Pointer(_)) => {
                format!("{}{name}", self.spelling())
            }
            CType::Pointer(_) => format!("{}{name}", self.spelling()),
            _ => format!("{} {name}", self.spelling()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportStruct {
    pub name: String,
    pub fields: Vec<(String, CType)>,
    /// A struct whose layout C cannot see (it is not `repr(C)`): declared, never defined, and only used through
    /// pointers.
    pub opaque: bool,
    pub is_union: bool,
    pub packed: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct ExportFunction {
    pub name: String,
    pub ret: CType,
    pub params: Vec<(String, CType)>,
}

#[derive(Clone, Debug)]
pub struct ExportConstant {
    pub name: String,
    /// The text after `#define NAME`.
    pub value: String,
}

#[derive(Clone, Debug, Default)]
pub struct ExportHeader {
    /// The include guard.
    pub guard: String,
    pub constants: Vec<ExportConstant>,
    pub structs: Vec<ExportStruct>,
    pub functions: Vec<ExportFunction>,
}

/// The reserved words of C (through C23) and the few names C++ reserves that a header must not define.
const C_KEYWORDS: &[&str] = &[
    "alignas",
    "alignof",
    "auto",
    "bool",
    "break",
    "case",
    "char",
    "const",
    "constexpr",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "false",
    "float",
    "for",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "nullptr",
    "register",
    "restrict",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "static_assert",
    "struct",
    "switch",
    "thread_local",
    "true",
    "typedef",
    "typeof",
    "union",
    "unsigned",
    "void",
    "volatile",
    "while",
    "_Alignas",
    "_Alignof",
    "_Atomic",
    "_Bool",
    "_Complex",
    "_Generic",
    "_Imaginary",
    "_Noreturn",
    "_Static_assert",
    "_Thread_local",
    "asm",
    "class",
    "namespace",
    "new",
    "delete",
    "template",
    "this",
    "public",
    "private",
    "protected",
    "virtual",
    "operator",
    "try",
    "catch",
    "throw",
    "using",
    "typename",
    "main",
];

/// Whether a name can be a C identifier in a header: ASCII letters, digits, and underscores, not starting with a
/// digit, and not a reserved word.
pub fn is_c_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else { return false };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !C_KEYWORDS.contains(&name)
}

/// The include guard for an output file: `CARROT_` and the file stem in capitals.
pub fn guard_for(stem: &str) -> String {
    let body: String =
        stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
    format!("CARROT_{body}_H")
}

impl ExportHeader {
    pub fn render(&self) -> String {
        let mut text = String::new();
        text.push_str("/* Generated by `carrot bindgen --export`; do not edit. */\n");
        text.push_str(&format!("#ifndef {}\n#define {}\n\n", self.guard, self.guard));
        text.push_str("#include <stdbool.h>\n#include <stddef.h>\n#include <stdint.h>\n\n");
        text.push_str("#ifdef __cplusplus\nextern \"C\" {\n#endif\n\n");
        for constant in &self.constants {
            text.push_str(&format!("#define {} {}\n", constant.name, constant.value));
        }
        if !self.constants.is_empty() {
            text.push('\n');
        }
        for item in self.ordered_structs() {
            let kind = if item.is_union { "union" } else { "struct" };
            if let Some(n) = item.packed {
                text.push_str(&format!("#pragma pack(push, {n})\n"));
            }
            if item.opaque {
                text.push_str(&format!("{kind} {};\n", item.name));
            } else if item.fields.is_empty() {
                text.push_str(&format!("{kind} {} {{ char _empty; }};\n", item.name));
            } else {
                text.push_str(&format!("{kind} {} {{\n", item.name));
                for (name, ty) in &item.fields {
                    text.push_str(&format!("    {};\n", ty.declare(name)));
                }
                text.push_str("};\n");
            }
            if item.packed.is_some() {
                text.push_str("#pragma pack(pop)\n");
            }
            text.push_str(&format!("typedef {kind} {} {};\n\n", item.name, item.name));
        }
        for function in &self.functions {
            let params = if function.params.is_empty() {
                "void".to_string()
            } else {
                function.params.iter().map(|(name, ty)| ty.declare(name)).collect::<Vec<_>>().join(", ")
            };
            text.push_str(&format!("{};\n", function.ret.declare(&format!("{}({})", function.name, params))));
        }
        if !self.functions.is_empty() {
            text.push('\n');
        }
        text.push_str("#ifdef __cplusplus\n}\n#endif\n\n");
        text.push_str(&format!("#endif /* {} */\n", self.guard));
        text
    }

    /// The structs with every struct a field holds by value before it. Pointers need only a declaration, which each
    /// definition's own `struct Name;` form provides, so only by-value fields order the list.
    fn ordered_structs(&self) -> Vec<&ExportStruct> {
        let mut ordered: Vec<&ExportStruct> = Vec::new();
        let mut done: Vec<&str> = Vec::new();
        fn visit<'a>(
            header: &'a ExportHeader,
            item: &'a ExportStruct,
            ordered: &mut Vec<&'a ExportStruct>,
            done: &mut Vec<&'a str>,
        ) {
            if done.contains(&item.name.as_str()) {
                return;
            }
            done.push(&item.name);
            for (_, ty) in &item.fields {
                let mut inner = ty;
                while let CType::Array(element, _) = inner {
                    inner = element;
                }
                if let CType::Struct(name) | CType::Union(name) = inner
                    && let Some(dependency) = header.structs.iter().find(|s| &s.name == name)
                {
                    visit(header, dependency, ordered, done);
                }
            }
            ordered.push(item);
        }
        for item in &self.structs {
            visit(self, item, &mut ordered, &mut done);
        }
        ordered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point() -> ExportStruct {
        ExportStruct {
            name: "Point".into(),
            fields: vec![("x".into(), CType::Scalar("int32_t")), ("y".into(), CType::Scalar("int32_t"))],
            opaque: false,
            is_union: false,
            packed: None,
        }
    }

    #[test]
    fn declarators_put_pointers_and_arrays_where_c_wants_them() {
        let text = CType::Pointer(Box::new(CType::Scalar("char"))).declare("name");
        assert_eq!(text, "char *name");
        assert_eq!(CType::Pointer(Box::new(CType::Pointer(Box::new(CType::Void)))).declare("pp"), "void **pp");
        assert_eq!(CType::Array(Box::new(CType::Scalar("uint8_t")), 16).declare("bytes"), "uint8_t bytes[16]");
        assert_eq!(CType::Pointer(Box::new(CType::Struct("Point".into()))).spelling(), "struct Point *");
        assert_eq!(CType::Scalar("double").declare("x"), "double x");
    }

    #[test]
    fn identifiers_exclude_c_words() {
        assert!(is_c_identifier("add_one"));
        assert!(is_c_identifier("_x1"));
        assert!(!is_c_identifier("int"));
        assert!(!is_c_identifier("1x"));
        assert!(!is_c_identifier("a-b"));
        assert!(!is_c_identifier(""));
        assert_eq!(guard_for("my-lib"), "CARROT_MY_LIB_H");
    }

    #[test]
    fn a_header_has_guards_cplusplus_wrapping_structs_and_prototypes() {
        let header = ExportHeader {
            guard: "CARROT_LIB_H".into(),
            constants: vec![ExportConstant { name: "LIB_VERSION".into(), value: "3".into() }],
            structs: vec![point()],
            functions: vec![
                ExportFunction { name: "tick".into(), ret: CType::Void, params: Vec::new() },
                ExportFunction {
                    name: "dist".into(),
                    ret: CType::Scalar("double"),
                    params: vec![("a".into(), CType::Pointer(Box::new(CType::Struct("Point".into()))))],
                },
            ],
        };
        let text = header.render();
        assert!(text.contains("#ifndef CARROT_LIB_H\n#define CARROT_LIB_H\n"), "{text}");
        assert!(text.contains("#ifdef __cplusplus\nextern \"C\" {\n#endif\n"), "{text}");
        assert!(text.contains("#define LIB_VERSION 3\n"), "{text}");
        assert!(
            text.contains("struct Point {\n    int32_t x;\n    int32_t y;\n};\ntypedef struct Point Point;\n"),
            "{text}"
        );
        assert!(text.contains("void tick(void);\n"), "{text}");
        assert!(text.contains("double dist(struct Point *a);\n"), "{text}");
        assert!(text.trim_end().ends_with("#endif /* CARROT_LIB_H */"), "{text}");
    }

    #[test]
    fn a_struct_held_by_value_comes_first() {
        let line = ExportStruct {
            name: "Line".into(),
            fields: vec![("from".into(), CType::Struct("Point".into())), ("to".into(), CType::Struct("Point".into()))],
            opaque: false,
            is_union: false,
            packed: None,
        };
        let header = ExportHeader { guard: "G".into(), structs: vec![line, point()], ..ExportHeader::default() };
        let text = header.render();
        let point_at = text.find("struct Point {").expect("Point is defined");
        let line_at = text.find("struct Line {").expect("Line is defined");
        assert!(point_at < line_at, "{text}");
    }

    #[test]
    fn an_opaque_struct_is_only_declared() {
        let header = ExportHeader {
            guard: "G".into(),
            structs: vec![ExportStruct {
                name: "Handle".into(),
                fields: Vec::new(),
                opaque: true,
                is_union: false,
                packed: None,
            }],
            ..ExportHeader::default()
        };
        let text = header.render();
        assert!(text.contains("struct Handle;\ntypedef struct Handle Handle;\n"), "{text}");
    }
    #[test]
    fn callback_declarators_include_parameters_results_and_arrays() {
        let callback = CType::Function {
            params: vec![CType::Scalar("double")],
            ret: Box::new(CType::Scalar("int32_t")),
            variadic: false,
        };
        assert_eq!(callback.declare("visit"), "int32_t (*visit)(double)");
        assert_eq!(callback.declare("factory(void)"), "int32_t (*factory(void))(double)");
        assert_eq!(CType::Array(Box::new(callback), 4).declare("table"), "int32_t (*table[4])(double)");
    }
}
