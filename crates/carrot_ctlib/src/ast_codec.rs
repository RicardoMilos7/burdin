//! The encoding of a parsed module (`spec/ctlib.md`, CL7): every type of `carrot_syntax::ast`, field by field.
//!
//! A library stores each module's syntax tree, so loading a module does not lex or parse it. Adding a field to an
//! AST type is a compile error here until the field is listed, and changes the encoding, so it must also bump
//! [`crate::format::VERSION`].

use crate::codec::{Context, DResult, Decode, Decoder, Encode, Encoder, Parts};
use crate::{codec_enum, codec_struct};
use carrot_diag::FileId;
use carrot_syntax::ast::*;

/// The encoding of the tree of a module parsed as file `file`.
pub fn encode_file(file: FileId, ast: &File) -> Vec<u8> {
    Encoder::encode::<Tree>(file, ast)
}

/// The tree encoded by [`encode_file`], with its spans in file `file`.
pub fn decode_file(bytes: &[u8], file: FileId) -> DResult<File> {
    Decoder::decode::<Tree>(bytes, file).map(File::from)
}

/// [`decode_file`] for bytes that live for the whole run: the tree stays encoded until it is first read, and each
/// function body in it until that is (`spec/ctlib.md`, CL8). The bytes are a verified library's, so they decode.
pub fn pending_file(bytes: &'static [u8], file: FileId) -> File {
    fn decode(bytes: &'static [u8], file: FileId) -> Tree {
        Decoder::decode_lazy(bytes, file).expect("a library's syntax tree decodes")
    }
    fn items(bytes: &'static [u8], file: FileId) -> (Context, Parts) {
        let mut d = Decoder::new_lazy(bytes, file);
        let items = d.parts().expect("a library's syntax tree starts with its items");
        (d.context(), items)
    }
    fn item_count(bytes: &'static [u8], file: FileId) -> usize {
        items(bytes, file).1.len()
    }
    fn decode_item(bytes: &'static [u8], file: FileId, index: usize) -> Item {
        let (context, items) = items(bytes, file);
        context.read(items.get(index), Item::decode)
    }
    File::pending(PendingFile { bytes, file, decode, item_count, decode_item })
}

/// The items come first, as a list whose parts can be read alone ([`File::item`]).
impl Encode for Tree {
    fn encode(&self, e: &mut Encoder) {
        let Tree { annotations, items, uses, tests, groups, benches, fuzzes, unparsed, bodies } = self;
        e.list(items.len(), |e, i| items[i].encode(e));
        annotations.encode(e);
        uses.encode(e);
        tests.encode(e);
        groups.encode(e);
        benches.encode(e);
        fuzzes.encode(e);
        unparsed.encode(e);
        bodies.encode(e);
    }
}

impl Decode for Tree {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        Ok(Tree {
            items: d.read_list(Item::decode)?,
            annotations: Decode::decode(d)?,
            uses: Decode::decode(d)?,
            tests: Decode::decode(d)?,
            groups: Decode::decode(d)?,
            benches: Decode::decode(d)?,
            fuzzes: Decode::decode(d)?,
            unparsed: Decode::decode(d)?,
            bodies: Decode::decode(d)?,
        })
    }
}

/// A function body is written as a length-prefixed blob, so a lazy reader can step over it.
impl Encode for LazyBlock {
    fn encode(&self, e: &mut Encoder) {
        self.span().encode(e);
        let body = e.apart(|e| self.get().encode(e));
        e.bytes(&body);
    }
}

impl Decode for LazyBlock {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let span = carrot_diag::Span::decode(d)?;
        let bytes = d.bytes()?;
        match d.lazy_slice(bytes) {
            // A body whose spans name files by position needs the list of them, which only this read has.
            _ if !d.files.is_empty() => Ok(LazyBlock::from(d.inner(bytes, Block::decode)?)),
            Some(bytes) => Ok(LazyBlock::pending(PendingBlock { bytes, file: d.file, decode: decode_body }, span)),
            None => Ok(LazyBlock::from(Decoder::decode::<Block>(bytes, d.file)?)),
        }
    }
}

/// Decodes a body left encoded by [`pending_file`]. The bytes are part of a verified library, so a failure is a
/// compiler bug.
fn decode_body(bytes: &'static [u8], file: FileId) -> Block {
    Decoder::decode_lazy(bytes, file).expect("an embedded function body decodes")
}

codec_struct!(Ident { name, span });
codec_struct!(TestDecl { name, name_span, annotations, attrs, legacy_attrs_span, params, func, body_func, span });
codec_struct!(TestGroupDecl { name, name_span, annotations, tests, groups, items, uses, span });
codec_struct!(TestAttr { name, value });
codec_struct!(BenchDecl { name, name_span, func, span });
codec_struct!(FuzzDecl { name, name_span, func, span });
codec_enum!(TestAttrValue { 0 => Int(v), 1 => Str(v) });
codec_enum!(Item {
    0 => Fn(v),
    1 => Extension(v),
    2 => Const(v),
    3 => Struct(v),
    4 => Enum(v),
    5 => ErrorEnum(v),
    6 => TypeAlias(v),
    7 => Impl(v),
    8 => Interface(v),
    9 => Extern(v),
    10 => ExternFn(v),
    11 => ConstAssert(v),
    12 => Annotation(v),
});
codec_struct!(AnnotationDecl { is_priv, is_repeatable, name, targets, requires, conflicts, value, defaults, span });
codec_struct!(Annotation { name, args, span });
codec_struct!(ExtensionDecl { recv, func });
codec_struct!(ExternFnDecl { abi, abi_span, decl });
codec_struct!(UseDecl { is_priv, path, alias, items, span });
codec_struct!(ExternBlock { abi, abi_span, is_priv, decls, span });
codec_struct!(FieldDecl { is_priv, name, ty, annotations });
codec_struct!(StructDecl { is_priv, annotations, name, generics, repr_c, is_union, packed, derives, fields, span });
codec_enum!(VariantKind { 0 => Unit, 1 => Tuple(v), 2 => Struct(v) });
codec_struct!(Variant { annotations, default_span, name, kind });
codec_struct!(EnumDecl { is_priv, annotations, name, generics, derives, variants, span });
codec_struct!(ErrorEnumDecl { is_priv, name, generics, derives, variants, span });
codec_struct!(ErrorVariant { name, kind, from, message, message_span });
codec_struct!(TypeAliasDecl { is_priv, name, generics, ty, span });
codec_struct!(InterfaceDecl { is_priv, annotations, name, generics, requires, associated, methods, span });
codec_struct!(AssocTypeDecl { name, bounds, span });
codec_struct!(AssocBinding { name, ty, span });
codec_struct!(InterfaceFn { decl, has_body });
codec_struct!(ImplBlock { is_unsafe, ty, interface, where_clause, assoc, methods, span });
codec_struct!(ConstDecl { is_priv, kind, name, ty, value, span });
codec_enum!(ConstKind { 0 => Const, 1 => Static, 2 => StaticMut });
codec_enum!(Convention { 0 => Read, 1 => Mut, 2 => Own, 3 => Ref, 4 => RefMut });
codec_struct!(FnDecl {
    is_priv,
    is_unsafe,
    is_blocking,
    name,
    generics,
    params,
    is_vararg,
    ret,
    where_clause,
    body,
    has_body,
    is_const,
    preds,
    annotations,
    span,
});
codec_struct!(GenericParam { name, bounds, const_ty, default, hidden });
codec_struct!(WherePred { ty, bounds });
codec_enum!(ParamKind { 0 => SelfParam, 1 => Named { name, ty } });
codec_struct!(Param { annotations, convention, convention_span, kind, default, span });
codec_struct!(PathSegment { name, args });
codec_enum!(FnKind { 0 => Fn, 1 => FnMut, 2 => FnOnce, 3 => C, 4 => CVariadic });
codec_enum!(TypeKind {
    0 => Path(v),
    1 => Any(v),
    2 => Impl(v),
    3 => Fn { kind, params, ret },
    4 => SelfType,
    5 => Projection(v),
    6 => Unit,
    7 => Tuple(v),
    8 => Array(ty, len),
    9 => Const(v),
    10 => Slice(v),
    11 => Ref { mutable, ty },
    12 => Never,
    13 => Infer,
});
codec_struct!(ProjectionType { self_ty, iface, name });
codec_struct!(Type { kind, span });
codec_struct!(Block { stmts, span });
codec_enum!(Stmt { 0 => Let { pattern, ty, init, else_block, span }, 1 => Expr(v) });
codec_enum!(PatternKind {
    0 => Wild,
    1 => Binding { name, mutable },
    2 => Tuple(v),
    3 => Lit(v),
    4 => Range(lo, hi),
    5 => Path(v),
    6 => TupleStruct(path, elems),
    7 => Struct(path, fields, rest),
    8 => Or(v),
    9 => At(name, pattern),
    10 => ReflectVariant { path, name, binding },
    11 => Rest(v),
    12 => Slice(v),
    13 => Typed { name, ty },
});
codec_enum!(LitPat { 0 => Int { value, negative }, 1 => Char(v), 2 => Str(v), 3 => Bool(v) });
codec_struct!(FieldPat { name, pattern });
codec_struct!(Pattern { kind, span });
codec_enum!(BinOp {
    0 => Or,
    1 => And,
    2 => Eq,
    3 => Ne,
    4 => Lt,
    5 => Gt,
    6 => Le,
    7 => Ge,
    8 => BitOr,
    9 => BitXor,
    10 => BitAnd,
    11 => Shl,
    12 => Shr,
    13 => Add,
    14 => Sub,
    15 => Mul,
    16 => Div,
    17 => Rem,
});
codec_enum!(UnOp { 0 => Neg, 1 => Not, 2 => Deref, 3 => Ref, 4 => RefMut });
codec_struct!(Arg { name, mut_marker, synthetic, mut_span, expr });
codec_enum!(ExprKind {
    0 => Int(v),
    1 => Float(v),
    2 => Char(v),
    3 => Str(v),
    4 => Interp(v),
    5 => Bool(v),
    6 => Unit,
    7 => Name { name, args },
    8 => SelfValue,
    9 => Tuple(v),
    10 => Array(v),
    11 => ArrayRepeat(value, len),
    12 => Block(v),
    13 => UnsafeBlock(v),
    14 => If { cond, then_block, else_expr },
    15 => While { cond, body },
    16 => WhileLet { pattern, scrutinee, body },
    17 => Loop(v),
    18 => For { pattern, iter, mutable, body },
    19 => Return(v),
    20 => Labeled { label, body },
    21 => Break { label, value },
    22 => Continue(v),
    23 => Assign(place, value),
    24 => CompoundAssign(op, place, value),
    25 => Binary(op, lhs, rhs),
    26 => Unary(op, operand),
    27 => Cast(value, ty),
    28 => Range { lo, hi, inclusive },
    29 => OrElse(value, fallback),
    30 => Try(v),
    31 => Field(recv, name),
    32 => DynField(recv, name),
    33 => TypeArgs(recv, args),
    34 => TupleField(recv, index, span),
    35 => Call(callee, args),
    36 => Index(recv, index),
    37 => Match(scrutinee, arms),
    38 => AssertMatches { value, pattern, guard },
    39 => Closure { params, ret, body },
    40 => StructLit(path, args, fields, base),
    41 => Target(v),
    42 => TargetStruct(fields, base),
    43 => IfLet { pattern, scrutinee, then_block, else_expr },
    44 => ReflectLit { ty, name, fields },
    45 => InlineSnapshot(v),
    46 => ConstAssert(v),
    47 => AnnotationValue(v),
});
codec_struct!(ConstAssert { cond, message, span });
codec_enum!(InterpPart { 0 => Lit(v), 1 => Hole(v) });
codec_struct!(Hole { arg, spec, span });
codec_enum!(HoleArg { 0 => Next, 1 => Index(v), 2 => Expr(v) });
codec_enum!(Align { 0 => Default, 1 => Left, 2 => Center, 3 => Right });
codec_enum!(SpecKind { 0 => Display, 1 => Debug, 2 => LowerHex, 3 => UpperHex, 4 => Binary, 5 => Octal });
codec_struct!(FormatSpec { fill, align, plus, alt, zero, width, precision, kind, span });
codec_struct!(ClosureParam { pattern, ty });
codec_struct!(FieldInit { name, value, each });
codec_struct!(EachField { iter, name, span });
codec_struct!(MatchArm { pattern, guard, body, span });
codec_struct!(Expr { kind, span });

#[cfg(test)]
mod tests {
    use super::*;
    use carrot_diag::Diagnostics;
    use std::path::Path;

    fn ct_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                ct_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "ct") {
                out.push(path);
            }
        }
    }

    /// Every `.ct` file of the repository (the conformance suite, `std`, and the official packages) decodes to the
    /// tree the parser gave, spans included, whether or not it parses cleanly.
    #[test]
    fn every_repository_file_round_trips() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        for dir in ["tests", "std/src", "packages"] {
            ct_files(&root.join(dir), &mut files);
        }
        assert!(files.len() > 500, "found only {} files", files.len());
        for path in files {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let mut diags = Diagnostics::default();
            let ast = carrot_syntax::parse(FileId(4), &text, &mut diags);
            let bytes = encode_file(FileId(4), &ast);
            let decoded = decode_file(&bytes, FileId(4)).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!(format!("{decoded:?}"), format!("{ast:?}"), "{}", path.display());
            // Read lazily, the tree is the same once every body is read.
            let leaked: &'static [u8] = Box::leak(bytes.clone().into_boxed_slice());
            let lazy = pending_file(leaked, FileId(4));
            assert_eq!(format!("{lazy:?}"), format!("{ast:?}"), "{}", path.display());
            // Loaded under another file id, every span moves to it.
            let moved = decode_file(&bytes, FileId(7)).unwrap();
            assert_eq!(format!("{moved:?}"), format!("{ast:?}").replace("FileId(4)", "FileId(7)"));
        }
    }

    #[test]
    fn every_truncation_is_an_error() {
        let text = "struct P<T> { x: T }\nP<T> { fn get(self): T { self.x } }\nfn main() { let p = P { x: \"{1 + 2:>4}\" } }\n";
        let mut diags = Diagnostics::default();
        let ast = carrot_syntax::parse(FileId(0), text, &mut diags);
        let bytes = encode_file(FileId(0), &ast);
        for len in 0..bytes.len() {
            assert!(decode_file(&bytes[..len], FileId(0)).is_err(), "length {len}");
        }
    }
}
