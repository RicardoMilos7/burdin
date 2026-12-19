//! Experimental, explicitly selected scalar dev backend (#1486).
//!
//! This is not a replacement for the LLVM backend. Only the closed subset checked by `validate` is emitted;
//! unsupported types/effects fail before writing an object or running code. A JIT invocation must be isolated in a
//! child process: a Carrot panic aborts the process. LLVM remains the default and release backend.

use crate::runtime_abi::{
    INSTALL_STACK_GUARD, PANIC_BOUNDS, PANIC_CONTEXT, PREPARE_PROCESS_IO, PRINT, Parameter, Procedure, panic_snippet,
};
use carrot_diag::{SourceMap, Span};
use carrot_tir::{self as tir, BinOp, Block, Builtin, Expr, ExprKind as K, Function, Pat, Program, Stmt, Ty, UnOp};
use cranelift_codegen::ir::{
    self, AbiParam, InstBuilder, MemFlags, StackSlotData, StackSlotKind, TrapCode, Value, types,
};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{DataDescription, FuncId, Linkage, Module, default_libcall_names};
use cranelift_object::{ObjectBuilder, ObjectModule};
use std::collections::{BTreeSet, VecDeque};
use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub struct CraneliftOptions {
    pub overflow_checks: bool,
    pub debug_assertions: bool,
}

impl Default for CraneliftOptions {
    fn default() -> Self {
        Self { overflow_checks: true, debug_assertions: true }
    }
}

fn native_linux() -> bool {
    cfg!(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))
        && !tir::target::is_cross()
        && tir::target::current().os == tir::target::Os::Linux
}

/// Enables only explicitly selected native Apple objects. Automatic selection, JIT, release, packages,
/// and cross compilation remain outside this preview.
fn native_apple_aot() -> bool {
    cfg!(all(target_os = "macos", any(target_arch = "x86_64", target_arch = "aarch64")))
        && !tir::target::is_cross()
        && tir::target::current().os == tir::target::Os::MacOs
}

/// Native MSVC x64 only: ARM64 COFF PIC GOT relocations are not supported by the pinned object writer.
fn native_windows_aot() -> bool {
    cfg!(all(target_os = "windows", target_arch = "x86_64", target_env = "msvc"))
        && !tir::target::is_cross()
        && tir::target::current().os == tir::target::Os::Windows
}

/// Consult the actual module ISA, also used by the object-only COFF regression on Linux.
fn msvc_x64<M: Module>(module: &M) -> bool {
    module.isa().triple().to_string() == "x86_64-pc-windows-msvc"
}

/// Validates the reachable scalar subset without executing code or touching the requested output.
/// Returns the exact source-function ids that will be compiled, in deterministic order.
pub fn validate(program: &Program, options: &CraneliftOptions) -> Result<Vec<usize>, String> {
    validate_for_runtime(program, options, false)
}

fn validate_for_runtime(
    program: &Program,
    options: &CraneliftOptions,
    canonical_runtime: bool,
) -> Result<Vec<usize>, String> {
    if !native_linux() && !native_apple_aot() && !native_windows_aot() {
        return Err("experimental Cranelift AOT requires native Linux, macOS, or Windows MSVC x64".into());
    }
    if !program.tests.is_empty() || program.fuzz_target.is_some() || !program.benches.is_empty() {
        return Err("Cranelift does not yet support test/bench/fuzz entry points; use LLVM".into());
    }
    if !inert_static_initialization(program) {
        return Err("Cranelift cannot omit this static initializer; use LLVM".into());
    }
    let main = program.main.ok_or("Cranelift needs a program with a main function")?;
    if !program.functions[main.0].params.is_empty() || program.functions[main.0].ret != Ty::Unit {
        return Err("Cranelift currently needs a unit-returning main without parameters".into());
    }
    let mut pending = VecDeque::from([main.0]);
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop_front() {
        if !seen.insert(id) {
            continue;
        }
        let f = &program.functions[id];
        if !f.body_checked || f.symbolic || f.exported || program.signatures[id].track_caller {
            return Err(format!("Cranelift cannot yet compile function `{}`", f.name));
        }
        value_type(program, &f.ret, canonical_runtime)?;
        for &param in &f.params {
            let local = &f.locals[param.0];
            if !packed_sum_param(program, local, canonical_runtime) {
                scalar(&local.ty)?;
            }
        }
        let mut array_bytes = 0;
        for (i, local) in f.locals.iter().enumerate() {
            if canonical_runtime && is_literal_str_local(&f.locals, tir::LocalId(i)) {
                continue;
            }
            if matches!(local.ty, Ty::Array(..)) && !local.by_ref && !local.ref_param {
                let (element, count) = array_layout(&local.ty)?;
                array_bytes += element.bytes() * count;
                if array_bytes > 16_384 {
                    return Err("Cranelift local arrays exceed 16 KiB in one function; use LLVM".into());
                }
            } else {
                if canonical_runtime
                    && small_sum(program, &local.ty).is_some()
                    && !is_small_sum_slot(local)
                    && !packed_sum_param(program, local, canonical_runtime)
                {
                    return Err("Cranelift sum storage must be owned and immutable".into());
                }
                value_type(program, &local.ty, canonical_runtime)?;
            }
        }
        let mut v =
            Validation { program, locals: &f.locals, pending: &mut pending, options, canonical_runtime, error: None };
        tir::visit::Visit::block(&mut v, &f.body);
        if let Some(error) = v.error {
            return Err(format!("Cranelift in `{}`: {error}; use LLVM for this program", f.name));
        }
    }
    Ok(seen.into_iter().collect())
}

/// `carrot_interp` has already evaluated initializers (GL1). It generates a unit function containing one
/// store per static, in order, of the value it materialized (CE3). Check this shape before omitting it;
/// a future startup hook, call, allocation or any other effect must not be silently lost. `Validation`
/// separately rules out observing this storage from every reachable function (including through a ref).
fn inert_static_initialization(program: &Program) -> bool {
    let Some(init) = program.static_init else { return true };
    let Some(f) = program.functions.get(init.0) else { return false };
    if f.name != "static.init"
        || f.exported
        || f.symbolic
        || !f.body_checked
        || f.ret != Ty::Unit
        || !f.params.is_empty()
        || !f.locals.is_empty()
        || f.body.tail.is_some()
    {
        return false;
    }
    let mut statics = program.consts.iter().enumerate().filter(|(index, decl)| {
        decl.kind != tir::ConstKind::Const && !program.extra_consts.get(*index).copied().unwrap_or(false)
    });
    f.body.stmts.iter().all(|stmt| {
        let Stmt::Expr(Expr { kind: K::Assign(place, value), ty: Ty::Unit, .. }) = stmt else { return false };
        let K::Static(id) = place.kind else { return false };
        let Some((index, decl)) = statics.next() else { return false };
        id.0 == index
            && decl.locals.is_empty()
            && place.ty == value.ty
            && value.ty == decl.value.ty
            && inert_static_value(value)
    }) && statics.next().is_none()
}

fn inert_static_value(e: &Expr) -> bool {
    match (&e.ty, &e.kind) {
        (Ty::Unit, K::Unit)
        | (Ty::Bool, K::Bool(_))
        | (Ty::Char, K::Char(_))
        | (Ty::Int(_), K::Int(_))
        | (Ty::Float(_), K::Float(_))
        | (Ty::Str, K::Str(_)) => true,
        (Ty::Array(..), K::Array(items)) | (Ty::Tuple(_), K::Tuple(items)) => items.iter().all(inert_static_value),
        _ => false,
    }
}

fn scalar(ty: &Ty) -> Result<Option<ir::Type>, String> {
    Ok(match ty {
        Ty::Unit | Ty::Never => None,
        Ty::Bool => Some(types::I8),
        Ty::Char => Some(types::I32),
        Ty::Ref { inner, .. } if scalar(inner)?.is_some() => Some(types::I64),
        Ty::Int(i) if i.bits() <= 64 => Some(ir::Type::int(i.bits() as u16).unwrap()),
        Ty::Float(tir::FloatTy::F32) => Some(types::F32),
        Ty::Float(tir::FloatTy::F64) => Some(types::F64),
        _ => return Err(format!("unsupported experimental Cranelift type `{ty}`")),
    })
}

/// The canonical AOT preview supports two narrowly checked Copy sums by private representation,
/// not the platform ABI or LLVM aggregate layout. The language item and fields identify the shape.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SmallSum {
    Result,
    Option,
}

fn small_sum(program: &Program, ty: &Ty) -> Option<SmallSum> {
    let Ty::Enum(reference) = ty else { return None };
    let def = &program.enums[reference.id];
    let [first, second] = def.variants.as_slice() else { return None };
    let [payload] = second.fields.as_slice() else { return None };
    if !def.derives.copy
        || def.drop_method.is_some()
        || second.shape != tir::VariantShape::Tuple
        || payload.ty != Ty::Int(tir::IntTy::I32)
    {
        return None;
    }
    match (def.lang, first.shape, first.fields.as_slice()) {
        (Some(tir::LangItem::Result), tir::VariantShape::Tuple, [unit]) if unit.ty == Ty::Unit => {
            Some(SmallSum::Result)
        }
        (Some(tir::LangItem::Option), tir::VariantShape::Unit, []) => Some(SmallSum::Option),
        _ => None,
    }
}

fn is_small_sum_slot(local: &tir::Local) -> bool {
    !local.by_ref
        && !local.ref_param
        && !local.mutable
        && matches!(local.kind, tir::LocalKind::Owned | tir::LocalKind::OwnParam | tir::LocalKind::Scrutinee)
}

/// Address-passed aggregates in checked LLVM-facing TIR can still have semantic ownership.
/// For these exact Copy sums only, a private Cranelift caller passes the packed value instead,
/// and the callee initializes independent local storage. References never enter this path.
fn packed_sum_param(program: &Program, local: &tir::Local, canonical: bool) -> bool {
    canonical
        && local.kind == tir::LocalKind::OwnParam
        && !local.ref_param
        && !local.mutable
        && small_sum(program, &local.ty).is_some()
}

fn value_type(program: &Program, ty: &Ty, canonical: bool) -> Result<Option<ir::Type>, String> {
    if canonical && small_sum(program, ty).is_some() { Ok(Some(types::I64)) } else { scalar(ty) }
}

/// Local arrays share the scalar's natural alignment and stride. No aggregate convention crosses an ABI;
/// there are no destructors, pointers or references in the cells.
fn array_layout(ty: &Ty) -> Result<(ir::Type, u32), String> {
    let Ty::Array(element, count) = ty else { return Err("Cranelift needs a local fixed array".into()) };
    if !matches!(element.as_ref(), Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_)) {
        return Err("Cranelift local arrays need plain scalar elements".into());
    }
    let element = scalar(element)?.expect("validated scalar array element is stored");
    let count = u32::try_from(*count).unwrap_or(u32::MAX);
    if count == 0 || count > 4096 / element.bytes() {
        return Err("Cranelift local arrays must be nonempty and at most 4 KiB".into());
    }
    Ok((element, count))
}

struct ArrayPlace {
    local: tir::LocalId,
    element_bytes: u32,
    count: u32,
    /// A known in-range literal can use a constant offset without evaluating an index or emitting a branch.
    offset: Option<i32>,
}

fn array_index(base: &Expr, index: &Expr, canonical_bounds: bool) -> Result<ArrayPlace, String> {
    let K::Local(local) = base.kind else { return Err("Cranelift can index only directly named local arrays".into()) };
    let (element, count) = array_layout(&base.ty)?;
    if index.ty != Ty::Int(tir::IntTy::Usize) {
        return Err("Cranelift array indexing requires a checked usize index".into());
    }
    let element_bytes = element.bytes();
    let offset = match index.kind {
        K::Int(index) if (0..i128::from(count)).contains(&index) => Some((index as u32 * element_bytes) as i32),
        _ if canonical_bounds => None,
        K::Int(_) => return Err("Cranelift array index is out of bounds; use LLVM for the normal bounds panic".into()),
        _ => return Err("Cranelift array indices must be integer literals without the canonical bounds runtime".into()),
    };
    Ok(ArrayPlace { local, element_bytes, count, offset })
}

/// A named local whose allocated slot owns all bytes of an array. Distinct slots cannot overlap. Aggregate
/// parameter storage, borrowed aggregate places and non-Copy array elements are outside this subset.
fn is_owned_array_slot(locals: &[tir::Local], id: tir::LocalId, ty: &Ty) -> bool {
    locals.get(id.0).is_some_and(|local| {
        !local.by_ref && !local.ref_param && local.kind == tir::LocalKind::Owned && local.ty == *ty
    })
}

/// The view itself is Copy; the bytes are read-only object data, not a local/heap borrow. This does
/// not admit references to the view, mutable places, arguments, or return values.
fn is_literal_str_local(locals: &[tir::Local], id: tir::LocalId) -> bool {
    locals.get(id.0).is_some_and(|local| {
        local.ty == Ty::Str
            && !local.mutable
            && !local.by_ref
            && !local.ref_param
            && local.kind == tir::LocalKind::Owned
    })
}

struct Validation<'a> {
    program: &'a Program,
    locals: &'a [tir::Local],
    pending: &'a mut VecDeque<usize>,
    options: &'a CraneliftOptions,
    canonical_runtime: bool,
    error: Option<String>,
}

impl Validation<'_> {
    fn has_small_sum(&self, ty: &Ty) -> bool {
        self.canonical_runtime && small_sum(self.program, ty).is_some()
    }

    fn small_sum_match(&mut self, value: &Expr, arms: &[tir::Arm]) -> bool {
        let [first, second] = arms else { return false };
        if first.guard.is_some() || second.guard.is_some() {
            return false;
        }
        let (Pat::Variant(a, _), Pat::Variant(b, _)) = (&first.pat, &second.pat) else { return false };
        if !matches!((*a, *b), (0, 1) | (1, 0)) {
            return false;
        }
        for arm in arms {
            let Pat::Variant(index, fields) = &arm.pat else { unreachable!() };
            match (*index, fields.as_slice()) {
                (0, []) if small_sum(self.program, &value.ty) == Some(SmallSum::Option) => {}
                (0, [Pat::Wild]) if small_sum(self.program, &value.ty) == Some(SmallSum::Result) => {}
                (1, [Pat::Wild]) => {}
                (index, [Pat::Binding(id, tir::BindMode::Move | tir::BindMode::Copy)])
                    if self.locals.get(id.0).is_some_and(|local| {
                        let payload = if index == 0 && small_sum(self.program, &value.ty) == Some(SmallSum::Result) {
                            Some(Ty::Unit)
                        } else if index == 1 {
                            Some(Ty::Int(tir::IntTy::I32))
                        } else {
                            None
                        };
                        payload.as_ref() == Some(&local.ty)
                            && local.kind == tir::LocalKind::Owned
                            && !local.by_ref
                            && !local.ref_param
                    }) => {}
                _ => return false,
            }
        }
        tir::visit::Visit::expr(self, value);
        for arm in arms {
            tir::visit::Visit::expr(self, &arm.body);
        }
        true
    }

    fn is_literal_str_view(&self, e: &Expr) -> bool {
        e.ty == Ty::Str
            && (matches!(e.kind, K::Str(_))
                || (self.canonical_runtime && matches!(e.kind, K::Local(id) if is_literal_str_local(self.locals, id))))
    }
}
impl tir::visit::Visit for Validation<'_> {
    fn block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            match stmt {
                Stmt::Let(pattern, init, otherwise) => {
                    if self.canonical_runtime && init.ty == Ty::Str {
                        if !matches!(pattern, Pat::Binding(id, tir::BindMode::Copy)
                            if is_literal_str_local(self.locals, *id))
                            || otherwise.is_some()
                            || !self.is_literal_str_view(init)
                        {
                            self.error = Some("Cranelift str views must be immutable locals initialized from a literal or another such local".into());
                        }
                    } else if self.has_small_sum(&init.ty) {
                        if !matches!(pattern, Pat::Binding(id, tir::BindMode::Move | tir::BindMode::Copy)
                            if self.locals.get(id.0).is_some_and(|local| local.ty == init.ty && is_small_sum_slot(local)))
                            || otherwise.is_some()
                        {
                            self.error = Some("Cranelift sum requires a simple owned immutable binding".into());
                            return;
                        }
                        self.expr(init);
                    } else if let Ty::Array(element, _) = &init.ty {
                        let item_count = array_layout(&init.ty).map(|(_, count)| count as usize);
                        match (pattern, &init.kind, otherwise, item_count) {
                            (Pat::Binding(..), K::Array(items), None, Ok(count))
                                if items.len() == count && items.iter().all(|item| item.ty == **element) =>
                            {
                                for item in items {
                                    self.expr(item);
                                }
                            }
                            (Pat::Binding(dest, tir::BindMode::Copy), K::Local(src), None, Ok(_))
                                if is_owned_array_slot(self.locals, *dest, &init.ty)
                                    && is_owned_array_slot(self.locals, *src, &init.ty) => {}
                            _ => {
                                self.error = Some(
                                    "Cranelift arrays require a named local initialized with a scalar list literal or copied from a same-type local"
                                        .into(),
                                );
                                return;
                            }
                        }
                    } else {
                        self.expr(init);
                        self.pat(pattern);
                        if let Some(otherwise) = otherwise {
                            self.block(otherwise);
                        }
                    }
                }
                Stmt::Expr(e) => self.expr(e),
            }
            if self.error.is_some() {
                return;
            }
        }
        if let Some(tail) = &block.tail {
            self.expr(tail);
        }
    }

    fn pat(&mut self, p: &Pat) {
        match p {
            Pat::Wild | Pat::Binding(..) => {}
            _ => self.error = Some("only simple local bindings are supported".into()),
        }
    }
    fn expr(&mut self, e: &Expr) {
        if self.error.is_some() {
            return;
        }
        let accesses_static = match &e.kind {
            K::Static(_) => true,
            K::Assign(place, _) | K::CompoundAssign(_, place, _) => matches!(place.kind, K::Static(_)),
            _ => false,
        };
        if accesses_static {
            self.error = Some("static storage is not supported".into());
            return;
        }
        if let K::Assign(place, value) = &e.kind
            && matches!(place.ty, Ty::Array(..))
        {
            let valid = matches!((&place.kind, &value.kind), (K::Local(dest), K::Local(src))
                if place.ty == value.ty && is_owned_array_slot(self.locals, *dest, &place.ty)
                    && is_owned_array_slot(self.locals, *src, &value.ty));
            if !valid || array_layout(&place.ty).is_err() {
                self.error = Some("Cranelift array assignment needs two same-type named local arrays".into());
            }
            return;
        }
        // Output can consume this process-local ptr/len pair. Panic/assertion stay literal-only, and
        // scalar validation rejects all other attempted uses of a str expression.
        match &e.kind {
            K::Builtin(b, args)
                if matches!(
                    b,
                    Builtin::Print | Builtin::Println | Builtin::Eprint | Builtin::Eprintln | Builtin::Panic
                ) =>
            {
                if args.len() != 1
                    || !self.is_literal_str_view(&args[0])
                    || (*b == Builtin::Panic && !matches!(args[0].kind, K::Str(_)))
                {
                    self.error = Some(if self.canonical_runtime && *b != Builtin::Panic {
                        "output requires a literal string or an immutable literal-backed str local".into()
                    } else {
                        "output and panic currently require one literal string".into()
                    });
                }
                return;
            }
            _ => {}
        }
        if let K::Index(base, index) = &e.kind {
            match array_index(base, index, self.canonical_runtime) {
                Ok(place) if place.offset.is_none() => self.expr(index),
                Ok(_) => {}
                Err(error) => self.error = Some(error),
            }
            return;
        }
        if let K::Match(value, arms) = &e.kind
            && self.has_small_sum(&value.ty)
        {
            if scalar(&e.ty).is_err() || !self.small_sum_match(value, arms) {
                self.error = Some("Cranelift sum match requires unguarded variant arms with simple owned bindings and a scalar result".into());
            }
            return;
        }
        if self.has_small_sum(&e.ty) {
            match &e.kind {
                K::Variant(index, items) => {
                    match (small_sum(self.program, &e.ty), *index, items.as_slice()) {
                        (Some(SmallSum::Option), 0, []) => {}
                        (Some(SmallSum::Result), 0, [(0, payload)]) if payload.ty == Ty::Unit => self.expr(payload),
                        (Some(_), 1, [(0, payload)]) if payload.ty == Ty::Int(tir::IntTy::I32) => self.expr(payload),
                        _ => self.error = Some("unsupported Cranelift sum payload shape".into()),
                    }
                    return;
                }
                K::Local(_) | K::Call(..) | K::Block(_) | K::If(..) => {}
                _ => {
                    self.error = Some("unsupported Cranelift sum value operation".into());
                    return;
                }
            }
        } else if let Err(error) = scalar(&e.ty) {
            self.error = Some(error);
            return;
        }
        if match &e.kind {
            K::Assign(a, b) | K::CompoundAssign(_, a, b) | K::Binary(_, a, b) => {
                self.has_small_sum(&a.ty) || self.has_small_sum(&b.ty)
            }
            K::Unary(_, a) => self.has_small_sum(&a.ty),
            K::Builtin(Builtin::Assertion(_), args) => args.iter().any(|arg| self.has_small_sum(&arg.ty)),
            _ => false,
        } {
            self.error = Some("Cranelift sum is not a scalar operator operand or mutable place".into());
            return;
        }
        match &e.kind {
            K::Unit
            | K::Bool(_)
            | K::Char(_)
            | K::Int(_)
            | K::Float(_)
            | K::Local(_)
            | K::Block(_)
            | K::If(..)
            | K::While(..)
            | K::Loop(_)
            | K::Return(_)
            | K::Continue(None) => {}
            K::Break { label: None, value: None } => {}
            K::Call(f, _, _) => self.pending.push_back(f.0),
            K::Assign(place, _) | K::CompoundAssign(_, place, _)
                if matches!(place.kind, K::Local(_) | K::DerefRef(_) | K::Index(..)) => {}
            K::Binary(op, a, _)
                if matches!(a.ty, Ty::Float(_))
                    && matches!(
                        op,
                        BinOp::Rem | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr
                    ) =>
            {
                self.error = Some("this floating-point operator is not supported".into());
                return;
            }
            K::Binary(..) | K::Unary(..) | K::DerefRef(_) | K::Ref { .. } => {}
            K::Cast(a) if matches!(a.ty, Ty::Int(_)) && matches!(e.ty, Ty::Int(_)) => {}
            K::Builtin(Builtin::Assertion(kind), args) => {
                if kind.is_debug() && !self.options.debug_assertions {
                    return;
                }
                let expected = if kind.compares_values() { 2 } else { 1 };
                if !(args.len() == expected || (args.len() == expected + 1 && matches!(args[expected].kind, K::Str(_))))
                {
                    self.error = Some("assertion messages must be literal strings".into());
                    return;
                }
                for arg in &args[..expected] {
                    self.expr(arg);
                }
                return;
            }
            _ => {
                self.error = Some(format!("unsupported expression at byte {}", e.span.lo));
                return;
            }
        }
        tir::visit::walk_expr(self, e);
    }
}

/// A separate gate preserves existing runtime semantics for automatic AOT use. A program outside this gate
/// can still explicitly use the experimental backend; the driver otherwise feeds the same TIR to LLVM.
fn check_automatic(program: &Program, options: &CraneliftOptions, ids: &[usize]) -> Result<(), String> {
    let root = program.main.expect("validated program entry").0;
    let main = &program.functions[root].body;
    let final_expr = main.tail.as_deref().or_else(|| match main.stmts.last()? {
        Stmt::Expr(e) => Some(e),
        Stmt::Let(..) => None,
    });
    let mut calls = std::collections::BTreeMap::new();
    for &id in ids {
        let f = &program.functions[id];
        if f.locals.iter().any(|local| matches!(local.ty, Ty::Array(..))) {
            return Err("local arrays currently require explicit Cranelift selection".into());
        }
        let mut check = Automatic {
            options,
            final_expr: if id == root { final_expr } else { None },
            nodes: 0,
            calls: Vec::new(),
            declined: false,
        };
        tir::visit::Visit::block(&mut check, &f.body);
        if check.declined || f.locals.len() > 128 {
            return Err("LLVM preserves this program's runtime behaviour".into());
        }
        calls.insert(id, check.calls);
    }
    // Bound generated call-stack depth as well as local count and per-function expression count. Recursive
    // or very deep acyclic call chains need LLVM's stack-overflow handling.
    fn bounded(
        function: usize,
        remaining: usize,
        calls: &std::collections::BTreeMap<usize, Vec<usize>>,
        checked: &mut BTreeSet<(usize, usize)>,
    ) -> bool {
        remaining > 0
            && (!checked.insert((function, remaining))
                || calls[&function].iter().all(|&callee| bounded(callee, remaining - 1, calls, checked)))
    }
    if !bounded(root, 32, &calls, &mut BTreeSet::new()) {
        return Err("LLVM preserves recursive or deep calls".into());
    }
    Ok(())
}

struct Automatic<'a> {
    options: &'a CraneliftOptions,
    final_expr: Option<&'a Expr>,
    nodes: usize,
    calls: Vec<usize>,
    declined: bool,
}
impl tir::visit::Visit for Automatic<'_> {
    fn expr(&mut self, e: &Expr) {
        if self.declined {
            return;
        }
        self.nodes += 1;
        self.declined = self.nodes > 256
            || match &e.kind {
                // Checked integer operations whose failure paths differ take LLVM, even if a particular input
                // would happen not to overflow. Bitwise/comparison operations and floating point remain eligible.
                K::Binary(op, a, _) | K::CompoundAssign(op, a, _) if matches!(a.ty, Ty::Int(_)) => match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul => self.options.overflow_checks,
                    BinOp::Div | BinOp::Rem | BinOp::Shl | BinOp::Shr => true,
                    _ => false,
                },
                K::Unary(UnOp::Neg, a) if matches!(a.ty, Ty::Int(_)) => self.options.overflow_checks,
                K::Builtin(Builtin::Println, _) => !self.final_expr.is_some_and(|last| std::ptr::eq(last, e)),
                K::Builtin(Builtin::Assertion(kind), _) if kind.is_debug() && !self.options.debug_assertions => return,
                K::Builtin(..) => true,
                K::Call(id, ..) => {
                    self.calls.push(id.0);
                    false
                }
                _ => false,
            };
        if !self.declined {
            tir::visit::walk_expr(self, e);
        }
    }
}

#[derive(Clone, Copy)]
enum Output {
    Object,
    Jit,
}

fn object_flags(output: Output, windows: bool) -> Result<settings::Flags, String> {
    let mut flags = settings::builder();
    flags.set("opt_level", "none").map_err(|e| e.to_string())?;
    // Objects use PIC to work with the system linker's PIE default. The Cranelift JIT resolves its own
    // relocations and requires non-PIC code (`JITBuilder::new` uses the same setting).
    let is_pic = match output {
        Output::Object => "true",
        Output::Jit => "false",
    };
    flags.set("is_pic", is_pic).map_err(|e| e.to_string())?;
    flags.set("use_colocated_libcalls", "false").map_err(|e| e.to_string())?;
    if windows {
        // Probe each skipped guard page without adding an unresolved __cranelift_probestack runtime import.
        flags.set("enable_probestack", "true").map_err(|e| e.to_string())?;
        flags.set("probestack_strategy", "inline").map_err(|e| e.to_string())?;
    }
    Ok(settings::Flags::new(flags))
}

fn native_isa(output: Output) -> Result<cranelift_codegen::isa::OwnedTargetIsa, String> {
    // A cached or copied object must not assume this machine's optional SIMD features. JIT code never leaves it.
    let isa = cranelift_native::builder_with_options(matches!(output, Output::Jit))
        .map_err(str::to_string)?
        .finish(object_flags(output, native_windows_aot())?)
        .map_err(|e| e.to_string())?;
    if isa.frontend_config().pointer_type() != types::I64 {
        return Err("Cranelift host ISA does not match the checked 64-bit target".into());
    }
    if matches!(output, Output::Object) && (native_apple_aot() || native_windows_aot()) {
        let target = tir::target::current().triple();
        if isa.triple().to_string() != target {
            return Err(format!("Cranelift host ISA `{}` does not match the Carrot target `{target}`", isa.triple()));
        }
    }
    Ok(isa)
}

/// Emits a real Cranelift object (not LLVM fallback). No object is written if validation/lowering fails.
pub fn emit_object(
    program: &Program,
    sources: &SourceMap,
    output: &Path,
    options: &CraneliftOptions,
) -> Result<(), String> {
    let ids = validate(program, options)?;
    emit_validated_object(program, sources, output, options, &ids, false)
}

/// The default may select Cranelift only where its current runtime subset cannot change observable behaviour.
/// Unlike `emit_object`, this excludes possible arithmetic/explicit panics, deep or recursive calls, and all
/// output except one terminal literal line, since stdout buffering and panic backtraces otherwise differ.
pub fn emit_automatic_object(
    program: &Program,
    sources: &SourceMap,
    output: &Path,
    options: &CraneliftOptions,
) -> Result<(), String> {
    if !native_linux() {
        return Err("automatic experimental Cranelift AOT requires native Linux".into());
    }
    let ids = validate(program, options)?;
    check_automatic(program, options, &ids)?;
    emit_validated_object(program, sources, output, options, &ids, false)
}

/// Private AOT probe: code for this checked program is produced only by Cranelift. Its small canonical
/// process runtime is generated separately by the existing LLVM runtime emitter and must be linked beside it.
/// No runtime/ABI smoke result should be treated as full Cranelift migration or backtrace parity.
pub fn emit_canonical_process_objects(
    program: &Program,
    sources: &SourceMap,
    object: &Path,
    support: &Path,
    options: &CraneliftOptions,
) -> Result<(), String> {
    let linux_gnu_x64 = native_linux() && cfg!(all(target_arch = "x86_64", target_env = "gnu"));
    if !(linux_gnu_x64 || native_apple_aot() || native_windows_aot()) || object == support {
        return Err(
            "the private Cranelift runtime probe requires native Linux GNU x86-64, macOS x86-64/ARM64, or Windows MSVC x64 and separate object paths"
                .into(),
        );
    }
    let target = tir::target::current();
    let ids = validate_for_runtime(program, options, true)?;
    emit_validated_object(program, sources, object, options, &ids, true)?;
    emit_runtime_support(support, target)
}

fn emit_runtime_support(path: &Path, target: tir::target::Target) -> Result<(), String> {
    use inkwell::{context::Context, passes::PassBuilderOptions, targets::FileType};
    let machine = crate::target_machine(crate::OptLevel::None)?;
    let cx = Context::create();
    let module = cx.create_module("carrot-cranelift-process-runtime");
    let data = machine.get_target_data();
    let triple = machine.get_triple();
    if target.os == tir::target::Os::Windows
        && !triple
            .as_str()
            .to_bytes()
            .strip_prefix(b"x86_64-pc-windows-msvc")
            .is_some_and(|version| version.first().is_none_or(u8::is_ascii_digit))
    {
        return Err(
            "the LLVM process-runtime support target does not match the Cranelift Windows MSVC x64 object".into()
        );
    }
    module.set_triple(&triple);
    module.set_data_layout(&data.get_data_layout());
    crate::runtime::generate_aot_process_support(&cx, &module, cx.ptr_sized_int_type(&data, None), target)?;
    crate::add_unwind_tables(&module, false);
    module.verify().map_err(|e| e.to_string())?;
    module.run_passes("globaldce", &machine, PassBuilderOptions::create()).map_err(|e| e.to_string())?;
    machine.write_to_file(&module, FileType::Object, path).map_err(|e| e.to_string())
}

fn emit_validated_object(
    program: &Program,
    sources: &SourceMap,
    output: &Path,
    options: &CraneliftOptions,
    ids: &[usize],
    canonical_runtime: bool,
) -> Result<(), String> {
    let builder = ObjectBuilder::new(native_isa(Output::Object)?, "carrot-cranelift", default_libcall_names())
        .map_err(|e| e.to_string())?;
    let mut module = ObjectModule::new(builder);
    compile(program, sources, options, ids, &mut module, canonical_runtime, Output::Object)?;
    let bytes = module.finish().emit().map_err(|e| e.to_string())?;
    std::fs::write(output, bytes).map_err(|e| format!("cannot write `{}`: {e}", output.display()))
}

/// Runs a validated program in the calling process. **Call only in an isolated launcher child**, never in the
/// compiler/daemon itself: a program panic aborts this process. No system linker or object file is used.
///
/// # Safety
/// `program` must be produced by the checked Carrot front end, including memory checks and const evaluation.
/// The backend subset validator does not replace those checks. Use an isolated child for code that can panic.
pub unsafe fn run_jit(program: &Program, sources: &SourceMap, options: &CraneliftOptions) -> Result<i32, String> {
    if !native_linux() {
        return Err("experimental Cranelift JIT requires native Linux".into());
    }
    let ids = validate(program, options)?;
    let mut builder = JITBuilder::with_isa(native_isa(Output::Jit)?, default_libcall_names());
    builder.symbol("write", libc::write as *const u8);
    builder.symbol("abort", libc::abort as *const u8);
    builder.symbol("memcpy", libc::memcpy as *const u8);
    let mut module = JITModule::new(builder);
    let entry = compile(program, sources, options, &ids, &mut module, false, Output::Jit)?;
    module.finalize_definitions().map_err(|e| e.to_string())?;
    let address = module.get_finalized_function(entry);
    // The backend owns both declaration and definition of this exact no-argument, i32-returning entry ABI.
    let entry: extern "C" fn() -> i32 = unsafe { std::mem::transmute(address) };
    let status = entry();
    // The generated function has returned; no pointer escapes and no generated frame remains live.
    unsafe {
        module.free_memory();
    }
    Ok(status)
}

fn signature<M: Module>(module: &M, program: &Program, f: &Function, canonical: bool) -> Result<ir::Signature, String> {
    let mut sig = module.make_signature();
    for id in &f.params {
        let local = &f.locals[id.0];
        if packed_sum_param(program, local, canonical) {
            sig.params.push(AbiParam::new(types::I64));
        } else if local.by_ref {
            sig.params.push(AbiParam::new(module.target_config().pointer_type()));
        } else if let Some(ty) = scalar(&local.ty)? {
            sig.params.push(AbiParam::new(ty));
        }
    }
    if let Some(ty) = value_type(program, &f.ret, canonical)? {
        sig.returns.push(AbiParam::new(ty));
    }
    Ok(sig)
}

#[derive(Clone, Copy)]
enum RuntimeCalls {
    Scalar { write: FuncId, abort: FuncId },
    Canonical { prepare: FuncId, install_stack_guard: FuncId, print: FuncId, panic: FuncId, bounds: FuncId },
}

fn import_procedure<M: Module, const N: usize>(module: &mut M, procedure: &Procedure<N>) -> Result<FuncId, String> {
    let mut sig = module.make_signature();
    let word = module.target_config().pointer_type();
    sig.params = procedure
        .params
        .map(|p| {
            AbiParam::new(match p {
                Parameter::I32 => types::I32,
                Parameter::I64 => types::I64,
                Parameter::Ptr | Parameter::Usize => word,
            })
        })
        .into();
    module.declare_function(procedure.name, Linkage::Import, &sig).map_err(|e| e.to_string())
}

fn compile<M: Module>(
    program: &Program,
    sources: &SourceMap,
    options: &CraneliftOptions,
    ids: &[usize],
    module: &mut M,
    canonical_runtime: bool,
    output: Output,
) -> Result<FuncId, String> {
    let ptr = module.target_config().pointer_type();
    let runtime = if canonical_runtime {
        RuntimeCalls::Canonical {
            prepare: import_procedure(module, &PREPARE_PROCESS_IO)?,
            install_stack_guard: import_procedure(module, &INSTALL_STACK_GUARD)?,
            print: import_procedure(module, &PRINT)?,
            panic: import_procedure(module, &PANIC_CONTEXT)?,
            bounds: import_procedure(module, &PANIC_BOUNDS)?,
        }
    } else {
        // Linux and Darwin use the same POSIX int/ptr/size_t -> ssize_t signature. Use the host
        // C convention and the unmangled spelling; the Mach-O object writer prefixes global names.
        let windows = msvc_x64(module);
        let raw_count = if windows { types::I32 } else { ptr };
        let mut write_sig = module.make_signature();
        write_sig.params = vec![AbiParam::new(types::I32), AbiParam::new(ptr), AbiParam::new(raw_count)];
        write_sig.returns.push(AbiParam::new(raw_count));
        let symbol = if windows { "_write" } else { "write" };
        let raw_write = module.declare_function(symbol, Linkage::Import, &write_sig).map_err(|e| e.to_string())?;
        let write = define_write_all(module, raw_write)?;
        let abort =
            module.declare_function("abort", Linkage::Import, &module.make_signature()).map_err(|e| e.to_string())?;
        let abort = if windows { define_windows_abort(module, abort)? } else { abort };
        RuntimeCalls::Scalar { write, abort }
    };
    let mut functions = vec![None; program.functions.len()];
    for &id in ids {
        functions[id] = Some(
            module
                .declare_function(
                    &format!("carrot.{}", program.functions[id].name),
                    Linkage::Local,
                    &signature(module, program, &program.functions[id], canonical_runtime)?,
                )
                .map_err(|e| e.to_string())?,
        );
    }
    let mut context = module.make_context();
    let mut front = FunctionBuilderContext::new();
    let mut data_index = 0;
    for &id in ids {
        let f = &program.functions[id];
        context.func.signature = signature(module, program, f, canonical_runtime)?;
        let mut builder = FunctionBuilder::new(&mut context.func, &mut front);
        let entry = builder.create_block();
        builder.append_block_params_for_function_params(entry);
        builder.switch_to_block(entry);
        let mut locals = vec![None; f.locals.len()];
        let mut literal_str_views = Vec::new();
        for (i, local) in f.locals.iter().enumerate() {
            if local.by_ref && !packed_sum_param(program, local, canonical_runtime) {
                continue;
            }
            if matches!(local.ty, Ty::Array(..)) {
                let (element, count) = array_layout(&local.ty)?;
                let size = element.bytes();
                let slot = builder.create_sized_stack_slot(StackSlotData::new(
                    StackSlotKind::ExplicitSlot,
                    size * count,
                    size.trailing_zeros() as u8,
                ));
                locals[i] = Some(builder.ins().stack_addr(ptr, slot, 0));
            } else if canonical_runtime && local.ty == Ty::Str {
                // Immutable views use an SSA pair, with no stack slot or extra work for scalar-only functions.
                if literal_str_views.is_empty() {
                    literal_str_views.resize(f.locals.len(), None);
                }
            } else if let Some(ty) = value_type(program, &local.ty, canonical_runtime)? {
                locals[i] = Some(scalar_slot(&mut builder, ptr, ty));
            }
        }
        let mut index = 0;
        for local in &f.params {
            let l = &f.locals[local.0];
            let packed = packed_sum_param(program, l, canonical_runtime);
            if l.by_ref && !packed {
                locals[local.0] = Some(builder.block_params(entry)[index]);
                index += 1;
            } else if packed || scalar(&l.ty)?.is_some() {
                let value = builder.block_params(entry)[index];
                index += 1;
                builder.ins().store(MemFlags::trusted(), value, locals[local.0].unwrap(), 0);
            }
        }
        let mut emit = Emitter {
            builder,
            module,
            program,
            sources,
            options,
            functions: &functions,
            locals,
            literal_str_views,
            loops: Vec::new(),
            ended: false,
            runtime,
            data_index: &mut data_index,
        };
        let value = emit.block(&f.body)?;
        if !emit.ended {
            emit.builder.ins().return_(&value.into_iter().collect::<Vec<_>>());
        }
        emit.builder.seal_all_blocks();
        emit.builder.finalize();
        module.define_function(functions[id].unwrap(), &mut context).map_err(|e| e.to_string())?;
        module.clear_context(&mut context);
    }
    let mut sig = module.make_signature();
    // Native Apple and Windows CRTs supply argc/argv; the bare preview cannot observe them.
    let native_crt = matches!(output, Output::Object)
        && (module.isa().triple().operating_system.is_like_darwin() || msvc_x64(module));
    if canonical_runtime || native_crt {
        sig.params.extend([AbiParam::new(types::I32), AbiParam::new(ptr)]);
    }
    sig.returns.push(AbiParam::new(types::I32));
    let entry = module.declare_function("main", Linkage::Export, &sig).map_err(|e| e.to_string())?;
    context.func.signature = sig;
    let mut b = FunctionBuilder::new(&mut context.func, &mut front);
    let block = b.create_block();
    b.append_block_params_for_function_params(block);
    b.switch_to_block(block);
    if !canonical_runtime && msvc_x64(module) {
        // Bare mode initializes binary descriptors here; canonical mode uses the shared prepare procedure.
        let mut setmode_sig = module.make_signature();
        setmode_sig.params = vec![AbiParam::new(types::I32), AbiParam::new(types::I32)];
        setmode_sig.returns.push(AbiParam::new(types::I32));
        let id = module.declare_function("_setmode", Linkage::Import, &setmode_sig).map_err(|e| e.to_string())?;
        let setmode = module.declare_func_in_func(id, b.func);
        let binary = b.ins().iconst(types::I32, 0x8000);
        for fd in 0..3 {
            let fd = b.ins().iconst(types::I32, fd);
            b.ins().call(setmode, &[fd, binary]);
        }
    }
    if let RuntimeCalls::Canonical { prepare, install_stack_guard, .. } = runtime {
        let [argc, argv] = [b.block_params(block)[0], b.block_params(block)[1]];
        let prepare = module.declare_func_in_func(prepare, b.func);
        b.ins().call(prepare, &[argc, argv]);
        let guard = module.declare_func_in_func(install_stack_guard, b.func);
        b.ins().call(guard, &[]);
    }
    let main = module.declare_func_in_func(functions[program.main.unwrap().0].unwrap(), b.func);
    b.ins().call(main, &[]);
    let zero = b.ins().iconst(types::I32, 0);
    b.ins().return_(&[zero]);
    b.seal_all_blocks();
    b.finalize();
    module.define_function(entry, &mut context).map_err(|e| e.to_string())?;
    Ok(entry)
}

/// The same write-all contract as the LLVM runtime: bounded chunks, retry positive short writes, stop on a
/// non-positive result. Do not retry every failure forever (a closed descriptor must terminate the loop).
fn define_write_all<M: Module>(module: &mut M, raw_write: FuncId) -> Result<FuncId, String> {
    let ptr = module.target_config().pointer_type();
    let mut signature = module.make_signature();
    signature.params = vec![AbiParam::new(types::I32), AbiParam::new(ptr), AbiParam::new(ptr)];
    let function =
        module.declare_function("carrot.cranelift.write_all", Linkage::Local, &signature).map_err(|e| e.to_string())?;
    let mut context = module.make_context();
    context.func.signature = signature;
    let mut front = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut context.func, &mut front);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let fd = b.block_params(entry)[0];
    let start = b.block_params(entry)[1];
    let length = b.block_params(entry)[2];
    let head = b.create_block();
    let body = b.create_block();
    let next = b.create_block();
    let done = b.create_block();
    b.append_block_param(head, ptr);
    b.append_block_param(head, ptr);
    b.ins().jump(head, &[start.into(), length.into()]);
    b.switch_to_block(head);
    let address = b.block_params(head)[0];
    let remaining = b.block_params(head)[1];
    b.ins().brif(remaining, body, &[], done, &[]);
    b.switch_to_block(body);
    let maximum = b.ins().iconst(ptr, 0x4000_0000);
    let too_large = b.ins().icmp(ir::condcodes::IntCC::UnsignedGreaterThan, remaining, maximum);
    let count = b.ins().select(too_large, maximum, remaining);
    let raw = module.declare_func_in_func(raw_write, b.func);
    // MSVC _write takes a 32-bit count and returns signed 32-bit progress, not ssize_t.
    let argument = if msvc_x64(module) { b.ins().ireduce(types::I32, count) } else { count };
    let call = b.ins().call(raw, &[fd, address, argument]);
    let written = b.inst_results(call)[0];
    let written = if msvc_x64(module) { b.ins().sextend(ptr, written) } else { written };
    let progress = b.ins().icmp_imm(ir::condcodes::IntCC::SignedGreaterThan, written, 0);
    b.ins().brif(progress, next, &[], done, &[]);
    b.switch_to_block(next);
    let address = b.ins().iadd(address, written);
    let remaining = b.ins().isub(remaining, written);
    b.ins().jump(head, &[address.into(), remaining.into()]);
    b.switch_to_block(done);
    b.ins().return_(&[]);
    b.seal_all_blocks();
    b.finalize();
    module.define_function(function, &mut context).map_err(|e| e.to_string())?;
    Ok(function)
}

/// Avoid the CRT report-fault dialog and duplicate abort text, as the ordinary runtime does before abort.
fn define_windows_abort<M: Module>(module: &mut M, abort: FuncId) -> Result<FuncId, String> {
    let mut sig = module.make_signature();
    sig.params = vec![AbiParam::new(types::I32), AbiParam::new(types::I32)];
    sig.returns.push(AbiParam::new(types::I32));
    let behavior = module.declare_function("_set_abort_behavior", Linkage::Import, &sig).map_err(|e| e.to_string())?;
    let signature = module.make_signature();
    let id =
        module.declare_function("carrot.cranelift.abort", Linkage::Local, &signature).map_err(|e| e.to_string())?;
    let mut context = module.make_context();
    context.func.signature = signature;
    let mut front = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut context.func, &mut front);
    let entry = b.create_block();
    b.switch_to_block(entry);
    let zero = b.ins().iconst(types::I32, 0);
    let mask = b.ins().iconst(types::I32, 3);
    let behavior = module.declare_func_in_func(behavior, b.func);
    b.ins().call(behavior, &[zero, mask]);
    let abort = module.declare_func_in_func(abort, b.func);
    b.ins().call(abort, &[]);
    b.ins().trap(TrapCode::unwrap_user(1));
    b.seal_all_blocks();
    b.finalize();
    module.define_function(id, &mut context).map_err(|e| e.to_string())?;
    Ok(id)
}

fn scalar_slot(builder: &mut FunctionBuilder<'_>, pointer: ir::Type, ty: ir::Type) -> Value {
    let size = ty.bytes();
    let slot = builder.create_sized_stack_slot(StackSlotData::new(
        StackSlotKind::ExplicitSlot,
        size,
        size.trailing_zeros() as u8,
    ));
    builder.ins().stack_addr(pointer, slot, 0)
}

struct Emitter<'a, 'b, M: Module> {
    builder: FunctionBuilder<'a>,
    module: &'b mut M,
    program: &'b Program,
    sources: &'b SourceMap,
    options: &'b CraneliftOptions,
    functions: &'b [Option<FuncId>],
    locals: Vec<Option<Value>>,
    literal_str_views: Vec<Option<[Value; 2]>>,
    loops: Vec<(ir::Block, ir::Block)>,
    ended: bool,
    runtime: RuntimeCalls,
    data_index: &'b mut usize,
}
impl<M: Module> Emitter<'_, '_, M> {
    fn block(&mut self, block: &Block) -> Result<Option<Value>, String> {
        for stmt in &block.stmts {
            if self.ended {
                break;
            }
            match stmt {
                Stmt::Let(pattern, init, _) => {
                    if init.ty == Ty::Str && matches!(self.runtime, RuntimeCalls::Canonical { .. }) {
                        let Pat::Binding(id, tir::BindMode::Copy) = pattern else {
                            return Err("Cranelift str view binding escaped validation".into());
                        };
                        let view = self.literal_str_view(init)?;
                        // Checked lexical scope makes the binding dominate each use, including local aliases
                        // and uses in nested branches/loops. No mutation, capture or address can escape.
                        self.literal_str_views[id.0] = Some(view);
                    } else if let (Pat::Binding(id, _), K::Array(items)) = (pattern, &init.kind) {
                        let (element, _) = array_layout(&init.ty)?;
                        let address = self.locals[id.0].expect("validated local array slot");
                        // Each scalar value is produced exactly once, in source order. The binding is not in
                        // scope during initialization, and there is no destructor for a partial array.
                        for (index, item) in items.iter().enumerate() {
                            let value = self.expr(item)?;
                            if self.ended {
                                break;
                            }
                            let value = value.ok_or("Cranelift expected a scalar array element")?;
                            let offset = index as i32 * element.bytes() as i32;
                            self.builder.ins().store(MemFlags::trusted(), value, address, offset);
                        }
                    } else if let (Pat::Binding(dest, _), K::Local(src)) = (pattern, &init.kind)
                        && matches!(init.ty, Ty::Array(..))
                    {
                        self.copy_local_array(*dest, *src, &init.ty)?;
                    } else {
                        let value = self.expr(init)?;
                        if let Pat::Binding(id, _) = pattern
                            && let Some(value) = value
                        {
                            self.builder.ins().store(MemFlags::trusted(), value, self.locals[id.0].unwrap(), 0);
                        }
                    }
                }
                Stmt::Expr(e) => {
                    self.expr(e)?;
                }
            }
        }
        if !self.ended
            && let Some(e) = &block.tail
        {
            self.expr(e)
        } else {
            Ok(None)
        }
    }
    fn copy_local_array(&mut self, dest: tir::LocalId, src: tir::LocalId, ty: &Ty) -> Result<(), String> {
        if dest == src {
            return Ok(()); // A self-copy has no effects and is not a valid non-overlapping memcpy.
        }
        let (element, count) = array_layout(ty)?;
        let dest = self.locals[dest.0].ok_or("Cranelift array copy destination has no storage")?;
        let src = self.locals[src.0].ok_or("Cranelift array copy source has no storage")?;
        let width = element.bytes();
        // Validation supplies two distinct, same-type owned stack slots. Slot alignment is the scalar's
        // natural alignment, and every copied byte is an initialized scalar representation, not padding.
        self.builder.emit_small_memory_copy(
            self.module.target_config(),
            dest,
            src,
            u64::from(width * count),
            width as u8,
            width as u8,
            true,
            MemFlags::new(),
        );
        Ok(())
    }

    fn address(&mut self, e: &Expr) -> Result<Value, String> {
        match &e.kind {
            K::Local(id) => self.locals[id.0].ok_or_else(|| "unit local has no address".into()),
            K::DerefRef(inner) => self.value(inner),
            K::Index(base, index) => self.array_address(base, index, e.span),
            _ => Err("Cranelift references need a scalar local place".into()),
        }
    }
    /// Evaluate the checked usize expression once. Unsigned bounds checking happens before multiplication or
    /// address arithmetic, so even `usize::MAX` cannot wrap into an apparently valid byte offset.
    fn array_address(&mut self, base: &Expr, index: &Expr, span: Span) -> Result<Value, String> {
        let canonical = matches!(self.runtime, RuntimeCalls::Canonical { .. });
        let place = array_index(base, index, canonical)?;
        let start = self.locals[place.local.0].ok_or("Cranelift array has no local storage")?;
        if let Some(offset) = place.offset {
            return Ok(self.builder.ins().iadd_imm(start, i64::from(offset)));
        }
        let RuntimeCalls::Canonical { bounds, .. } = self.runtime else {
            return Err("Cranelift array index needs the canonical bounds runtime".into());
        };
        let index = self.value(index)?;
        let length = self.builder.ins().iconst(types::I64, i64::from(place.count));
        let in_range = self.builder.ins().icmp(ir::condcodes::IntCC::UnsignedLessThan, index, length);
        let pass = self.builder.create_block();
        let fail = self.builder.create_block();
        self.builder.set_cold_block(fail);
        self.builder.ins().brif(in_range, pass, &[], fail, &[]);
        self.builder.switch_to_block(fail);
        let source = self.sources.get(span.file);
        let (line, col) = source.line_col(span.lo);
        let path = carrot_diag::portable_path(&source.path);
        let [file, file_len] = self.byte_slice(path.as_bytes())?;
        let line = self.builder.ins().iconst(types::I32, i64::from(line));
        let col = self.builder.ins().iconst(types::I32, i64::from(col));
        let panic = self.module.declare_func_in_func(bounds, self.builder.func);
        self.builder.ins().call(panic, &[index, length, file, file_len, line, col]);
        self.builder.ins().trap(TrapCode::unwrap_user(1)); // The canonical handler does not return.
        self.builder.switch_to_block(pass);
        let offset = self.builder.ins().imul_imm(index, i64::from(place.element_bytes));
        Ok(self.builder.ins().iadd(start, offset))
    }

    /// As in LLVM `place_ptr`, read-only borrowed arguments may be scalar rvalues. Evaluate one into a
    /// temporary slot; for an actual place use its original address, including a computed dereference.
    fn borrow_address(&mut self, e: &Expr) -> Result<Option<Value>, String> {
        match &e.kind {
            K::Local(id) => Ok(self.locals[id.0]),
            K::DerefRef(inner) => self.expr(inner),
            K::Index(..) => self.address(e).map(Some),
            _ => {
                let Some(value) = self.expr(e)? else { return Ok(None) };
                let ty = self.builder.func.dfg.value_type(value);
                let pointer = self.module.target_config().pointer_type();
                let address = scalar_slot(&mut self.builder, pointer, ty);
                self.builder.ins().store(MemFlags::trusted(), value, address, 0);
                Ok(Some(address))
            }
        }
    }

    fn small_sum_match(&mut self, value: &Expr, arms: &[tir::Arm], result: &Ty) -> Result<Option<Value>, String> {
        let packed = self.expr(value)?;
        if self.ended {
            return Ok(None);
        }
        let packed = packed.ok_or("Cranelift sum scrutinee has no value")?;
        let tag = self.builder.ins().ushr_imm(packed, 32);
        let is_error = self.builder.ins().icmp_imm(ir::condcodes::IntCC::NotEqual, tag, 0);
        let cases = [self.builder.create_block(), self.builder.create_block()];
        let done = self.builder.create_block();
        if let Some(ty) = scalar(result)? {
            self.builder.append_block_param(done, ty);
        }
        self.builder.ins().brif(is_error, cases[1], &[], cases[0], &[]);
        let mut joins = false;
        for arm in arms {
            let Pat::Variant(index @ 0..=1, ref fields) = arm.pat else {
                return Err("invalid Cranelift sum arm after validation".into());
            };
            self.builder.switch_to_block(cases[index]);
            self.ended = false;
            // The Result success variant can bind its Unit payload (notably for '?').
            // It has no stack storage and carries no bits.
            if index == 1
                && let [Pat::Binding(id, _)] = fields.as_slice()
            {
                let payload = self.builder.ins().ireduce(types::I32, packed);
                let storage = self.locals[id.0].ok_or("Cranelift sum payload has no storage")?;
                self.builder.ins().store(MemFlags::trusted(), payload, storage, 0);
            }
            let value = self.expr(&arm.body)?;
            if !self.ended {
                self.builder.ins().jump(done, &value.into_iter().map(Into::into).collect::<Vec<_>>());
                joins = true;
            }
        }
        self.ended = !joins;
        if joins {
            self.builder.switch_to_block(done);
            Ok(self.builder.block_params(done).first().copied())
        } else {
            Ok(None)
        }
    }

    fn value(&mut self, e: &Expr) -> Result<Value, String> {
        self.expr(e)?.ok_or_else(|| "Cranelift expected a scalar value".into())
    }
    fn expr(&mut self, e: &Expr) -> Result<Option<Value>, String> {
        Ok(match &e.kind {
            K::Unit => None,
            K::Bool(v) => Some(self.builder.ins().iconst(types::I8, i64::from(*v))),
            K::Int(v) => Some(self.builder.ins().iconst(scalar(&e.ty)?.unwrap(), *v as i64)),
            K::Char(v) => Some(self.builder.ins().iconst(types::I32, i64::from(u32::from(*v)))),
            K::Float(v) => Some(match e.ty {
                Ty::Float(tir::FloatTy::F32) => self.builder.ins().f32const(*v as f32),
                _ => self.builder.ins().f64const(*v),
            }),
            K::Local(id) => {
                let canonical = matches!(self.runtime, RuntimeCalls::Canonical { .. });
                value_type(self.program, &e.ty, canonical)?
                    .map(|ty| self.builder.ins().load(ty, MemFlags::trusted(), self.locals[id.0].unwrap(), 0))
            }
            K::Variant(index, items) => {
                let value = match items.as_slice() {
                    [] if *index == 0 && small_sum(self.program, &e.ty) == Some(SmallSum::Option) => None,
                    [(0, payload)] => self.expr(payload)?,
                    _ => return Err("invalid Cranelift sum payload".into()),
                };
                if self.ended {
                    return Ok(None);
                }
                Some(match index {
                    0 => self.builder.ins().iconst(types::I64, 0),
                    1 => {
                        let bits =
                            self.builder.ins().uextend(types::I64, value.ok_or("Cranelift sum payload needs i32")?);
                        self.builder.ins().bor_imm(bits, 1_i64 << 32)
                    }
                    _ => return Err("invalid Cranelift sum tag".into()),
                })
            }
            K::Match(value, arms) => self.small_sum_match(value, arms, &e.ty)?,
            K::Index(..) => {
                let address = self.address(e)?;
                let ty = scalar(&e.ty)?.ok_or("Cranelift expected a scalar array element")?;
                Some(self.builder.ins().load(ty, MemFlags::new(), address, 0))
            }
            K::Ref { place, .. } => self.borrow_address(place)?,
            K::DerefRef(inner) => {
                let ptr = self.value(inner)?;
                scalar(&e.ty)?.map(|ty| self.builder.ins().load(ty, MemFlags::trusted(), ptr, 0))
            }
            K::Block(block) => self.block(block)?,
            K::Call(id, args, order) => {
                let f = &self.program.functions[id.0];
                let mut values = vec![None; args.len()];
                for i in tir::eval_order(args.len(), order) {
                    let param = &f.locals[f.params[i].0];
                    let canonical = matches!(self.runtime, RuntimeCalls::Canonical { .. });
                    let packed = packed_sum_param(self.program, param, canonical);
                    values[i] = if !packed && (param.by_ref || param.ref_param) {
                        // Both conventions pass a pointee address. A legacy borrowed local uses it as
                        // its storage; an explicit reference parameter stores the pointer as a value.
                        let address = self.borrow_address(&args[i])?;
                        if self.ended {
                            return Ok(None);
                        }
                        // A legacy borrowed unit parameter still has an ABI slot, but no bytes to read.
                        Some(address.unwrap_or_else(|| {
                            let pointer = self.module.target_config().pointer_type();
                            self.builder.ins().iconst(pointer, 0)
                        }))
                    } else {
                        self.expr(&args[i])?
                    };
                    if self.ended {
                        return Ok(None);
                    }
                }
                let values: Vec<_> = values.into_iter().flatten().collect();
                let func = self.module.declare_func_in_func(self.functions[id.0].unwrap(), self.builder.func);
                let call = self.builder.ins().call(func, &values);
                self.builder.inst_results(call).first().copied()
            }
            K::Assign(place, value) if matches!(place.ty, Ty::Array(..)) => {
                let (K::Local(dest), K::Local(src)) = (&place.kind, &value.kind) else {
                    return Err("unsupported Cranelift array assignment escaped validation".into());
                };
                self.copy_local_array(*dest, *src, &place.ty)?;
                None
            }
            K::Assign(place, value) => {
                let value = self.value(value)?;
                let address = self.address(place)?;
                let flags = if matches!(place.kind, K::Index(..)) { MemFlags::new() } else { MemFlags::trusted() };
                self.builder.ins().store(flags, value, address, 0);
                None
            }
            K::CompoundAssign(op, place, value) => {
                // CA2: evaluate the value first, then compute the place once. In particular, loading through
                // a reference returned by a call must not call it again to find where to store the result.
                let rhs = self.value(value)?;
                let address = self.address(place)?;
                let ty = scalar(&place.ty)?.ok_or("Cranelift compound assignment needs a scalar place")?;
                let flags = if matches!(place.kind, K::Index(..)) { MemFlags::new() } else { MemFlags::trusted() };
                let lhs = self.builder.ins().load(ty, flags, address, 0);
                let result = self.binary(*op, lhs, rhs, &place.ty, e.span)?;
                self.builder.ins().store(flags, result, address, 0);
                None
            }
            K::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
                let lhs = self.value(a)?;
                let rhs = self.builder.create_block();
                let skip = self.builder.create_block();
                let end = self.builder.create_block();
                self.builder.append_block_param(end, types::I8);
                if *op == BinOp::And {
                    self.builder.ins().brif(lhs, rhs, &[], skip, &[]);
                } else {
                    self.builder.ins().brif(lhs, skip, &[], rhs, &[]);
                }
                self.builder.switch_to_block(skip);
                self.builder.ins().jump(end, &[lhs.into()]);
                self.builder.switch_to_block(rhs);
                self.ended = false;
                let value = self.value(b)?;
                if !self.ended {
                    self.builder.ins().jump(end, &[value.into()]);
                }
                self.builder.switch_to_block(end);
                self.ended = false;
                Some(self.builder.block_params(end)[0])
            }
            K::Binary(op, a, b) => {
                let lhs = self.value(a)?;
                let rhs = self.value(b)?;
                Some(self.binary(*op, lhs, rhs, &a.ty, e.span)?)
            }
            K::Unary(op, a) => {
                let value = self.value(a)?;
                Some(match (op, &a.ty) {
                    (UnOp::Neg, Ty::Float(_)) => self.builder.ins().fneg(value),
                    (UnOp::Neg, Ty::Int(i)) => {
                        let zero = self.builder.ins().iconst(scalar(&a.ty)?.unwrap(), 0);
                        self.binary(BinOp::Sub, zero, value, &Ty::Int(*i), e.span)?
                    }
                    (UnOp::Not, Ty::Bool) => self.builder.ins().icmp_imm(ir::condcodes::IntCC::Equal, value, 0),
                    (UnOp::Not, _) => self.builder.ins().bnot(value),
                    _ => return Err("unsupported Cranelift unary operation".into()),
                })
            }
            K::Cast(a) => {
                let value = self.value(a)?;
                let to = scalar(&e.ty)?.unwrap();
                let from = scalar(&a.ty)?.unwrap();
                Some(if to.bits() < from.bits() {
                    self.builder.ins().ireduce(to, value)
                } else if to == from {
                    value
                } else if matches!(a.ty, Ty::Int(i) if i.signed()) {
                    self.builder.ins().sextend(to, value)
                } else {
                    self.builder.ins().uextend(to, value)
                })
            }
            K::If(cond, yes, no) => {
                let condition = self.value(cond)?;
                let then_block = self.builder.create_block();
                let else_block = self.builder.create_block();
                let end = self.builder.create_block();
                let canonical = matches!(self.runtime, RuntimeCalls::Canonical { .. });
                if let Some(ty) = value_type(self.program, &e.ty, canonical)? {
                    self.builder.append_block_param(end, ty);
                }
                self.builder.ins().brif(condition, then_block, &[], else_block, &[]);
                self.builder.switch_to_block(then_block);
                self.ended = false;
                let yes = self.block(yes)?;
                let yes_end = self.ended;
                if !yes_end {
                    self.builder.ins().jump(end, &yes.into_iter().map(Into::into).collect::<Vec<_>>());
                }
                self.builder.switch_to_block(else_block);
                self.ended = false;
                let no = if let Some(no) = no { self.expr(no)? } else { None };
                let no_end = self.ended;
                if !no_end {
                    self.builder.ins().jump(end, &no.into_iter().map(Into::into).collect::<Vec<_>>());
                }
                if yes_end && no_end {
                    self.ended = true;
                    None
                } else {
                    self.builder.switch_to_block(end);
                    self.ended = false;
                    self.builder.block_params(end).first().copied()
                }
            }
            K::While(cond, body) => {
                let head = self.builder.create_block();
                let work = self.builder.create_block();
                let end = self.builder.create_block();
                self.builder.ins().jump(head, &[]);
                self.builder.switch_to_block(head);
                let condition = self.value(cond)?;
                self.builder.ins().brif(condition, work, &[], end, &[]);
                self.builder.switch_to_block(work);
                self.loops.push((end, head));
                self.ended = false;
                self.block(body)?;
                self.loops.pop();
                if !self.ended {
                    self.builder.ins().jump(head, &[]);
                }
                self.builder.switch_to_block(end);
                self.ended = false;
                None
            }
            K::Loop(body) => {
                let work = self.builder.create_block();
                let end = self.builder.create_block();
                self.builder.ins().jump(work, &[]);
                self.builder.switch_to_block(work);
                self.loops.push((end, work));
                self.ended = false;
                self.block(body)?;
                self.loops.pop();
                if !self.ended {
                    self.builder.ins().jump(work, &[]);
                }
                self.builder.switch_to_block(end);
                self.ended = false;
                None
            }
            K::Break { .. } => {
                self.builder.ins().jump(self.loops.last().ok_or("break outside loop")?.0, &[]);
                self.ended = true;
                None
            }
            K::Continue(_) => {
                self.builder.ins().jump(self.loops.last().ok_or("continue outside loop")?.1, &[]);
                self.ended = true;
                None
            }
            K::Return(value) => {
                let value = if let Some(v) = value { self.expr(v)? } else { None };
                self.builder.ins().return_(&value.into_iter().collect::<Vec<_>>());
                self.ended = true;
                None
            }
            K::Builtin(b, args) => self.builtin(*b, args, e.span)?,
            _ => return Err("unsupported Cranelift expression escaped validation".into()),
        })
    }
    fn binary(&mut self, op: BinOp, a: Value, b: Value, ty: &Ty, span: Span) -> Result<Value, String> {
        use ir::condcodes::{FloatCC as F, IntCC as I};
        if matches!(ty, Ty::Float(_)) {
            return Ok(match op {
                BinOp::Add => self.builder.ins().fadd(a, b),
                BinOp::Sub => self.builder.ins().fsub(a, b),
                BinOp::Mul => self.builder.ins().fmul(a, b),
                BinOp::Div => self.builder.ins().fdiv(a, b),
                BinOp::Eq => self.builder.ins().fcmp(F::Equal, a, b),
                BinOp::Ne => self.builder.ins().fcmp(F::NotEqual, a, b),
                BinOp::Lt => self.builder.ins().fcmp(F::LessThan, a, b),
                BinOp::Le => self.builder.ins().fcmp(F::LessThanOrEqual, a, b),
                BinOp::Gt => self.builder.ins().fcmp(F::GreaterThan, a, b),
                BinOp::Ge => self.builder.ins().fcmp(F::GreaterThanOrEqual, a, b),
                _ => return Err("unsupported Cranelift float operation".into()),
            });
        }
        let signed = matches!(ty, Ty::Int(i) if i.signed());
        if self.options.overflow_checks && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) {
            let (value, overflow) = match (op, signed) {
                (BinOp::Add, true) => self.builder.ins().sadd_overflow(a, b),
                (BinOp::Add, false) => self.builder.ins().uadd_overflow(a, b),
                (BinOp::Sub, true) => self.builder.ins().ssub_overflow(a, b),
                (BinOp::Sub, false) => self.builder.ins().usub_overflow(a, b),
                (BinOp::Mul, true) => self.builder.ins().smul_overflow(a, b),
                _ => self.builder.ins().umul_overflow(a, b),
            };
            let ok = self.builder.ins().icmp_imm(I::Equal, overflow, 0);
            self.guard(ok, "integer overflow", span)?;
            return Ok(value);
        }
        Ok(match op {
            BinOp::Add => self.builder.ins().iadd(a, b),
            BinOp::Sub => self.builder.ins().isub(a, b),
            BinOp::Mul => self.builder.ins().imul(a, b),
            BinOp::Div | BinOp::Rem => {
                let ok = self.builder.ins().icmp_imm(I::NotEqual, b, 0);
                self.guard(ok, "division by zero", span)?;
                if signed {
                    let bits = self.builder.func.dfg.value_type(a).bits();
                    let is_min = self.builder.ins().icmp_imm(I::Equal, a, 1i64.wrapping_shl(bits - 1));
                    let minus_one = self.builder.ins().icmp_imm(I::Equal, b, -1);
                    let overflow = self.builder.ins().band(is_min, minus_one);
                    let divisor = if self.options.overflow_checks {
                        let ok = self.builder.ins().icmp_imm(I::Equal, overflow, 0);
                        self.guard(ok, "integer division overflow", span)?;
                        b
                    } else {
                        let ty = self.builder.func.dfg.value_type(b);
                        let one = self.builder.ins().iconst(ty, 1);
                        self.builder.ins().select(overflow, one, b)
                    };
                    if op == BinOp::Div {
                        self.builder.ins().sdiv(a, divisor)
                    } else {
                        self.builder.ins().srem(a, divisor)
                    }
                } else if op == BinOp::Div {
                    self.builder.ins().udiv(a, b)
                } else {
                    self.builder.ins().urem(a, b)
                }
            }
            BinOp::BitAnd => self.builder.ins().band(a, b),
            BinOp::BitOr => self.builder.ins().bor(a, b),
            BinOp::BitXor => self.builder.ins().bxor(a, b),
            BinOp::Shl | BinOp::Shr => {
                let bits = self.builder.func.dfg.value_type(a).bits();
                let ok = self.builder.ins().icmp_imm(I::UnsignedLessThan, b, i64::from(bits));
                self.guard(ok, "shift out of range", span)?;
                if op == BinOp::Shl {
                    self.builder.ins().ishl(a, b)
                } else if signed {
                    self.builder.ins().sshr(a, b)
                } else {
                    self.builder.ins().ushr(a, b)
                }
            }
            BinOp::Eq => self.builder.ins().icmp(I::Equal, a, b),
            BinOp::Ne => self.builder.ins().icmp(I::NotEqual, a, b),
            BinOp::Lt => self.builder.ins().icmp(if signed { I::SignedLessThan } else { I::UnsignedLessThan }, a, b),
            BinOp::Le => self.builder.ins().icmp(
                if signed { I::SignedLessThanOrEqual } else { I::UnsignedLessThanOrEqual },
                a,
                b,
            ),
            BinOp::Gt => {
                self.builder.ins().icmp(if signed { I::SignedGreaterThan } else { I::UnsignedGreaterThan }, a, b)
            }
            BinOp::Ge => self.builder.ins().icmp(
                if signed { I::SignedGreaterThanOrEqual } else { I::UnsignedGreaterThanOrEqual },
                a,
                b,
            ),
            _ => return Err("unsupported Cranelift integer operation".into()),
        })
    }
    fn bytes(&mut self, bytes: &[u8]) -> Result<Value, String> {
        let id = self
            .module
            .declare_data(&format!("carrot.cranelift.literal.{}", self.data_index), Linkage::Local, false, false)
            .map_err(|e| e.to_string())?;
        *self.data_index += 1;
        let mut data = DataDescription::new();
        data.define(bytes.to_vec().into_boxed_slice());
        self.module.define_data(id, &data).map_err(|e| e.to_string())?;
        let gv = self.module.declare_data_in_func(id, self.builder.func);
        Ok(self.builder.ins().global_value(self.module.target_config().pointer_type(), gv))
    }
    fn byte_slice(&mut self, bytes: &[u8]) -> Result<[Value; 2], String> {
        // Give the runtime a valid address even for zero-length writes and snippets.
        let ptr = self.bytes(if bytes.is_empty() { &[0] } else { bytes })?;
        let ty = self.module.target_config().pointer_type();
        let len = self.builder.ins().iconst(ty, bytes.len() as i64);
        Ok([ptr, len])
    }

    fn literal_str_view(&mut self, e: &Expr) -> Result<[Value; 2], String> {
        match &e.kind {
            K::Str(text) => self.byte_slice(text.as_bytes()),
            K::Local(id) => self
                .literal_str_views
                .get(id.0)
                .copied()
                .flatten()
                .ok_or_else(|| "Cranelift str view is not initialized".into()),
            _ => Err("Cranelift str view source escaped validation".into()),
        }
    }

    fn print_view(&mut self, print: FuncId, fd: i64, [ptr, len]: [Value; 2], newline: bool) {
        let fd = self.builder.ins().iconst(types::I32, fd);
        let newline = self.builder.ins().iconst(types::I32, i64::from(newline));
        let print = self.module.declare_func_in_func(print, self.builder.func);
        self.builder.ins().call(print, &[fd, ptr, len, newline]);
    }

    fn write_scalar_literal(&mut self, fd: i64, bytes: &[u8], newline: bool) -> Result<(), String> {
        let RuntimeCalls::Scalar { write, .. } = self.runtime else { unreachable!() };
        let line;
        let bytes = if newline {
            line = [bytes, b"\n"].concat();
            line.as_slice()
        } else {
            bytes
        };
        if !bytes.is_empty() {
            let [ptr, len] = self.byte_slice(bytes)?;
            let fd = self.builder.ins().iconst(types::I32, fd);
            let write = self.module.declare_func_in_func(write, self.builder.func);
            self.builder.ins().call(write, &[fd, ptr, len]);
        }
        Ok(())
    }

    fn panic(&mut self, message: &str, span: Span) -> Result<(), String> {
        let source = self.sources.get(span.file);
        let (line, col) = source.line_col(span.lo);
        match self.runtime {
            RuntimeCalls::Canonical { panic, .. } => {
                let path = carrot_diag::portable_path(&source.path);
                let snippet =
                    if self.options.debug_assertions { panic_snippet(self.sources, span) } else { String::new() };
                let [message, message_len] = self.byte_slice(message.as_bytes())?;
                let [snippet, snippet_len] = self.byte_slice(snippet.as_bytes())?;
                let [file, file_len] = self.byte_slice(path.as_bytes())?;
                let line = self.builder.ins().iconst(types::I32, i64::from(line));
                let col = self.builder.ins().iconst(types::I32, i64::from(col));
                let panic = self.module.declare_func_in_func(panic, self.builder.func);
                self.builder
                    .ins()
                    .call(panic, &[message, message_len, snippet, snippet_len, file, file_len, line, col]);
            }
            RuntimeCalls::Scalar { abort, .. } => {
                self.write_scalar_literal(
                    2,
                    format!("{}:{line}:{col}: panic: {message}\n", source.path).as_bytes(),
                    false,
                )?;
                let abort = self.module.declare_func_in_func(abort, self.builder.func);
                self.builder.ins().call(abort, &[]);
            }
        }
        self.builder.ins().trap(TrapCode::unwrap_user(1));
        self.ended = true;
        Ok(())
    }
    fn guard(&mut self, condition: Value, message: &str, span: Span) -> Result<(), String> {
        if matches!(self.runtime, RuntimeCalls::Canonical { .. }) {
            return Err(
                "the private canonical-runtime probe does not yet support dynamic checked arithmetic or assertions"
                    .into(),
            );
        }
        let pass = self.builder.create_block();
        let fail = self.builder.create_block();
        self.builder.ins().brif(condition, pass, &[], fail, &[]);
        self.builder.switch_to_block(fail);
        self.panic(message, span)?;
        self.builder.switch_to_block(pass);
        self.ended = false;
        Ok(())
    }
    fn builtin(&mut self, builtin: Builtin, args: &[Expr], span: Span) -> Result<Option<Value>, String> {
        match builtin {
            Builtin::Print | Builtin::Println | Builtin::Eprint | Builtin::Eprintln => {
                let fd = if matches!(builtin, Builtin::Eprint | Builtin::Eprintln) { 2 } else { 1 };
                let newline = matches!(builtin, Builtin::Println | Builtin::Eprintln);
                if let RuntimeCalls::Canonical { print, .. } = self.runtime {
                    let view = self.literal_str_view(&args[0])?;
                    self.print_view(print, fd, view, newline);
                } else {
                    let K::Str(text) = &args[0].kind else { unreachable!() };
                    self.write_scalar_literal(fd, text.as_bytes(), newline)?;
                }
            }
            Builtin::Panic => {
                let K::Str(text) = &args[0].kind else { unreachable!() };
                self.panic(text, span)?;
            }
            Builtin::Assertion(kind) => {
                if kind.is_debug() && !self.options.debug_assertions {
                    return Ok(None);
                }
                let a = self.value(&args[0])?;
                let condition = if kind.compares_values() {
                    let b = self.value(&args[1])?;
                    self.binary(if kind.expects_difference() { BinOp::Ne } else { BinOp::Eq }, a, b, &args[0].ty, span)?
                } else {
                    a
                };
                let message = args.len() > if kind.compares_values() { 2 } else { 1 };
                let msg = if message {
                    let K::Str(text) = &args[if kind.compares_values() { 2 } else { 1 }].kind else { unreachable!() };
                    text.as_str()
                } else {
                    "assertion failed"
                };
                self.guard(condition, msg, span)?;
            }
            _ => return Err("unsupported Cranelift builtin escaped validation".into()),
        }
        Ok(None)
    }
}

// This suite invokes the Linux JIT directly. Apple has a separate native AOT-only driver fixture.
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use carrot_diag::Diagnostics;
    use std::process::Command;

    fn checked(text: &str) -> (Program, SourceMap) {
        let mut sources = SourceMap::default();
        let file = sources.add("cranelift-test.ct".into(), text.into());
        let mut diags = Diagnostics::default();
        let ast = carrot_syntax::parse(file, text, &mut diags);
        assert!(!diags.has_errors(), "{}", diags.render(&sources));
        let packages = [carrot_sema::Package {
            name: "cranelift_test".into(),
            is_root: true,
            edition: Default::default(),
            deps: Vec::new(),
            root_module: Some(0),
            official: Vec::new(),
            library: carrot_sema::library::Library::No,
            link_libs: Vec::new(),
            content: None,
            modules: vec![carrot_sema::Module { file, path: Vec::new(), ast: &ast }],
        }];
        let mut program =
            carrot_sema::check(&packages, 0, 0, carrot_sema::EntryMode::Build, false, &sources, &mut diags);
        carrot_check::check(&mut program, &mut diags);
        assert!(!diags.has_errors(), "{}", diags.render(&sources));
        // Both code generators consume the same post-CE4 tree the driver obtains from carrot_query.
        carrot_interp::evaluate(&mut program, carrot_interp::Options::default(), &mut diags);
        assert!(!diags.has_errors(), "{}", diags.render(&sources));
        (program, sources)
    }

    #[test]
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    fn windows_x64_coff_has_typed_crt_symbols_and_real_relocations() {
        use inkwell::memory_buffer::MemoryBuffer;
        use inkwell::object_file::LLVMBinaryType;

        // The source is checked as ordinary Carrot, never supplied as raw IR or an object. This is only an
        // object-format test: it deliberately doesn't link or execute foreign code or change cross-compilation.
        let values = (0..512).map(|i| i.to_string()).collect::<Vec<_>>().join(", ");
        let source = format!(
            "fn main() {{ let a: [u64; 512] = [{values}]; let b = a; if b[511] != 511 {{ panic(\"copy\") }}\nprintln(\"coff\") }}"
        );
        let (program, sources) = checked(&source);
        let options = CraneliftOptions::default();
        let ids = validate(&program, &options).unwrap();
        let isa = cranelift_codegen::isa::lookup("x86_64-pc-windows-msvc".parse().unwrap())
            .unwrap()
            .finish(object_flags(Output::Object, true).unwrap())
            .unwrap();
        let mut module =
            ObjectModule::new(ObjectBuilder::new(isa, "carrot-coff-test", default_libcall_names()).unwrap());
        assert_eq!(module.make_signature().call_conv, cranelift_codegen::isa::CallConv::WindowsFastcall);
        let entry = compile(&program, &sources, &options, &ids, &mut module, false, Output::Object).unwrap();
        let signature = &module.declarations().get_function_decl(entry).signature;
        assert_eq!(signature.params, [AbiParam::new(types::I32), AbiParam::new(types::I64)]);
        assert_eq!(signature.returns, [AbiParam::new(types::I32)]);
        let bytes = module.finish().emit().unwrap();
        assert_eq!(u16::from_le_bytes(bytes[..2].try_into().unwrap()), 0x8664);
        let buffer = MemoryBuffer::create_from_memory_range_copy(&bytes, "carrot-coff");
        let binary = buffer.create_binary_file(None).unwrap();
        assert!(matches!(binary.get_binary_type(), LLVMBinaryType::LLVMBinaryTypeCOFF));
        let mut symbols = BTreeSet::new();
        let mut emitted_symbols = binary.get_symbols().unwrap();
        while let Some(symbol) = emitted_symbols.next_symbol() {
            if let Some(name) = symbol.get_name() {
                symbols.insert(name.to_string_lossy().into_owned());
            }
        }
        for name in ["main", "_write", "_setmode", "_set_abort_behavior", "abort", "memcpy"] {
            assert!(symbols.contains(name), "missing {name}: {symbols:?}");
        }
        assert!(!symbols.contains("write") && !symbols.contains("__cranelift_probestack"));
        let mut relocations = Vec::new();
        let mut sections = binary.get_sections().unwrap();
        while let Some(section) = sections.next_section() {
            let mut section_relocations = section.get_relocations();
            while let Some(relocation) = section_relocations.next_relocation() {
                relocations.push(relocation.get_type().0);
            }
        }
        // IMAGE_REL_AMD64_REL32..REL32_5 and ADDR64 are produced by actual generated calls/data references.
        assert!(relocations.iter().any(|r| (4..=9).contains(r)), "missing relative call/data relocations");
        assert!(relocations.iter().all(|r| matches!(*r, 1..=11)), "unexpected x64 COFF relocation: {relocations:?}");
    }

    fn scratch() -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        // An earlier failing test can leave its directory, and some runners recycle process IDs.
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let path = std::env::temp_dir().join(format!(
            "carrot-cranelift-{}-{nonce}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }

    // These sources are checked without std. Each failed comparison reaches the language's builtin panic;
    // a wrong value therefore fails the execution check, just as a standard-library assertion would.
    const SCALARS: &str = r#"
fn init_value(): i32 { 40 + 2 }
static UNUSED_ARRAY: [i32; 2] = [init_value(), 7]
static mut UNUSED_COUNT: u64 = 0
fn require(condition: bool) { if !condition { panic("scalar parity check failed") } }
fn choose(condition: bool): i32 { if condition { 2 } else { 9 } }
fn mutate(value: &mut i64, by: i64) { *value = *value + by }
fn observe(value: &i64): i64 { *value }
fn amount(events: &mut i32): i64 {
    *events = *events * 10 + 1
    5
}
fn destination(target: &mut i64, events: &mut i32): &mut i64 {
    *events = *events * 10 + 2
    &mut *target
}
fn fold(n: i64): i64 {
    let mut i: i64 = 0
    let mut total: i64 = 0
    while i < n {
        i = i + 1
        if i == 2 { continue }
        mutate(&mut total, i)
        if i == 7 { break }
    }
    total
}
fn main() {
    require(fold(10) == 26)
    require((if true { 2 } else { 9 }) == 2)
    require(choose(true) == 2)
    require(choose(false) == 9)
    require(false && (1 / 0 == 0) || true)
    let small: i8 = -12
    require(small as i64 == -12)
    require(-17 / 5 == -3)
    require(-17 % 5 == -2)
    require(1.25 + 2.5 == 3.75)
    let mut x = 1
    loop { x += 1; if x == 4 { break } }
    require(x == 4)
    let mut events = 0
    let mut target: i64 = 7
    *destination(&mut target, &mut events) += amount(&mut events)
    require(events == 12)
    require(target == 12)
    require(observe(&target) == 12)
    require(observe(&(target + 1)) == 13)
    println("scalar parity")
}
"#;

    fn compare_aot_with_llvm(source: &str, expected: &[u8]) {
        let (program, sources) = checked(source);
        let dir = scratch();
        let clif = dir.join("clif.o");
        let llvm = dir.join("llvm.o");
        emit_object(&program, &sources, &clif, &CraneliftOptions::default()).unwrap();
        let objects =
            crate::emit_object(&program, &sources, "cranelift-parity", &llvm, &crate::Options::default()).unwrap();
        let mut results = Vec::new();
        for (name, objects) in [("clif", vec![clif]), ("llvm", objects)] {
            let exe = dir.join(name);
            let linked = Command::new("cc").args(objects).args(["-o"]).arg(&exe).output().unwrap();
            assert!(linked.status.success(), "{}", String::from_utf8_lossy(&linked.stderr));
            let output = Command::new(&exe).output().unwrap();
            assert!(output.status.success(), "{name}: {}", String::from_utf8_lossy(&output.stderr));
            results.push((output.stdout, output.stderr));
        }
        assert_eq!(results[0], results[1]);
        assert_eq!(results[0].0, expected);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn scalar_object_matches_llvm() {
        compare_aot_with_llvm(SCALARS, b"scalar parity\n");
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    fn test_apple_x64_isa() -> cranelift_codegen::isa::OwnedTargetIsa {
        // The driver still rejects cross builds. Tests may use the x86 backend to emit another object
        // format without changing the checked target or calling a foreign linker. Match bare AOT flags.
        let triple = "x86_64-apple-darwin".parse().unwrap();
        let mut flags = settings::builder();
        flags.set("opt_level", "none").unwrap();
        flags.set("is_pic", "true").unwrap();
        flags.set("use_colocated_libcalls", "false").unwrap();
        cranelift_codegen::isa::lookup(triple).unwrap().finish(settings::Flags::new(flags)).unwrap()
    }

    #[test]
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    fn bare_apple_x64_macho_has_expected_symbols_and_relocations() {
        use inkwell::memory_buffer::MemoryBuffer;
        use inkwell::object_file::LLVMBinaryType;

        let (program, sources) = checked(SCALARS);
        let options = CraneliftOptions::default();
        let ids = validate(&program, &options).unwrap();
        let builder = ObjectBuilder::new(test_apple_x64_isa(), "carrot-test-macho", default_libcall_names()).unwrap();
        let mut module = ObjectModule::new(builder);
        let entry = compile(&program, &sources, &options, &ids, &mut module, false, Output::Object).unwrap();
        let signature = &module.declarations().get_function_decl(entry).signature;
        assert_eq!(signature.params, [AbiParam::new(types::I32), AbiParam::new(types::I64)]);
        assert_eq!(signature.returns, [AbiParam::new(types::I32)]);
        let bytes = module.finish().emit().unwrap();
        let header = bytes.get(..32).expect("Mach-O64 header");
        let field = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
        assert_eq!(field(0), 0xfeed_facf, "Mach-O64 little-endian magic");
        assert_eq!(field(4), 0x0100_0007, "CPU_TYPE_X86_64");
        assert_eq!(field(12), 1, "MH_OBJECT, not an executable");

        // Parse the serialized object with the already-pinned LLVM object reader, not the writer's
        // in-memory symbol table. This exercises the actual names and relocations a linker would see.
        let buffer = MemoryBuffer::create_from_memory_range_copy(&bytes, "carrot-test-macho");
        let object = buffer.create_binary_file(None).expect("parse Mach-O object");
        assert!(matches!(object.get_binary_type(), LLVMBinaryType::LLVMBinaryTypeMachO64L));
        let mut symbols = object.get_symbols().expect("Mach-O symbols");
        let mut names = BTreeSet::new();
        while let Some(symbol) = symbols.next_symbol() {
            if let Some(name) = symbol.get_name() {
                names.insert(name.to_bytes().to_vec());
            }
        }
        for name in [b"_main".as_slice(), b"_write", b"_abort"] {
            assert!(names.contains(name), "missing Mach-O symbol {}", String::from_utf8_lossy(name));
        }
        assert!(!names.contains(b"carrot_rt_prepare_process_io".as_slice()));
        assert!(!names.contains(b"_carrot_rt_prepare_process_io".as_slice()));

        let mut sections = object.get_sections().expect("Mach-O sections");
        let (mut text, mut data_reference) = (false, false);
        let literal = bytes.windows(b"scalar parity\n".len()).any(|window| window == b"scalar parity\n");
        let mut call_targets = BTreeSet::new();
        while let Some(section) = sections.next_section() {
            let is_text = section.get_name().is_some_and(|name| name.to_bytes() == b"__text");
            if !is_text {
                continue;
            }
            text = true;
            let mut relocations = section.get_relocations();
            while let Some(relocation) = relocations.next_relocation() {
                assert!(relocation.get_offset() < section.get_size(), "relocation outside __text");
                let (kind, _) = relocation.get_type();
                // PIC may use a direct branch (2) or a symbol-based GOT load/reference (3/4).
                if matches!(kind, 2 | 3 | 4) {
                    let symbol = relocation.get_symbol();
                    if let Some(name) = symbol.get_name() {
                        let name = name.to_bytes();
                        data_reference |= name.starts_with(b"carrot.cranelift.literal.")
                            || name.starts_with(b"_carrot.cranelift.literal.");
                        call_targets.insert(name.to_vec());
                    }
                } else {
                    data_reference = true;
                }
            }
        }
        assert!(text && literal && data_reference, "missing text, literal or relocation: {call_targets:?}");
        assert!(call_targets.contains(b"_write".as_slice()), "missing Darwin write relocation: {call_targets:?}");
        assert!(call_targets.contains(b"_abort".as_slice()), "missing Darwin abort relocation: {call_targets:?}");
    }

    const LOCAL_ARRAYS: &str = r#"
fn next(counter: &mut i32): i64 {
    *counter += 1
    *counter as i64 * 11
}
fn bump(cell: &mut i64) { *cell += 7 }
fn main() {
    let mut counter = 0
    let mut entries: [i64; 3] = [next(&mut counter), next(&mut counter), next(&mut counter)]
    if counter != 3 || entries[0] != 11 || entries[1] != 22 || entries[2] != 33 { panic("initializer order") }
    let bytes: [u8; 3] = [23, 42, 63]
    let flags: [bool; 2] = [true, false]
    let floats: [f64; 2] = [1.25, 2.5]
    if bytes[1] != 42 || flags[1] || !flags[0] || floats[1] != 2.5 { panic("element stride") }
    entries[1] = 9
    entries[2] += entries[1]
    bump(&mut entries[0])
    if entries[0] != 18 || entries[1] != 9 || entries[2] != 42 { panic("element place") }
    println("array parity")
}
"#;

    #[test]
    fn local_arrays_match_llvm_and_execute_via_jit() {
        compare_aot_with_llvm(LOCAL_ARRAYS, b"array parity\n");
        let source = LOCAL_ARRAYS.replace("println(\"array parity\")", "");
        let (program, sources) = checked(&source);
        // The real checked frontend creates this closed program, and the fixture must not panic.
        assert_eq!(unsafe { run_jit(&program, &sources, &CraneliftOptions::default()) }.unwrap(), 0);
    }

    const LOCAL_ARRAY_COPIES: &str = r#"
fn main() {
    let mut narrow: [u16; 3] = [1, 2, 3]
    let snapshot = narrow
    narrow[1] = 27
    if snapshot[1] != 2 || narrow[1] != 27 { panic("let array copy aliased") }

    let mut wide: [i64; 6] = [5, 6, 7, 8, 9, 10]
    let mut dest = wide
    wide[0] = 50
    dest[5] = 77
    if dest[0] != 5 || wide[5] != 10 { panic("wide array copy aliased") }
    dest = wide
    wide[5] = 96
    dest = dest
    if dest[0] != 50 || dest[1] != 6 || dest[5] != 10 || wide[5] != 96 { panic("array assignment aliased") }

    let floats: [f32; 2] = [-0.0, 1.25]
    let bits = floats
    if 1.0 / bits[0] >= 0.0 || bits[1] != 1.25 { panic("float copy changed bits") }
    println("array copy parity")
}
"#;

    #[test]
    fn local_array_copy_and_assignment_keep_independent_storage() {
        // Exercises both the small inline copy and the larger libc copy, including JIT symbol resolution.
        compare_aot_with_llvm(LOCAL_ARRAY_COPIES, b"array copy parity\n");
        let source = LOCAL_ARRAY_COPIES.replace("println(\"array copy parity\")", "");
        let (program, sources) = checked(&source);
        assert_eq!(unsafe { run_jit(&program, &sources, &CraneliftOptions::default()) }.unwrap(), 0);
    }

    #[test]
    fn array_assignment_does_not_skip_effectful_source() {
        let (program, _) = checked(
            "fn main() { let mut values = [4, 5]; values = [values[1], values[0]]; if values[0] != 5 { panic(\"bad\") } }",
        );
        let error = validate(&program, &CraneliftOptions::default()).unwrap_err();
        assert!(error.contains("array assignment needs two same-type named local arrays"), "{error}");
    }

    #[test]
    fn arrays_do_not_bypass_bounds_abi_or_automatic_backend_gate() {
        let options = CraneliftOptions::default();
        for (text, reason) in [
            ("fn main() { let a = [1, 2]; if a[2] != 3 { panic(\"bad\") } }", "out of bounds"),
            ("fn main() { let a = [1; 2]; if a[0] != 1 { panic(\"bad\") } }", "list literal"),
            (
                "fn whole(a: [i32; 2]): i32 { a[0] }\nfn main() { let a = [1, 2]; if whole(a) != 1 { panic(\"bad\") } }",
                "unsupported experimental Cranelift type",
            ),
        ] {
            let (program, _) = checked(text);
            let error = validate(&program, &options).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
        assert!(array_layout(&Ty::Array(Box::new(Ty::Int(tir::IntTy::I64)), 512)).is_ok());
        assert!(array_layout(&Ty::Array(Box::new(Ty::Int(tir::IntTy::I64)), 513)).is_err());
        let (program, _) = checked("fn main() { let values = [4, 5]; if values[0] != 4 { return }\nprintln(\"ok\") }");
        let ids = validate(&program, &options).unwrap();
        let error = check_automatic(&program, &options, &ids).unwrap_err();
        assert!(error.contains("arrays currently require explicit Cranelift selection"), "{error}");
    }

    #[test]
    fn jit_executes_scalar_control_flow_without_object_or_linker() {
        let source = SCALARS.replace("println(\"scalar parity\")", "");
        let (program, sources) = checked(&source);
        // checked() runs the real frontend passes, and this positive fixture must not panic.
        assert_eq!(unsafe { run_jit(&program, &sources, &CraneliftOptions::default()) }.unwrap(), 0);
    }

    #[test]
    fn unsupported_program_is_rejected_before_output_or_jit_execution() {
        let (program, sources) = checked(
            "fn main() { println(\"must not execute\"); let value = [1, 2]; let index: usize = 0; if value[index] != 1 { panic(\"wrong value\") } }",
        );
        let dir = scratch();
        let object = dir.join("unchanged.o");
        std::fs::write(&object, b"sentinel").unwrap();
        assert!(emit_object(&program, &sources, &object, &CraneliftOptions::default()).is_err());
        assert_eq!(std::fs::read(&object).unwrap(), b"sentinel");
        // checked() runs the real frontend passes. Validation rejects this fixture before execution.
        assert!(unsafe { run_jit(&program, &sources, &CraneliftOptions::default()) }.is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reachable_static_access_is_rejected() {
        let (program, _) = checked(
            "static USED: i32 = 42\nfn read(): i32 { USED }\nfn main() { if read() != 42 { panic(\"wrong read\") } }",
        );
        assert!(program.static_init.is_some());
        let error = validate(&program, &CraneliftOptions::default()).unwrap_err();
        assert!(error.contains("static storage is not supported"), "{error}");
    }

    #[test]
    fn nonliteral_runtime_initialization_is_not_omitted() {
        let (mut program, _) = checked("static UNUSED: i32 = 42\nfn main() {}");
        assert!(validate(&program, &CraneliftOptions::default()).is_ok());
        let init = program.static_init.unwrap();
        let Stmt::Expr(Expr { kind: K::Assign(_, value), .. }) = &mut program.functions[init.0].body.stmts[0] else {
            panic!("expected a synthetic static store");
        };
        // Model a future start-up effect in a store's RHS without running it. The runtime can no longer omit it.
        let span = value.span;
        let effect = Expr {
            kind: K::Builtin(Builtin::Println, vec![Expr { kind: K::Str("startup effect".into()), ty: Ty::Str, span }]),
            ty: Ty::Unit,
            span,
        };
        value.kind = K::Block(Block { stmts: vec![Stmt::Expr(effect)], tail: Some(value.clone()), close: span });
        let error = validate(&program, &CraneliftOptions::default()).unwrap_err();
        assert!(error.contains("cannot omit this static initializer"), "{error}");
    }

    static OUTPUT: std::sync::Mutex<(Vec<u8>, usize, Option<isize>)> = std::sync::Mutex::new((Vec::new(), 0, None));

    extern "C" fn short_write(_fd: i32, address: *const u8, len: usize) -> isize {
        let mut state = OUTPUT.lock().unwrap();
        state.1 += 1;
        if let Some(result) = state.2 {
            return result;
        }
        let take = len.min(2);
        // The helper receives only the owned static literal emitted into this test's still-live JIT module.
        state.0.extend_from_slice(unsafe { std::slice::from_raw_parts(address, take) });
        take as isize
    }

    #[test]
    fn output_retries_short_writes_and_stops_on_zero_or_error() {
        let (program, sources) = checked("fn main() { print(\"abcdefg\") }");
        let options = CraneliftOptions::default();
        let ids = validate(&program, &options).unwrap();
        for (result, expected, calls) in
            [(None, b"abcdefg".as_slice(), 4), (Some(0), b"".as_slice(), 1), (Some(-1), b"".as_slice(), 1)]
        {
            *OUTPUT.lock().unwrap() = (Vec::new(), 0, result);
            let mut builder = JITBuilder::with_isa(native_isa(Output::Jit).unwrap(), default_libcall_names());
            builder.symbol("write", short_write as *const u8);
            builder.symbol("abort", libc::abort as *const u8);
            let mut module = JITModule::new(builder);
            let entry = compile(&program, &sources, &options, &ids, &mut module, false, Output::Jit).unwrap();
            module.finalize_definitions().unwrap();
            // Exactly the private entry ABI defined above, called while its JIT allocation is live.
            let entry: extern "C" fn() -> i32 = unsafe { std::mem::transmute(module.get_finalized_function(entry)) };
            assert_eq!(entry(), 0);
            let state = OUTPUT.lock().unwrap();
            assert_eq!(state.0, expected);
            assert_eq!(state.1, calls);
            drop(state);
            // No generated frame or data pointer survives the completed invocation.
            unsafe {
                module.free_memory();
            }
        }
    }

    #[test]
    fn unchecked_signed_division_wraps_like_llvm() {
        let (program, sources) = checked(
            "fn main() { let x: i32 = -2147483648; if x / -1 != x || x % -1 != 0 { panic(\"wrong wrapped result\") } }",
        );
        assert_eq!(
            // checked() runs the real frontend passes, and this positive fixture must not panic.
            unsafe {
                run_jit(&program, &sources, &CraneliftOptions { overflow_checks: false, debug_assertions: true })
            }
            .unwrap(),
            0
        );
    }
}
