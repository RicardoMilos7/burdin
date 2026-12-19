//! Generics and interfaces.
//!
//! Generic functions and types are monomorphized while checking. Each use with concrete type arguments names an
//! *instance*: a function or a struct or enum of its own, with the type parameters replaced. Instances are
//! allocated on request: resolving a type or checking a call that needs an instance that does not exist yet
//! records a [`Request`] and goes on with a placeholder, and the driver in `check` allocates the instance and
//! checks everything again until no request is left.
//!
//! Every generic function and every impl of a generic type is also checked once against its declared bounds, with
//! the type parameters as opaque `Ty::Param` types. That check is what rejects `a > b` in a body whose `T` has no
//! `Ord` bound (E0141). The functions and types it creates are *symbolic*: they are checked and then dropped.

use crate::globals::{Globals, adt_key};
use carrot_diag::{Code, Diagnostics, Span};
use carrot_syntax::ast;
use carrot_tir::{self as tir, AnyRef, FnKind, FnSig, FuncId, ParamSig, Signature, Ty};

/// A requirement on a type parameter: a built-in interface, a user interface, or an `Fn`-family closure bound.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Bound {
    /// A user interface with its type arguments (`Iterator<i32>`). `Copy`-style bounds below carry no arguments.
    User(usize, Vec<Ty>),
    Copy,
    Clone,
    Eq,
    Ord,
    Hash,
    Default,
    /// `From<S>`: a value of the source type `S` converts into the bounded type, through a built-in pair or a `From`
    /// block (`spec/stdlib.md`, FR7).
    From(Ty),
    /// `TryFrom<S>`: a value of the source type `S` converts into the bounded type through a `try_from` that succeeds
    /// or fails, an integer through any integer (`spec/stdlib.md`, TF7 and TF4).
    TryFrom(Ty),
    /// A closure capability: `Fn(A, B): R`, `FnMut(...)`, or `FnOnce(...)`. The index selects the signature in
    /// [`Globals::fn_bounds`].
    Fn(usize, tir::FnKind),
    /// The parameter is a const parameter of this type (`const N: usize`); it has no interfaces to meet
    /// (`spec/const-generics.md`).
    ConstOf(Ty),
    /// A `where` predicate on an associated-type projection of a type parameter (`where I.Item: Eq`): the projection,
    /// written with the declaration's parameters, must meet the inner bound. It sits in the list of the parameter the
    /// projection starts from, so a body sees it and each instance checks it (`spec/associated-types.md`, AT7). A
    /// projected bound is checked on its projection, not on the argument it sits beside.
    Projected(Ty, Box<Bound>),
}

pub(crate) const BUILTIN_INTERFACES: &[&str] =
    &["Copy", "Clone", "Eq", "Ord", "Hash", "Default", "Drop", "From", "TryFrom"];

/// The bounds of each type parameter in scope: `(name, bounds)`. A name may appear more than once.
pub(crate) type Env = [(String, Vec<Bound>)];

/// A method of a bound that has type parameters of its own (see `Globals::bound_method_generics`): the names of those
/// parameters, their bounds, and the bound's own arguments for the interface's parameters.
pub(crate) type BoundMethodGenerics = (Vec<String>, Vec<Vec<Bound>>, Vec<(String, Ty)>);

pub(crate) struct IfaceMethod {
    pub name: String,
    /// Written with `Self` as `Ty::Param("Self")`.
    pub sig: Signature,
    pub has_default: bool,
    /// `const NAME: Ty`: an associated constant, read as `T.NAME` (`spec/associated-types.md`, AT8).
    pub is_const: bool,
    /// An `unsafe fn` of the interface: calling it requires an `unsafe` context.
    pub is_unsafe: bool,
    /// A method with its own type parameters; its signature is compared only structurally.
    pub generic: bool,
    /// The method's own type parameters (`fn pair<U, F: FnMut(T): U>` has `U` and `F`), in order.
    pub params: Vec<String>,
    /// The bounds of each of `params`, written with the interface's parameters as `Ty::Param`. A bound reached through
    /// a type parameter's bound has them replaced by that bound's arguments (see `bound_method_generics`).
    pub bounds: Vec<Vec<Bound>>,
}

pub(crate) struct InterfaceInfo {
    pub name: String,
    /// The module that declares the interface, whose names its bounds and default bodies use.
    pub module: usize,
    /// The interface's own type parameters (`iterator<T>` has one named `T`), as `Ty::Param` in its signatures.
    pub params: Vec<String>,
    pub bounds: Vec<Vec<Bound>>,
    pub requires: Vec<Bound>,
    /// The associated types declared as `type Name` in the interface body, in declaration order
    /// (`spec/associated-types.md`, AT1).
    pub assoc: Vec<String>,
    /// The bounds of each of `assoc`, parallel to it (`type Iter: Iterator<T>`), written with the interface's
    /// parameters as `Ty::Param`. Every binding must meet them, and a projection of the type meets them
    /// (`spec/associated-types.md`, AT1).
    pub assoc_bounds: Vec<Vec<Bound>>,
    pub methods: Vec<IfaceMethod>,
}

pub(crate) struct GenericAdt {
    pub name: String,
    /// The module that declares the type.
    pub module: usize,
    /// Package-private: other packages cannot name it.
    pub is_priv: bool,
    pub is_enum: bool,
    pub params: Vec<String>,
    pub bounds: Vec<Vec<Bound>>,
    /// The default type of each parameter, when it was written (`struct Pool<A: Allocator = Global>`), as a
    /// type expression resolved when a use leaves the argument out (`spec/allocators.md`, AL5).
    pub defaults: Vec<Option<ast::Type>>,
    /// Index into the template list of structs or of enums.
    pub decl: usize,
    /// Where the type name is declared, for diagnostics.
    pub decl_span: Span,
    /// The instance whose arguments are its own parameters. Its fields are the pattern that struct literals and
    /// variant constructors are matched against to infer the arguments.
    pub identity: (bool, usize),
}

pub(crate) struct GenericFn {
    pub name: String,
    /// The module that declares the function, whose names its body uses.
    pub module: usize,
    pub is_unsafe: bool,
    pub params: Vec<String>,
    pub bounds: Vec<Vec<Bound>>,
    pub decl: usize,
    /// The symbolic instance; its signature is the pattern that call arguments are matched against.
    pub identity: FuncId,
    /// The receiver type of a generic extension method, with the parameters as `Ty::Param`; `None` for an
    /// ordinary generic function. An instance's `self` type is this with the arguments substituted.
    pub recv: Option<Ty>,
    /// Whether a parameter is written `impl I`, which adds a hidden type parameter the call infers: such a
    /// function takes no explicit type arguments (`spec/arguments.md`, TA4).
    pub hidden: bool,
    /// The function's `where` predicates (`spec/const-generics.md`, CG11): for each, the hidden generic function
    /// that computes it and the predicate's span. Each call with known arguments evaluates them while compiling.
    pub preds: Vec<(usize, carrot_diag::Span)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Head {
    Plain((bool, usize)),
    Generic(usize),
    /// A built-in type (`[T]`, `String`, `i32`): the one entry of [`ImplInfo::args`] is the head as written, with
    /// the impl's names as `Ty::Param` (`spec/impls.md`, IM10).
    Builtin,
}

/// One `Type: Interface { ... }` block, for answering "does this type implement that interface".
pub(crate) struct ImplInfo {
    pub head: Head,
    pub iface: usize,
    /// The interface's type arguments, resolved in the impl's scope (`T` in `Wrapper<T>: Iterator<T>`).
    pub iface_args: Vec<Ty>,
    /// The names the impl gives the type's arguments (`T` in `Wrapper<T>: Describe where T: Describe`).
    pub params: Vec<String>,
    /// The type's arguments as the impl writes them, with the impl's own names as `Ty::Param` (`[i32, B]` for
    /// `Pair<i32, B>`). The impl applies to the instances these match (`spec/impls.md`, IM1); empty for a type that
    /// is not generic.
    pub args: Vec<Ty>,
    pub wheres: Vec<(String, Vec<Bound>)>,
    /// The parameters that occur only in the interface's arguments and the `where` clause, not in the type
    /// (`T` in `Option<C>: FromIterator<Option<T>> where C: FromIterator<T>`): a bound with the interface binds them,
    /// and each method takes them as type parameters of its own (`spec/impls.md`, IM11).
    pub free: Vec<String>,
    /// The associated type bindings of the block (`type Item = T`), resolved with the impl's type parameters as
    /// `Ty::Param` (`spec/associated-types.md`, AT2).
    pub assoc: Vec<(String, Ty)>,
    pub span: Span,
}

/// A generic method, as the checker needs it: which template instantiates it, its identity function (whose
/// signature is the inference pattern), and its own type parameters and bounds.
#[derive(Clone)]
pub(crate) struct GenericMethod {
    pub(crate) template: usize,
    pub(crate) identity: FuncId,
    pub(crate) params: Vec<String>,
    pub(crate) bounds: Vec<Vec<Bound>>,
    /// Whether a parameter is written `impl I` (see [`GenericFn::hidden`]).
    pub(crate) hidden: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum Request {
    Adt(usize, Vec<Ty>),
    Func(usize, Vec<Ty>),
    /// An instance of the generic method whose template is [`crate::session::Templates::methods`] entry `usize`,
    /// for these method-level type arguments.
    Method(usize, Vec<Ty>),
    /// A deferred method of a struct or enum, by the type's key and the method's name (`Globals::method`); the next
    /// pass creates its function.
    DeferredMethod((bool, usize), String),
    /// The default method of an interface for a built-in receiver type that has no impl block; the next pass
    /// creates its template from the interface declaration.
    BuiltinMethodTemplate {
        iface: usize,
        method: usize,
        self_ty: Ty,
        iface_args: Vec<Ty>,
    },
}

/// The function id that stands for a call inside symbolic code, which has no code to call.
pub(crate) const SYMBOLIC_CALL: FuncId = FuncId(usize::MAX);

impl Globals {
    /// E0141: the arguments of a generic type instantiation must meet the bounds on its parameters. An argument
    /// that still mentions a type parameter is left to the symbolic check of the enclosing body.
    ///
    /// Returns `false` when a `Send` or `Sync` bound is not met, so the caller does not create an instance whose
    /// methods would report the same failure again from inside the standard library.
    pub(crate) fn check_adt_bounds(&self, template: usize, args: &[Ty], span: Span, diags: &mut Diagnostics) -> bool {
        self.check_adt_bounds_upto(template, args, args.len(), span, diags)
    }

    /// `check_adt_bounds`, but only the first `checked` arguments meet their bounds. A trailing default is left to
    /// the use site: while impl headers are declared, `Global: Allocator` may not exist yet.
    pub(crate) fn check_adt_bounds_upto(
        &self,
        template: usize,
        args: &[Ty],
        checked: usize,
        span: Span,
        diags: &mut Diagnostics,
    ) -> bool {
        let mut ok = true;
        let info = &self.generic_adts[template];
        let subst: Vec<(String, Ty)> = info.params.iter().cloned().zip(args.iter().cloned()).collect();
        // A `std` container owns what it holds, so a view cannot be its element (E0120, `spec/memory-rules.md`, SC2).
        let pkg = &self.packages[self.package_of(info.module)];
        if pkg.name == "std" && matches!(info.name.rsplit('.').next(), Some("Shared")) {
            for arg in args.iter().take(1) {
                crate::types::check_storable(arg, span, &format!("an element of a `{}`", info.name), diags);
            }
        }
        // A map owns its keys and values, so they cannot be views either; an instance whose arguments are inferred
        // (`Map.from([("a", 1)])`) is checked here, a written one where the type is resolved.
        if Some(template) == self.lang_map || Some(template) == self.lang_map_into_iter {
            for (arg, what) in args.iter().zip(["a `Map` key", "a `Map` value"]) {
                if arg.is_second_class() {
                    crate::types::check_storable(arg, span, what, diags);
                    ok = false;
                }
            }
        }
        for ((pname, bounds), arg) in info.params.iter().zip(&info.bounds).zip(args).take(checked) {
            if self.ty_has_param(arg) {
                continue;
            }
            for bound in bounds {
                if !self.satisfies_with(arg, bound, &[], &subst) {
                    let (code, message) = self.bound_unmet(arg, bound, &[], &format!("`{pname}` of `{}`", info.name));
                    diags.error(code, span, message);
                    ok &= code != Code::NOT_SEND;
                }
            }
        }
        ok
    }

    /// The instance of a generic type for these arguments. If there is none yet, asks for it and gives `Error`
    /// for now.
    pub(crate) fn adt_instance_ty(&self, template: usize, args: Vec<Ty>) -> Ty {
        if args.contains(&Ty::Error) {
            return Ty::Error;
        }
        match self.adt_instances.get(&(template, args.clone())) {
            Some(&(is_enum, id)) => {
                if is_enum {
                    Ty::Enum(self.enum_refs[id].clone())
                } else {
                    Ty::Struct(self.struct_refs[id].clone())
                }
            }
            None => {
                self.requests.borrow_mut().push(Request::Adt(template, args));
                Ty::Error
            }
        }
    }

    /// The function `name` of an impl block for the instance of generic type `template` that keeps its parameters
    /// without defaults open and fills the ones with defaults (`List<T> { ... }` of `List<T, A = Global>`). A call
    /// written without type arguments infers them from its parameters (`List.from([1, 2])`). The lowest instance
    /// wins, so the answer does not depend on the order of the table.
    pub(crate) fn default_instance_method(&self, template: usize, name: &str) -> Option<tir::FuncId> {
        let info = &self.generic_adts[template];
        // A parameter without a default stays the template's own parameter, so the bindings the call infers name
        // it; one with a default is whatever the block wrote.
        let open = |i: usize, t: &Ty| {
            info.defaults.get(i).is_some_and(Option::is_some)
                || matches!(t, Ty::Param(p) if info.params.get(i).is_some_and(|q| **p == **q))
        };
        self.adt_origin
            .iter()
            .filter(|(_, (t, args))| *t == template && args.iter().enumerate().all(|(i, a)| open(i, a)))
            .map(|(key, _)| *key)
            .filter(|key| self.has_method(*key, name))
            .min()
            .and_then(|key| self.method(key, name))
    }

    /// `Option<t>`, the instance of `std`'s enum. `Ty::Error` while the instance is not allocated yet or `std` does
    /// not declare one.
    pub(crate) fn option_ty(&self, t: Ty) -> Ty {
        match self.lang_option {
            Some(template) => self.adt_instance_ty(template, vec![t]),
            None => Ty::Error,
        }
    }

    /// `List<elem, alloc>`, the instance of `std`'s struct. `Ty::Error` while the instance is not allocated yet.
    pub(crate) fn list_ty(&self, elem: Ty, alloc: tir::Alloc) -> Ty {
        let Some(template) = self.lang_list else { return Ty::Error };
        let alloc_ty = match alloc {
            tir::Alloc::Global => match &self.global_alloc_ty {
                Some(global) => global.clone(),
                None => return Ty::Error,
            },
            tir::Alloc::Value(t) => *t,
        };
        self.adt_instance_ty(template, vec![elem, alloc_ty])
    }

    /// `Map<key, value, alloc>`, the instance of `std`'s struct. `Ty::Error` while the instance is not allocated yet.
    pub(crate) fn map_ty(&self, key: Ty, value: Ty, alloc: tir::Alloc) -> Ty {
        let Some(template) = self.lang_map else { return Ty::Error };
        let alloc_ty = match alloc {
            tir::Alloc::Global => match &self.global_alloc_ty {
                Some(global) => global.clone(),
                None => return Ty::Error,
            },
            tir::Alloc::Value(t) => *t,
        };
        self.adt_instance_ty(template, vec![key, value, alloc_ty])
    }

    /// The key type, value type, and allocator of a `Map` instance, `None` when `ty` is not one.
    pub(crate) fn map_parts(&self, ty: &Ty) -> Option<(Ty, Ty, tir::Alloc)> {
        let (template, args) = self.origin_of(ty)?;
        (Some(*template) == self.lang_map).then(|| (args[0].clone(), args[1].clone(), self.alloc_of(args[2].clone())))
    }

    /// `List<elem>` with the default allocator.
    pub(crate) fn list_of(&self, elem: Ty) -> Ty {
        self.list_ty(elem, tir::Alloc::Global)
    }

    /// `ArrayIntoIter<elem, n>`, the owning iterator of an array.
    pub(crate) fn array_into_iter_ty(&self, elem: Ty, n: u64) -> Ty {
        let Some(template) = self.lang_array_into_iter else { return Ty::Error };
        // A length written with a const parameter is an interned expression; as an argument it is the expression.
        let len = if n >= crate::consteval::SYM_LEN {
            match self.len_expr(n) {
                Some(expr) => self.const_ty(expr),
                None => return Ty::Error,
            }
        } else {
            Ty::Const(i128::from(n))
        };
        self.adt_instance_ty(template, vec![elem, len])
    }

    /// `IterMut<source>`: the mutable iterator over the collection `source` views exclusively.
    pub(crate) fn iter_mut_ty(&self, source: Ty) -> Ty {
        match self.lang_iter_mut {
            Some(template) => self.adt_instance_ty(template, vec![source]),
            None => Ty::Error,
        }
    }

    /// `Range<inner>` or `RangeInclusive<inner>`.
    pub(crate) fn range_ty(&self, inner: Ty, inclusive: bool) -> Ty {
        match self.lang_range[usize::from(inclusive)] {
            Some(template) => self.adt_instance_ty(template, vec![inner]),
            None => Ty::Error,
        }
    }

    /// The endpoint type and inclusiveness of a range instance, `None` when `ty` is not one.
    pub(crate) fn range_parts(&self, ty: &Ty) -> Option<(Ty, bool)> {
        let (template, args) = self.origin_of(ty)?;
        let slot = self.lang_range[..2].iter().position(|t| *t == Some(*template))?;
        Some((args[0].clone(), slot == 1))
    }

    /// The element type and allocator of a `List` instance, `None` when `ty` is not one.
    pub(crate) fn list_parts(&self, ty: &Ty) -> Option<(Ty, tir::Alloc)> {
        let (template, args) = self.origin_of(ty)?;
        (Some(*template) == self.lang_list).then(|| (args[0].clone(), self.alloc_of(args[1].clone())))
    }

    /// `Result<ok, err>`, the instance of `std`'s enum.
    pub(crate) fn result_ty(&self, ok: Ty, err: Ty) -> Ty {
        match self.lang_result {
            Some(template) => self.adt_instance_ty(template, vec![ok, err]),
            None => Ty::Error,
        }
    }

    /// `Some(v)` of type `ty`, an `Option` instance: variant 1, field 0.
    pub(crate) fn mk_some(v: tir::Expr, ty: Ty, span: Span) -> tir::Expr {
        tir::Expr { kind: tir::ExprKind::Variant(1, vec![(0, v)]), ty, span }
    }

    /// `None` of type `ty`, an `Option` instance: variant 0.
    pub(crate) fn mk_none(ty: Ty, span: Span) -> tir::Expr {
        tir::Expr { kind: tir::ExprKind::Variant(0, Vec::new()), ty, span }
    }

    /// `Ok(v)` (variant 0) or `Err(v)` (variant 1) of type `ty`, a `Result` instance.
    pub(crate) fn mk_result(ok: bool, v: tir::Expr, ty: Ty, span: Span) -> tir::Expr {
        tir::Expr { kind: tir::ExprKind::Variant(usize::from(!ok), vec![(0, v)]), ty, span }
    }

    /// The payload of an `Option` instance.
    pub(crate) fn option_payload(&self, ty: &Ty) -> Option<Ty> {
        let (template, args) = self.origin_of(ty)?;
        (Some(*template) == self.lang_option).then(|| args[0].clone())
    }

    /// The `Ok` and `Err` types of a `Result` instance.
    pub(crate) fn result_parts(&self, ty: &Ty) -> Option<(Ty, Ty)> {
        let (template, args) = self.origin_of(ty)?;
        (Some(*template) == self.lang_result).then(|| (args[0].clone(), args[1].clone()))
    }

    /// The generic type and arguments a struct or enum instance came from.
    pub(crate) fn origin_of(&self, ty: &Ty) -> Option<&(usize, Vec<Ty>)> {
        self.adt_origin.get(&adt_key(ty)?)
    }

    /// Whether a type mentions a type parameter, so it belongs to symbolic code.
    pub(crate) fn ty_has_param(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Param(_) => true,
            // An unresolved projection belongs to symbolic code; it is resolved once the self type is concrete.
            Ty::Projection { .. } | Ty::TryFromError { .. } | Ty::FieldOf { .. } => true,
            Ty::Const(v) => *v >= crate::consteval::SYM_CONST,
            Ty::Array(inner, n) => *n >= crate::consteval::SYM_LEN || self.ty_has_param(inner),
            Ty::Ref { inner, .. } | Ty::Slice(inner) | Ty::CPtr(inner) => self.ty_has_param(inner),
            Ty::Heap(inner, alloc) => {
                self.ty_has_param(inner) || alloc.allocator_ty().is_some_and(|a| self.ty_has_param(a))
            }
            Ty::Fn { sig, .. } => sig.params.iter().any(|t| self.ty_has_param(t)) || self.ty_has_param(&sig.ret),
            Ty::Any(a) => a.args.iter().any(|t| self.ty_has_param(t)),
            Ty::Tuple(ts) => ts.iter().any(|t| self.ty_has_param(t)),
            Ty::Struct(_) | Ty::Enum(_) => match self.origin_of(ty) {
                Some((_, args)) => args.iter().any(|a| self.ty_has_param(a)),
                None => false,
            },
            _ => false,
        }
    }

    /// Maximum nesting depth of type constructors across `args`, memoized over generic ADT instances and `Rc<FnSig>`.
    pub(crate) fn max_type_depth(&self, args: &[Ty]) -> usize {
        let mut adt_memo = std::collections::HashMap::new();
        let mut sig_memo = std::collections::HashMap::new();
        args.iter().map(|t| self.ty_depth_with(t, &mut adt_memo, &mut sig_memo)).max().unwrap_or(0)
    }

    /// Nesting depth of `ty`: `0` for leaf types, `1 + max(child)` for compound types and instantiated ADTs.
    pub(crate) fn ty_depth(&self, ty: &Ty) -> usize {
        let mut adt_memo = std::collections::HashMap::new();
        let mut sig_memo = std::collections::HashMap::new();
        self.ty_depth_with(ty, &mut adt_memo, &mut sig_memo)
    }

    fn ty_depth_with(
        &self,
        ty: &Ty,
        adt_memo: &mut std::collections::HashMap<(bool, usize), usize>,
        sig_memo: &mut std::collections::HashMap<usize, usize>,
    ) -> usize {
        match ty {
            Ty::Ref { inner, .. } | Ty::Slice(inner) | Ty::Array(inner, _) | Ty::CPtr(inner) => {
                1 + self.ty_depth_with(inner, adt_memo, sig_memo)
            }
            Ty::Heap(inner, alloc) => {
                let inner_d = self.ty_depth_with(inner, adt_memo, sig_memo);
                let alloc_d = alloc.allocator_ty().map_or(0, |a| self.ty_depth_with(a, adt_memo, sig_memo));
                1 + inner_d.max(alloc_d)
            }
            Ty::Tuple(ts) => 1 + ts.iter().map(|t| self.ty_depth_with(t, adt_memo, sig_memo)).max().unwrap_or(0),
            Ty::Fn { sig, .. } => {
                let key = std::sync::Arc::as_ptr(sig) as usize;
                if let Some(&cached) = sig_memo.get(&key) {
                    return cached;
                }
                let params_d = sig.params.iter().map(|t| self.ty_depth_with(t, adt_memo, sig_memo)).max().unwrap_or(0);
                let ret_d = self.ty_depth_with(&sig.ret, adt_memo, sig_memo);
                let d = 1 + params_d.max(ret_d);
                sig_memo.insert(key, d);
                d
            }
            Ty::Any(a) => 1 + a.args.iter().map(|t| self.ty_depth_with(t, adt_memo, sig_memo)).max().unwrap_or(0),
            Ty::Projection { self_ty, args, .. } => {
                let s = self.ty_depth_with(self_ty, adt_memo, sig_memo);
                let a = args.iter().map(|t| self.ty_depth_with(t, adt_memo, sig_memo)).max().unwrap_or(0);
                1 + s.max(a)
            }
            Ty::TryFromError { self_ty: a, source: b } | Ty::FieldOf { base: a, name: b } => {
                let s = self.ty_depth_with(a, adt_memo, sig_memo);
                let src = self.ty_depth_with(b, adt_memo, sig_memo);
                1 + s.max(src)
            }
            Ty::Struct(_) | Ty::Enum(_) => {
                let Some(key) = adt_key(ty) else { return 0 };
                if let Some(&cached) = adt_memo.get(&key) {
                    return cached;
                }
                let d = match self.adt_origin.get(&key) {
                    Some((_, args)) => {
                        1 + args.iter().map(|a| self.ty_depth_with(a, adt_memo, sig_memo)).max().unwrap_or(0)
                    }
                    None => 0,
                };
                adt_memo.insert(key, d);
                d
            }
            _ => 0,
        }
    }

    /// Reports `E0181` when instantiating `name` exceeds `MAX_TYPE_DEPTH`, naming both the generic and the site.
    pub(crate) fn report_depth_limit(
        &self,
        diags: &mut Diagnostics,
        span: Span,
        what: &str,
        name: &str,
        decl_span: Option<Span>,
        depth: usize,
    ) {
        let limit = crate::instances::MAX_TYPE_DEPTH;
        let d = diags.error(
            Code::INSTANTIATION_LIMIT,
            span,
            format!(
                "recursion limit reached while instantiating `{name}`: type argument nests {depth} levels deep (limit is {limit})"
            ),
        );
        d.label(span, format!("instantiates `{name}` past the depth limit of {limit}"));
        if let Some(decl) = decl_span {
            d.label(decl, format!("generic {what} `{name}` declared here"));
        }
        d.help("a generic function or type may be instantiating itself with an ever larger type");
    }

    /// Matches a type written with type parameters (`pat`) against an actual type, recording what each parameter
    /// stands for. A parameter keeps its first binding.
    pub(crate) fn unify(&self, pat: &Ty, act: &Ty, bindings: &mut Vec<(String, Ty)>) {
        match (pat, act) {
            (_, Ty::Error | Ty::Never) => {}
            (Ty::Param(n), _) => {
                if !bindings.iter().any(|(m, _)| m == &**n) {
                    bindings.push((n.to_string(), act.clone()));
                }
            }
            (Ty::Ref { inner: p, .. }, Ty::Ref { inner: a, .. })
            | (Ty::Slice(p), Ty::Slice(a))
            | (Ty::CPtr(p), Ty::CPtr(a)) => self.unify(p, a, bindings),
            (Ty::Heap(p, pa), Ty::Heap(a, aa)) => {
                self.unify(p, a, bindings);
                self.unify_alloc(pa, aa, bindings);
            }
            (Ty::Array(p, pn), Ty::Array(a, an)) => {
                self.unify(p, a, bindings);
                self.unify_len(*pn, *an, bindings);
            }
            // A closure value is usable where the same signature at a lower capability is expected (CL5), so the
            // actual kind must be at least as capable as the declared one: an `Fn` closure meets `FnMut`/`FnOnce`.
            (Ty::Fn { sig: psig, kind: pk, borrowed: pb, .. }, Ty::Fn { sig: asig, kind: ak, borrowed: ab, .. })
                if ak.at_least(*pk) && pb == ab && psig.params.len() == asig.params.len() =>
            {
                for (p, a) in psig.params.iter().zip(&asig.params) {
                    self.unify(p, a, bindings);
                }
                self.unify(&psig.ret, &asig.ret, bindings);
            }
            (Ty::Tuple(ps), Ty::Tuple(acts)) if ps.len() == acts.len() => {
                for (p, a) in ps.iter().zip(acts) {
                    self.unify(p, a, bindings);
                }
            }
            // `any I` instances unify when they name the same interface with the same arguments.
            (Ty::Any(p), Ty::Any(a)) if p.iface == a.iface && p.args.len() == a.args.len() => {
                for (p, a) in p.args.iter().zip(&a.args) {
                    self.unify(p, a, bindings);
                }
            }
            (Ty::Struct(_), Ty::Struct(_)) | (Ty::Enum(_), Ty::Enum(_)) => {
                if let (Some((pt, pargs)), Some((at, aargs))) = (self.origin_of(pat), self.origin_of(act))
                    && pt == at
                {
                    for (p, a) in pargs.iter().zip(aargs) {
                        self.unify(p, a, bindings);
                    }
                }
            }
            _ => {}
        }
    }

    /// Matches the allocators of two container types. A pattern allocator parameter binds to the default
    /// allocator when the actual container stores none.
    fn unify_alloc(&self, pat: &carrot_tir::Alloc, act: &carrot_tir::Alloc, bindings: &mut Vec<(String, Ty)>) {
        match (pat.allocator_ty(), act.allocator_ty()) {
            (Some(p), Some(a)) => self.unify(p, a, bindings),
            (Some(p), None) => {
                if let Some(global) = &self.global_alloc_ty {
                    self.unify(p, global, bindings);
                }
            }
            (None, _) => {}
        }
    }

    /// Replaces type parameters by the types in `env`.
    pub(crate) fn subst_ty(&self, ty: &Ty, env: &[(String, Ty)]) -> Ty {
        let go = |t: &Ty| Box::new(self.subst_ty(t, env));
        match ty {
            Ty::Param(n) => env.iter().find(|(m, _)| m == &**n).map(|(_, t)| t.clone()).unwrap_or_else(|| ty.clone()),
            Ty::Ref { mutable, inner } => Ty::Ref { mutable: *mutable, inner: go(inner) },
            Ty::Slice(t) => Ty::Slice(go(t)),
            Ty::Array(t, n) if *n >= crate::consteval::SYM_LEN => match self.subst_len(*n, env) {
                Some(len) => Ty::Array(go(t), len),
                None => Ty::Error,
            },
            Ty::Array(t, n) => Ty::Array(go(t), *n),
            Ty::Const(v) if *v >= crate::consteval::SYM_CONST => self.subst_const(*v, env),
            Ty::Heap(t, a) => Ty::Heap(go(t), self.subst_alloc(a, env)),
            Ty::CPtr(t) => Ty::CPtr(go(t)),
            Ty::Fn { sig, kind, borrowed, send } => Ty::Fn {
                sig: std::sync::Arc::new(FnSig {
                    variadic: sig.variadic,
                    params: sig.params.iter().map(|t| self.subst_ty(t, env)).collect(),
                    ret: Box::new(self.subst_ty(&sig.ret, env)),
                }),
                kind: *kind,
                borrowed: *borrowed,
                send: send.clone(),
            },
            Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| self.subst_ty(t, env)).collect()),
            // The error of a conversion resolves once the target is concrete (TF9). A missing conversion is reported
            // where the bound was checked, so it stays silent here.
            Ty::TryFromError { self_ty, source } => {
                let new_self = self.subst_ty(self_ty, env);
                let new_source = self.subst_ty(source, env);
                if matches!(new_self, Ty::Param(_) | Ty::Error)
                    || self.ty_has_param(&new_self)
                    || self.ty_has_param(&new_source)
                {
                    return Ty::TryFromError { self_ty: Box::new(new_self), source: Box::new(new_source) };
                }
                self.try_from_error_of(&new_self, &new_source).unwrap_or(Ty::Error)
            }
            // A field type resolves once the base is concrete and the name known (`spec/reflection.md`, RFL15). A
            // missing field is reported where the instance's signature or body names it, so it stays silent here.
            Ty::FieldOf { base, name } => {
                let base = self.subst_ty(base, env);
                let name = self.subst_ty(name, env);
                let text = match name {
                    Ty::Const(v) => carrot_tir::const_str(v),
                    _ => None,
                };
                match text {
                    _ if base == Ty::Error || name == Ty::Error => Ty::Error,
                    Some(text) if !self.ty_has_param(&base) => self.field_ty_of(&base, text).unwrap_or(Ty::Error),
                    _ => Ty::FieldOf { base: Box::new(base), name: Box::new(name) },
                }
            }
            // A projection normalizes to the implementation's binding once the self type is concrete
            // (`spec/associated-types.md`, AT3, AT4). With a bare parameter (or an error) it stays opaque.
            Ty::Projection { self_ty, iface, iface_name, args, name } => {
                let new_self = self.subst_ty(self_ty, env);
                let new_args: Vec<Ty> = args.iter().map(|a| self.subst_ty(a, env)).collect();
                if !matches!(new_self, Ty::Param(_) | Ty::Error) {
                    match self.impl_assoc(*iface, &new_args, &new_self, name) {
                        Some(Some(ty)) => return ty,
                        // The impl exists but does not bind the associated type: E0144 was already reported, so
                        // this stays silent.
                        Some(None) => return Ty::Error,
                        None => {}
                    }
                }
                Ty::Projection {
                    self_ty: Box::new(new_self),
                    iface: *iface,
                    iface_name: iface_name.clone(),
                    args: new_args,
                    name: name.clone(),
                }
            }
            Ty::Any(a) => {
                let args: Vec<Ty> = a.args.iter().map(|t| self.subst_ty(t, env)).collect();
                if args == a.args { ty.clone() } else { Ty::Any(self.any_iface(a.iface, args)) }
            }
            Ty::Struct(_) | Ty::Enum(_) => match self.origin_of(ty) {
                Some((template, args)) => {
                    let args = args.iter().map(|a| self.subst_ty(a, env)).collect();
                    self.adt_instance_ty(*template, args)
                }
                None => ty.clone(),
            },
            _ => ty.clone(),
        }
    }

    pub(crate) fn subst_param(&self, p: &ParamSig, env: &[(String, Ty)]) -> ParamSig {
        ParamSig { ty: self.subst_ty(&p.ty, env), ..p.clone() }
    }

    // ----- bounds ---------------------------------------------------------------------------

    /// Everything a bound brings with it: `Ord` brings `Eq`, `Copy` brings `Clone`, and an interface brings what
    /// it requires, with the interface's type parameters replaced by the bound's arguments.
    pub(crate) fn bound_closure(&self, bound: &Bound) -> Vec<Bound> {
        let mut out = Vec::new();
        let mut stack = vec![bound.clone()];
        while let Some(b) = stack.pop() {
            if out.contains(&b) {
                continue;
            }
            match &b {
                Bound::Ord => stack.push(Bound::Eq),
                Bound::Copy => stack.push(Bound::Clone),
                Bound::User(i, args) => {
                    let iface = &self.interfaces[*i];
                    let subst: Vec<(String, Ty)> = iface.params.iter().cloned().zip(args.iter().cloned()).collect();
                    for r in &iface.requires {
                        stack.push(self.subst_bound(r, &subst));
                    }
                }
                _ => {}
            }
            out.push(b);
        }
        out
    }

    /// A bound with the type parameters in `subst` replaced (a user interface's arguments).
    /// Whether the type parameter `name` occurs in `bound`.
    pub(crate) fn bound_mentions(&self, bound: &Bound, name: &str) -> bool {
        let probe = [(name.to_string(), Ty::Param("\u{0}probe".into()))];
        self.subst_bound(bound, &probe) != *bound
    }

    pub(crate) fn subst_bound(&self, bound: &Bound, subst: &[(String, Ty)]) -> Bound {
        match bound {
            Bound::User(i, args) => Bound::User(*i, args.iter().map(|a| self.subst_ty(a, subst)).collect()),
            Bound::From(source) => Bound::From(self.subst_ty(source, subst)),
            Bound::TryFrom(source) => Bound::TryFrom(self.subst_ty(source, subst)),
            Bound::Projected(ty, inner) => {
                Bound::Projected(self.subst_ty(ty, subst), Box::new(self.subst_bound(inner, subst)))
            }
            other => other.clone(),
        }
    }

    pub(crate) fn bound_name(&self, bound: &Bound) -> String {
        match bound {
            Bound::User(i, args) => {
                let name = &self.interfaces[*i].name;
                if args.is_empty() {
                    name.clone()
                } else {
                    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
                    format!("{name}<{}>", args.join(", "))
                }
            }
            Bound::Copy => "Copy".into(),
            Bound::Clone => "Clone".into(),
            Bound::Eq => "Eq".into(),
            Bound::Ord => "Ord".into(),
            Bound::Hash => "Hash".into(),
            Bound::Default => "Default".into(),
            Bound::From(source) => format!("From<{source}>"),
            Bound::TryFrom(source) => format!("TryFrom<{source}>"),
            Bound::Fn(i, kind) => self.fn_sig_name(*i, *kind),
            Bound::ConstOf(ty) => format!("const {ty}"),
            Bound::Projected(ty, inner) => format!("{ty}: {}", self.bound_name(inner)),
        }
    }

    /// The bounds the environment gives `ty` (spec/associated-types.md, AT7): a type parameter's own bounds, without
    /// the projected bounds written beside it, or, for a projection, the bounds a `where` clause puts on exactly that
    /// projection. Any other type has none, so it is met only by its own impls and the built-in rules.
    pub(crate) fn env_bounds_of(&self, ty: &Ty, env: &Env) -> Vec<Bound> {
        match ty {
            Ty::Param(name) => env
                .iter()
                .filter(|(n, _)| n == &**name)
                .flat_map(|(_, bs)| bs.iter().filter(|b| !matches!(b, Bound::Projected(..))).cloned())
                .collect(),
            Ty::Projection { self_ty, iface, args, name, .. } => {
                let mut bounds: Vec<Bound> = env
                    .iter()
                    .flat_map(|(_, bs)| {
                        bs.iter().filter_map(|b| match b {
                            Bound::Projected(p, inner) if p == ty => Some((**inner).clone()),
                            _ => None,
                        })
                    })
                    .collect();
                // The bounds the interface declares on the associated type (`type Iter: Iterator<T>`), with its
                // parameters replaced by the projection's arguments (`spec/associated-types.md`, AT1).
                if let Some(info) = self.interfaces.get(*iface)
                    && let Some(k) = info.assoc.iter().position(|a| a == &**name)
                {
                    let mut subst: Vec<(String, Ty)> = info.params.iter().cloned().zip(args.iter().cloned()).collect();
                    subst.push(("Self".to_string(), (**self_ty).clone()));
                    bounds.extend(info.assoc_bounds[k].iter().map(|b| self.subst_bound(b, &subst)));
                }
                bounds
            }
            _ => Vec::new(),
        }
    }

    /// Whether a bound in scope (`have`) provides the required bound (`want`). User interfaces compare their
    /// type arguments; closure bounds compare their signatures after `subst`.
    fn bound_provides(&self, have: &Bound, want: &Bound, subst: &[(String, Ty)]) -> bool {
        match (have, want) {
            (Bound::User(i, a), Bound::User(j, b)) => i == j && self.bound_args_match(a, b),
            (Bound::Fn(hi, hk), Bound::Fn(wi, wk)) => {
                hk.at_least(*wk) && self.bound_fn_sig(*hi, subst) == self.bound_fn_sig(*wi, subst)
            }
            (h, w) => h == w,
        }
    }

    /// Whether two interface argument lists describe the same types. An unresolved `Error` matches anything so a
    /// reported mistake does not cascade.
    pub(crate) fn bound_args_match(&self, a: &[Ty], b: &[Ty]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x == y || *x == Ty::Error || *y == Ty::Error)
    }

    /// `Fn(A, B): R` for a closure bound signature.
    fn fn_sig_name(&self, index: usize, kind: FnKind) -> String {
        let sig = &self.fn_bounds.borrow()[index];
        let params: Vec<String> = sig.params.iter().map(|p| p.to_string()).collect();
        format!("{}({}): {}", kind.name(), params.join(", "), sig.ret)
    }

    /// The signature a closure bound stands for, with the type parameters in `subst` replaced.
    pub(crate) fn bound_fn_sig(&self, index: usize, subst: &[(String, Ty)]) -> FnSig {
        let sig = self.fn_bounds.borrow()[index].clone();
        FnSig {
            variadic: false,
            params: sig.params.iter().map(|p| self.subst_ty(p, subst)).collect(),
            ret: Box::new(self.subst_ty(&sig.ret, subst)),
        }
    }

    /// The signature a call through `ty` uses, when its type or its bounds provide one.
    pub(crate) fn fn_call_sig(&self, ty: &Ty, env: &Env) -> Option<(FnSig, FnKind)> {
        match ty {
            Ty::Fn { sig, kind, .. } => Some(((**sig).clone(), *kind)),
            Ty::Param(name) => env.iter().find(|(n, _)| n == &**name).and_then(|(_, bounds)| {
                bounds.iter().find_map(|b| match b {
                    Bound::Fn(i, kind) => Some((self.bound_fn_sig(*i, &[]), *kind)),
                    _ => None,
                })
            }),
            _ => None,
        }
    }

    /// Resolves a bound written in a generic parameter list, a `where` clause, `requires`, or a derive. A user
    /// interface may be named through a module (`T: sh.Describe`), and `Fn(...)`/`FnMut(...)`/`FnOnce(...)` are the
    /// closure bounds. `subst` is what the enclosing declaration's type parameters stand for.
    pub(crate) fn resolve_bound(
        &self,
        ty: &ast::Type,
        subst: &[(String, Ty)],
        module: usize,
        diags: &mut Diagnostics,
    ) -> Option<Bound> {
        self.resolve_bound_in(ty, None, subst, module, diags)
    }

    /// Resolves a bound with an optional enclosing `Self` type (inside a method, impl block, or interface).
    pub(crate) fn resolve_bound_in(
        &self,
        ty: &ast::Type,
        self_ty: Option<&Ty>,
        subst: &[(String, Ty)],
        module: usize,
        diags: &mut Diagnostics,
    ) -> Option<Bound> {
        if let ast::TypeKind::Fn { kind, params, ret } = &ty.kind {
            if matches!(kind, ast::FnKind::C | ast::FnKind::CVariadic) {
                diags
                    .error(
                        Code::C_ABI,
                        ty.span,
                        "a C function-pointer type is a concrete parameter type, not a closure interface bound (CF1)",
                    )
                    .label(ty.span, "write this type directly on the parameter");
                return None;
            }
            let params: Vec<Ty> =
                params.iter().map(|p| self.resolve_type_in(p, self_ty, subst, module, diags)).collect();
            let ret = ret.as_ref().map(|r| self.resolve_type_in(r, self_ty, subst, module, diags)).unwrap_or(Ty::Unit);
            let sig = FnSig { variadic: false, params, ret: Box::new(ret) };
            let mut bounds = self.fn_bounds.borrow_mut();
            // A signature that names an instance of a generic type that does not exist yet holds `Error`; it is
            // resolved again once the instance does (`Sema::refresh_fn_bounds`), so it gets an entry of its own.
            if format!("{sig:?}").contains("Error") {
                bounds.push(sig);
                let index = bounds.len() - 1;
                self.fn_bound_srcs.borrow_mut().push((index, ty.clone(), subst.to_vec(), module));
                return Some(Bound::Fn(index, ast_kind(*kind)));
            }
            let index = bounds.iter().position(|b| *b == sig).unwrap_or_else(|| {
                bounds.push(sig);
                bounds.len() - 1
            });
            return Some(Bound::Fn(index, ast_kind(*kind)));
        }
        // `any`/`impl` are types, not interfaces, and a bound names an interface.
        if let ast::TypeKind::Any(_) = &ty.kind {
            diags.error(
                Code::NOT_AN_INTERFACE,
                ty.span,
                "`any Interface` cannot be used as a bound; write the interface itself",
            );
            return None;
        }
        if let ast::TypeKind::Impl(_) = &ty.kind {
            diags.error(
                Code::IMPL_NOT_PARAMETER,
                ty.span,
                "`impl Interface` is only allowed on a parameter or a return type",
            );
            return None;
        }
        let ast::TypeKind::Path(segs) = &ty.kind else {
            diags.error(Code::UNSUPPORTED, ty.span, "this kind of bound is not implemented in this compiler yet"); // e9000: bound-non-path
            return None;
        };
        let Some(first) = segs.first() else {
            diags.error(Code::UNSUPPORTED, ty.span, "this kind of bound is not implemented in this compiler yet"); // e9000: bound-empty
            return None;
        };
        // A plain name: a built-in interface, or one in scope.
        if segs.len() == 1 {
            let name = first.name.name.as_str();
            if name == "From" || name == "TryFrom" {
                if first.args.len() != 1 {
                    let message = format!("`{name}` takes 1 type argument, but {} were given", first.args.len());
                    diags.error(Code::TYPE_MISMATCH, ty.span, message);
                    return None;
                }
                let source = self.resolve_type_in(&first.args[0], self_ty, subst, module, diags);
                return Some(if name == "From" { Bound::From(source) } else { Bound::TryFrom(source) });
            }
            let builtin = match name {
                "Copy" => Some(Bound::Copy),
                "Clone" => Some(Bound::Clone),
                "Eq" => Some(Bound::Eq),
                "Ord" => Some(Bound::Ord),
                "Hash" => Some(Bound::Hash),
                "Default" => Some(Bound::Default),
                "Drop" => {
                    diags.error(
                        Code::UNSUPPORTED, // e9000: bound-drop-from
                        ty.span,
                        format!("`{name}` as a bound is not implemented in this compiler yet"),
                    );
                    return None;
                }
                _ => None,
            };
            if let Some(bound) = builtin {
                if !first.args.is_empty() {
                    diags.error(Code::TYPE_MISMATCH, ty.span, format!("`{name}` takes no type arguments"));
                    return None;
                }
                return Some(bound);
            }
            let found = match self.iface_name(module, name) {
                Some(i) => i,
                None => {
                    diags.error(Code::UNKNOWN_NAME, ty.span, format!("unknown interface `{name}`"));
                    return None;
                }
            };
            return self.check_generic_bound(found, &first.args, self_ty, subst, module, ty.span, diags);
        }
        let names: Vec<String> = segs[..segs.len() - 1].iter().map(|s| s.name.name.clone()).collect();
        let Some(target) = self.resolve_module_path(module, &names) else {
            diags.error(Code::UNKNOWN_NAME, ty.span, format!("unknown module `{}`", names.join(".")));
            return None;
        };
        let last = segs.last().expect("the path has a last segment");
        let name = last.name.name.as_str();
        if self.package_of(target) != self.package_of(module)
            && self.modules[target].iface_priv.get(name).copied().unwrap_or(false)
        {
            diags.error(Code::PRIVATE_ITEM, last.name.span, format!("interface `{name}` is `priv` in another package"));
        }
        match self.exported_iface(target, name) {
            Some(i) => self.check_generic_bound(i, &last.args, self_ty, subst, target, ty.span, diags),
            None => {
                diags.error(Code::UNKNOWN_NAME, last.name.span, format!("unknown interface `{name}`"));
                None
            }
        }
    }

    /// Resolves the type arguments of a generic bound (`Iterator<i32>`) and checks their number. An interface
    /// without parameters takes no arguments.
    #[allow(clippy::too_many_arguments)]
    fn check_generic_bound(
        &self,
        iface: usize,
        args: &[ast::Type],
        self_ty: Option<&Ty>,
        subst: &[(String, Ty)],
        module: usize,
        span: Span,
        diags: &mut Diagnostics,
    ) -> Option<Bound> {
        let info = &self.interfaces[iface];
        if args.len() != info.params.len() {
            diags.error(
                Code::TYPE_MISMATCH,
                span,
                format!("`{}` takes {} type argument(s), but {} were given", info.name, info.params.len(), args.len()),
            );
            return None;
        }
        let args: Vec<Ty> = args.iter().map(|a| self.resolve_type_in(a, self_ty, subst, module, diags)).collect();
        Some(Bound::User(iface, args))
    }

    /// Resolves `any Interface` (spec/existentials.md, AN2/AN12). The written interface is a type path with
    /// optional type arguments; anything that is not an interface is E0200, object safety is checked later by
    /// [`Globals::check_any_uses`], and the instance is interned so `Ty::Any` has a stable identity.
    pub(crate) fn resolve_any(
        &self,
        inner: &ast::Type,
        span: Span,
        self_ty: Option<&Ty>,
        subst: &[(String, Ty)],
        module: usize,
        diags: &mut Diagnostics,
    ) -> Ty {
        let ast::TypeKind::Path(segs) = &inner.kind else {
            diags.error(Code::NOT_AN_INTERFACE, span, "`any` needs an interface name, not this type");
            return Ty::Error;
        };
        let Some(first) = segs.first() else {
            diags.error(Code::NOT_AN_INTERFACE, span, "`any` needs an interface name");
            return Ty::Error;
        };
        if segs.len() == 1 {
            let name = first.name.name.as_str();
            if BUILTIN_INTERFACES.contains(&name) {
                diags.error(
                    Code::NOT_AN_INTERFACE,
                    span,
                    format!("`{name}` is a built-in bound, not an interface; `any` needs an interface"),
                );
                return Ty::Error;
            }
            if subst.iter().any(|(n, _)| n == name) {
                diags.error(Code::NOT_AN_INTERFACE, span, format!("`{name}` is a type, not an interface"));
                return Ty::Error;
            }
            // A name may be both an interface and a type: `any Name` names the interface, so the
            // interface lookup comes first; only when there is no interface is the type rejection reported.
            if let Some(iface) = self.iface_name(module, name) {
                return self.any_type_of(iface, &first.args, self_ty, subst, module, span, diags);
            }
            if self.type_name(module, name).is_some()
                || crate::builtins::builtin_type(name).is_some()
                || matches!(name, "Option" | "Result" | "List" | "Map" | "Heap" | "CPtr" | "Range" | "RangeInclusive")
            {
                diags.error(Code::NOT_AN_INTERFACE, span, format!("`{name}` is a type, not an interface"));
                return Ty::Error;
            }
            diags.error(Code::UNKNOWN_NAME, span, format!("unknown interface `{name}`"));
            return Ty::Error;
        }
        let names: Vec<String> = segs[..segs.len() - 1].iter().map(|s| s.name.name.clone()).collect();
        let Some(target) = self.resolve_module_path(module, &names) else {
            diags.error(Code::UNKNOWN_NAME, span, format!("unknown module `{}`", names.join(".")));
            return Ty::Error;
        };
        let last = segs.last().expect("the path has a last segment");
        let name = last.name.name.as_str();
        if self.package_of(target) != self.package_of(module)
            && self.modules[target].iface_priv.get(name).copied().unwrap_or(false)
        {
            diags.error(Code::PRIVATE_ITEM, span, format!("interface `{name}` is `priv` in another package"));
        }
        match self.exported_iface(target, name) {
            Some(iface) => self.any_type_of(iface, &last.args, self_ty, subst, target, span, diags),
            None => {
                if self.exported_type(target, name).is_some() {
                    diags.error(Code::NOT_AN_INTERFACE, span, format!("`{name}` is a type, not an interface"));
                } else {
                    diags.error(Code::UNKNOWN_NAME, span, format!("unknown interface `{name}`"));
                }
                Ty::Error
            }
        }
    }

    /// The `Ty::Any` for interface `iface` with the written arguments, after interning the instance.
    #[allow(clippy::too_many_arguments)]
    fn any_type_of(
        &self,
        iface: usize,
        args: &[ast::Type],
        self_ty: Option<&Ty>,
        subst: &[(String, Ty)],
        module: usize,
        span: Span,
        diags: &mut Diagnostics,
    ) -> Ty {
        match self.check_generic_bound(iface, args, self_ty, subst, module, span, diags) {
            Some(Bound::User(iface, args)) => {
                let any = self.any_iface(iface, args);
                self.record_any_use(&any, span);
                Ty::Any(any)
            }
            Some(_) => {
                diags.error(Code::NOT_AN_INTERFACE, span, "`any` needs an interface");
                Ty::Error
            }
            None => Ty::Error,
        }
    }

    /// Whether values of `ty` meet `bound`. `env` gives the bounds of the type parameters in scope.
    pub(crate) fn satisfies(&self, ty: &Ty, bound: &Bound, env: &Env) -> bool {
        self.satisfies_with(ty, bound, env, &[])
    }

    /// `satisfies`, with the type parameters of the enclosing declaration replaced by `subst`. A closure bound's
    /// signature may name other type parameters (`F: Fn(T): T`), so a call checks the substituted signature.
    /// Whether a value of `from` converts into `to` (FR7): a built-in pair (FR1), a `From` block of `to` whose source
    /// is `from`, or, for a type parameter `to`, a `From` bound in `env`.
    pub(crate) fn converts_into(&self, to: &Ty, from: &Ty, env: &Env) -> bool {
        if *from == Ty::Error {
            return true;
        }
        match to {
            Ty::Error => true,
            Ty::Param(name) => self.bound_in_env(name, &Bound::From(from.clone()), env),
            _ => {
                crate::fncx::conversion::lossless_from(to, from)
                    || self.conversions_into(to, "from").iter().any(|c| c.source == *from)
            }
        }
    }

    /// Whether a value of type `from` converts into `to` through `TryFrom` (`spec/stdlib.md`, TF7): an integer `to`
    /// takes any integer (TF4), and any other `to` needs a `TryFrom` block whose source is `from`.
    pub(crate) fn try_converts_into(&self, to: &Ty, from: &Ty, env: &Env) -> bool {
        if *from == Ty::Error {
            return true;
        }
        match to {
            Ty::Error => true,
            Ty::Param(name) => self.bound_in_env(name, &Bound::TryFrom(from.clone()), env),
            Ty::Int(_) if matches!(from, Ty::Int(_)) => true,
            _ => self.conversions_into(to, "try_from").iter().any(|c| c.source == *from),
        }
    }

    /// The error type of `to`'s `try_from` from `source` (`spec/stdlib.md`, TF9): `TryFromIntError` for an integer
    /// target (TF4, TF5), and otherwise the `E` of the block's `Result<to, E>`. `None` when there is no conversion.
    pub(crate) fn try_from_error_of(&self, to: &Ty, source: &Ty) -> Option<Ty> {
        if let (Ty::Int(_), Ty::Int(_)) = (to, source) {
            return self.try_from_int_error_ty.clone();
        }
        let block = self.conversions_into(to, "try_from").into_iter().find(|c| c.source == *source)?;
        self.result_parts(&self.sigs[block.func.0].ret).map(|(_, err)| err)
    }

    pub(crate) fn satisfies_with(&self, ty: &Ty, bound: &Bound, env: &Env, subst: &[(String, Ty)]) -> bool {
        // A projected bound is about its projection, under `subst`; the argument it sits beside is not consulted.
        if let Bound::Projected(projection, inner) = bound {
            let subject = self.subst_ty(projection, subst);
            return self.satisfies_with(&subject, inner, env, subst);
        }
        let want = self.subst_bound(bound, subst);
        match ty {
            Ty::Error | Ty::Never => true,
            // A parameter meets only what its bounds provide. A projection meets what the projected bounds on it provide
            // (AT7); without one it falls through to the rules for types, which know nothing of it.
            Ty::Param(_) => self
                .env_bounds_of(ty, env)
                .iter()
                .any(|b| self.bound_closure(b).iter().any(|have| self.bound_provides(have, &want, subst))),
            Ty::Projection { .. }
                if self
                    .env_bounds_of(ty, env)
                    .iter()
                    .any(|b| self.bound_closure(b).iter().any(|have| self.bound_provides(have, &want, subst))) =>
            {
                true
            }
            _ => match want {
                Bound::Copy => self.is_copy(ty),
                Bound::Clone => self.is_clone_in(ty, env),
                Bound::Eq => self.has_eq_in(ty, env),
                Bound::Ord => self.has_ord_in(ty, env),
                Bound::Hash => self.has_hash_in(ty, env),
                Bound::Default => self.has_default_in(ty, env),
                Bound::From(source) => self.converts_into(ty, &source, env),
                Bound::TryFrom(source) => self.try_converts_into(ty, &source, env),
                Bound::User(i, args) => self.implements(ty, i, &args, env),
                Bound::Fn(i, kind) => match ty {
                    Ty::Fn { sig, kind: actual, .. } => **sig == self.bound_fn_sig(i, subst) && actual.at_least(kind),
                    _ => false,
                },
                Bound::ConstOf(_) => matches!(ty, Ty::Const(_)),
                Bound::Projected(..) => unreachable!("a projected bound is checked above"),
            },
        }
    }

    /// Whether a struct or enum has a `Type: Interface<Args> { ... }` block for a user interface, with its `where`
    /// clauses met. A built-in collection satisfies the standard iterator protocol without an impl block.
    fn implements(&self, ty: &Ty, iface: usize, args: &[Ty], env: &Env) -> bool {
        // `Send` and `Sync` are derived from the type's parts unless the type declares them itself
        // (`spec/shared.md`, SH4).
        if let Some(sync) = self.marker_kind(iface) {
            if matches!(ty, Ty::Struct(_) | Ty::Enum(_)) && self.has_impl_head(ty, iface) {
                return self.impl_blocks_cover(ty, iface, args, env);
            }
            return self.marker_violation(ty, sync, env).is_none();
        }
        // An `any I` satisfies `I` itself and every interface `I` requires, through its vtable (AN8).
        if let Ty::Any(a) = ty {
            return self.any_satisfies(a, iface, args);
        }
        // An `impl I` return value satisfies the interface it names and what that interface requires, and nothing
        // else: its concrete type is not visible (spec/existentials.md, AN4).
        if let Ty::Struct(a) = ty
            && let Some(o) = self.opaque_for_struct(a.id)
        {
            let want = Bound::User(iface, args.to_vec());
            return self.bound_closure(&o.bound).iter().any(|have| self.bound_provides(have, &want, &[]));
        }
        if (Some(iface) == self.display_iface || Some(iface) == self.debug_iface)
            && let Some(answer) = self.builtin_formattable(ty, Some(iface) == self.debug_iface, iface, env)
        {
            return answer;
        }
        // The built-in types implement the serialization interfaces without a block (SER14).
        if (Some(iface) == self.serialize_iface || Some(iface) == self.deserialize_iface)
            && let Some(answer) = self.builtin_serial(ty, iface, Some(iface) == self.deserialize_iface, env)
        {
            return answer;
        }
        if Some(iface) == self.from_iterator_iface
            && let Some(answer) = self.builtin_from_iterator(ty, args, env)
        {
            return answer;
        }
        // A view satisfies what its target does: a chain is generic over the view type of its source, and its
        // bounds (`D: Index<T>`) ask about the borrowed collection (`spec/iterators.md` IT12). A mutable view
        // carries a mutable iterator's source, whose bounds (`D: IndexMut<T>`) do the same (IT15).
        if let Ty::Ref { inner, .. } = ty {
            return self.implements(inner, iface, args, env);
        }
        if let Some(have) = self.builtin_iface_args(ty, iface, env) {
            return self.bound_args_match(&have, args);
        }
        self.impl_blocks_cover(ty, iface, args, env)
    }

    /// Whether some impl block of `iface` covers the struct or enum `ty`, with its `where` clauses met.
    pub(crate) fn impl_blocks_cover(&self, ty: &Ty, iface: usize, args: &[Ty], env: &Env) -> bool {
        let key = adt_key(ty);
        self.impls.iter().any(|info| {
            if info.iface != iface {
                return false;
            }
            if info.head == Head::Builtin {
                let Some(subst) = self.builtin_impl_match(info, ty) else { return false };
                let Some(subst) = self.bind_free_params(info, subst, args) else { return false };
                let have: Vec<Ty> = info.iface_args.iter().map(|a| self.subst_ty(a, &subst)).collect();
                return self.bound_args_match(&have, args) && self.impl_wheres_met(info, &subst, env);
            }
            let Some(key) = key else { return false };
            let subst: Vec<(String, Ty)> = match info.head {
                Head::Plain(k) => {
                    if k != key {
                        return false;
                    }
                    Vec::new()
                }
                Head::Generic(template) => match self.adt_origin.get(&key) {
                    Some((t, cargs)) if *t == template => match self.match_impl_args(&info.params, &info.args, cargs) {
                        Some(subst) => subst,
                        None => return false,
                    },
                    _ => return false,
                },
                Head::Builtin => unreachable!("a built-in head is matched above"),
            };
            let Some(subst) = self.bind_free_params(info, subst, args) else { return false };
            let have: Vec<Ty> = info.iface_args.iter().map(|a| self.subst_ty(a, &subst)).collect();
            self.bound_args_match(&have, args) && self.impl_wheres_met(info, &subst, env)
        })
    }

    /// The substitution of an impl block on a built-in type when its head covers `ty` (`spec/impls.md`, IM10).
    pub(crate) fn builtin_impl_match(&self, info: &ImplInfo, ty: &Ty) -> Option<Vec<(String, Ty)>> {
        if *ty == Ty::Error {
            return None;
        }
        self.match_impl_args(&info.params, &info.args, std::slice::from_ref(ty))
    }

    /// Whether an impl block's `where` clauses hold for a substitution of its parameters, with the bounds of `env`
    /// in scope for an argument that is a type parameter.
    pub(crate) fn impl_wheres_met(&self, info: &ImplInfo, subst: &[(String, Ty)], env: &Env) -> bool {
        info.wheres.iter().all(|(n, bounds)| match info.params.iter().position(|p| p == n).and_then(|i| subst.get(i)) {
            // A `where` bound may name the impl's other parameters (`F: Fn(T): U`), so the check uses them.
            Some((_, arg)) => bounds.iter().all(|b| self.satisfies_with(arg, b, env, subst)),
            None => true,
        })
    }

    /// The substitution of an impl block's parameters when the block covers the concrete type `ty`, or `None` when
    /// it does not apply (`spec/impls.md`, IM1-IM2).
    fn impl_match(&self, info: &ImplInfo, ty: &Ty) -> Option<Vec<(String, Ty)>> {
        if info.head == Head::Builtin {
            return self.builtin_impl_match(info, ty);
        }
        let key = adt_key(ty)?;
        match info.head {
            Head::Builtin => None,
            Head::Plain(k) => (k == key).then(Vec::new),
            Head::Generic(template) => {
                let (t, cargs) = self.adt_origin.get(&key)?;
                if *t != template {
                    return None;
                }
                self.match_impl_args(&info.params, &info.args, cargs)
            }
        }
    }

    /// Whether an impl block's `where` clauses hold for a substitution of its parameters.
    fn impl_wheres_hold(&self, info: &ImplInfo, subst: &[(String, Ty)]) -> bool {
        info.wheres.iter().all(|(n, bounds)| {
            match info.params.iter().position(|p| p == n).and_then(|i| subst.get(i)) {
                // A bound on an argument that still mentions a type parameter is assumed met in symbolic code;
                // the concrete instance checks it again (`spec/impls.md`, IM2).
                Some((_, arg)) => {
                    self.ty_has_param(arg) || bounds.iter().all(|b| self.satisfies_with(arg, b, &[], subst))
                }
                None => true,
            }
        })
    }

    /// The binding an impl of `iface` gives its associated type `name` for `self_ty`, with the block's parameters
    /// substituted (`spec/associated-types.md`, AT3). `Some(Some(ty))` when an impl applies and binds it,
    /// `Some(None)` when an impl applies but does not bind it (E0144 was reported on the block), and `None` when no
    /// impl applies.
    pub(crate) fn impl_assoc(&self, iface: usize, iface_args: &[Ty], self_ty: &Ty, name: &str) -> Option<Option<Ty>> {
        for info in &self.impls {
            if info.iface != iface {
                continue;
            }
            let Some(subst) = self.impl_match(info, self_ty) else { continue };
            if !self.impl_wheres_hold(info, &subst) {
                continue;
            }
            let have: Vec<Ty> = info.iface_args.iter().map(|a| self.subst_ty(a, &subst)).collect();
            if !self.bound_args_match(&have, iface_args) {
                continue;
            }
            return Some(info.assoc.iter().find(|(n, _)| n == name).map(|(_, ty)| self.subst_ty(ty, &subst)));
        }
        None
    }

    /// The interfaces the program implements for the concrete type `self_ty` that declare the associated type
    /// `name`, with their type arguments and the binding each impl gives it. Used by an unqualified projection
    /// (`spec/associated-types.md`, AT3); one entry per interface.
    pub(crate) fn assoc_candidates_for(&self, self_ty: &Ty, name: &str) -> Vec<(usize, Vec<Ty>, Option<Ty>)> {
        let mut out: Vec<(usize, Vec<Ty>, Option<Ty>)> = Vec::new();
        for info in &self.impls {
            if !self.interfaces[info.iface].assoc.iter().any(|n| n == name) {
                continue;
            }
            let Some(subst) = self.impl_match(info, self_ty) else { continue };
            if !self.impl_wheres_hold(info, &subst) {
                continue;
            }
            if out.iter().any(|(i, _, _)| *i == info.iface) {
                continue;
            }
            let args: Vec<Ty> = info.iface_args.iter().map(|a| self.subst_ty(a, &subst)).collect();
            let binding = info.assoc.iter().find(|(n, _)| n == name).map(|(_, ty)| self.subst_ty(ty, &subst));
            out.push((info.iface, args, binding));
        }
        out
    }

    /// The interfaces among the bounds of type parameter `param` (their `requires` closure included) that declare
    /// the associated type `name`, with their type arguments (`spec/associated-types.md`, AT3).
    pub(crate) fn assoc_candidates_in_env(&self, param: &str, name: &str, env: &Env) -> Vec<(usize, Vec<Ty>)> {
        let mut out: Vec<(usize, Vec<Ty>)> = Vec::new();
        for (n, bounds) in env {
            if n != param {
                continue;
            }
            for bound in bounds {
                for b in self.bound_closure(bound) {
                    if let Bound::User(i, args) = b
                        && self.interfaces[i].assoc.iter().any(|a| a == name)
                        && !out.iter().any(|(j, _)| *j == i)
                    {
                        out.push((i, args));
                    }
                }
            }
        }
        out
    }

    /// Whether the box's interface is `iface`, or requires it with matching arguments (AN2, AN8).
    fn any_satisfies(&self, any: &AnyRef, iface: usize, args: &[Ty]) -> bool {
        let Some((stored_iface, stored_args)) = self.any.borrow().ifaces.get(any.id).cloned() else {
            return false;
        };
        let want = Bound::User(iface, args.to_vec());
        self.bound_closure(&Bound::User(stored_iface, stored_args))
            .iter()
            .any(|have| self.bound_provides(have, &want, &[]))
    }

    /// Whether a built-in type implements `Display` or (`debug`) `Debug` without an impl block, or `None` for a
    /// struct or enum, which implements them with a block or a derive (spec/format.md).
    fn builtin_formattable(&self, ty: &Ty, debug: bool, iface: usize, env: &Env) -> Option<bool> {
        let part = |t: &Ty| self.satisfies_with(t, &Bound::User(iface, Vec::new()), env, &[]);
        Some(match ty {
            Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char | Ty::Str | Ty::String | Ty::Error | Ty::Never => true,
            Ty::Ref { inner, .. } => part(inner),
            Ty::Unit => debug,
            Ty::Heap(t, _) => debug && part(t),
            Ty::Tuple(ts) => debug && (2..=4).contains(&ts.len()) && ts.iter().all(part),
            Ty::Struct(_) | Ty::Enum(_) => return None,
            _ => false,
        })
    }

    /// Whether `<`, `>`, `<=`, and `>=` apply to values of `ty` through `Ord`.
    pub(crate) fn has_ord(&self, ty: &Ty) -> bool {
        self.has_ord_in(ty, &[])
    }

    /// `has_ord` with the bounds of the type parameters in scope (issue #69).
    pub(crate) fn has_ord_in(&self, ty: &Ty, env: &Env) -> bool {
        match ty {
            Ty::Unit | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Error | Ty::Never => true,
            Ty::Str | Ty::String => true,
            Ty::Param(_) | Ty::Projection { .. } => self.env_provides(ty, &Bound::Ord, env),
            Ty::Tuple(ts) => ts.iter().all(|t| self.has_ord_in(t, env)),
            // A fixed-size array orders lexicographically.
            Ty::Array(t, _) => self.has_ord_in(t, env),
            // A derived `Ord`, or a hand-written `Ord` implementation (whose `==` is `eq_from_order` unless it has its own).
            Ty::Struct(_) | Ty::Enum(_) => self.has_derived_ord_in(ty, env) || self.implements_ord_iface(ty, env),
            _ => false,
        }
    }

    /// Whether `ty` is a struct or enum whose derived `Ord` holds.
    pub(crate) fn has_derived_ord_in(&self, ty: &Ty, env: &Env) -> bool {
        match ty {
            Ty::Struct(a) => {
                let s = &self.structs[a.id];
                s.derives.ord
                    && self.with_derive_guard(ty, crate::globals::DeriveQuery::Ord, || {
                        s.fields.iter().all(|f| self.has_ord_in(&f.ty, env))
                    })
            }
            Ty::Enum(a) => {
                let e = &self.enums[a.id];
                e.derives.ord
                    && self.with_derive_guard(ty, crate::globals::DeriveQuery::Ord, || {
                        e.variants.iter().all(|v| v.fields.iter().all(|f| self.has_ord_in(&f.ty, env)))
                    })
            }
            _ => false,
        }
    }

    /// Whether `==` on `ty` comes from its order: it implements the `Ord` interface and has no equality of its
    /// own, so two values are equal when neither is less (`Ord` brings `Eq`, `spec/derives.md`, issue #918).
    pub(crate) fn eq_from_order(&self, ty: &Ty, env: &Env) -> bool {
        let derived = match ty {
            Ty::Struct(a) => self.structs[a.id].derives.eq,
            Ty::Enum(a) => self.enums[a.id].derives.eq,
            _ => return false,
        };
        !derived && self.implements_ord_iface(ty, env) && !self.implements_eq_iface(ty, env)
    }

    /// Whether a user type implements the `Eq` interface by hand (a derived `Eq` is not one: `has_derived_eq_in`).
    pub(crate) fn implements_eq_iface(&self, ty: &Ty, env: &Env) -> bool {
        self.op_ifaces.as_ref().is_some_and(|ops| self.implements(ty, ops.eq, &[], env))
    }

    /// Whether a user type implements the `Ord` interface by hand. Such a type satisfies an `Ord` bound:
    /// its `lt` is the order, which is how `Reverse<T>` plugs into a container or a sort that asks for `T: Ord`.
    pub(crate) fn implements_ord_iface(&self, ty: &Ty, env: &Env) -> bool {
        self.op_ifaces.as_ref().is_some_and(|ops| self.implements(ty, ops.ord, &[], env))
    }

    /// Whether a user type implements the `Clone` interface by hand (`spec/derives.md`, issue #1191).
    pub(crate) fn implements_clone_iface(&self, ty: &Ty, env: &Env) -> bool {
        self.clone_iface.is_some_and(|iface| self.implements(ty, iface, &[], env))
    }

    /// Whether a user type implements the `Default` interface by hand (`spec/derives.md`, issue #1191).
    pub(crate) fn implements_default_iface(&self, ty: &Ty, env: &Env) -> bool {
        self.default_iface.is_some_and(|iface| self.implements(ty, iface, &[], env))
    }

    /// Whether a user type implements the `Hash` interface by hand (`spec/derives.md`, issue #1191).
    pub(crate) fn implements_hash_iface(&self, ty: &Ty, env: &Env) -> bool {
        self.hash_iface.is_some_and(|iface| self.implements(ty, iface, &[], env))
    }

    /// Whether values of `ty` implement `Debug`, for the derive requirement.
    pub(crate) fn has_debug(&self, ty: &Ty) -> bool {
        match self.debug_iface {
            Some(iface) => self.satisfies(ty, &Bound::User(iface, Vec::new()), &[]),
            None => true,
        }
    }

    /// Whether `x.hash()` applies to values of `ty`.
    pub(crate) fn has_hash(&self, ty: &Ty) -> bool {
        self.has_hash_in(ty, &[])
    }

    /// `has_hash` with the bounds of the type parameters in scope (issue #69).
    pub(crate) fn has_hash_in(&self, ty: &Ty, env: &Env) -> bool {
        // A list hashes its elements in order (`spec/stdlib.md`, "Interface coverage").
        if let Some((t, _)) = self.list_parts(ty) {
            return self.has_hash_in(&t, env);
        }
        // A map hashes its entries in any order (`spec/stdlib.md`, "Interface coverage").
        if let Some((k, v, _)) = self.map_parts(ty) {
            return self.has_hash_in(&k, env) && self.has_hash_in(&v, env);
        }
        match ty {
            Ty::Unit | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Error | Ty::Never => true,
            // Text hashes its bytes (`spec/derives.md`, `Hash`).
            Ty::Str | Ty::String => true,
            Ty::Param(_) | Ty::Projection { .. } => self.env_provides(ty, &Bound::Hash, env),
            Ty::Tuple(ts) => ts.iter().all(|t| self.has_hash_in(t, env)),
            // A fixed-size array hashes its elements in order.
            Ty::Array(t, _) => self.has_hash_in(t, env),
            Ty::Struct(a) => {
                let s = &self.structs[a.id];
                self.implements_hash_iface(ty, env)
                    || (s.derives.hash
                        && self.with_derive_guard(ty, crate::globals::DeriveQuery::Hash, || {
                            s.fields.iter().all(|f| self.has_hash_in(&f.ty, env))
                        }))
            }
            Ty::Enum(a) => {
                let e = &self.enums[a.id];
                self.implements_hash_iface(ty, env)
                    || (e.derives.hash
                        && self.with_derive_guard(ty, crate::globals::DeriveQuery::Hash, || {
                            e.variants.iter().all(|v| v.fields.iter().all(|f| self.has_hash_in(&f.ty, env)))
                        }))
            }
            _ => false,
        }
    }

    /// Whether the bounds the environment gives `ty` (a parameter's or a projection's) provide `bound`.
    pub(crate) fn env_provides(&self, ty: &Ty, bound: &Bound, env: &Env) -> bool {
        self.env_bounds_of(ty, env)
            .iter()
            .any(|b| self.bound_closure(b).iter().any(|have| self.bound_provides(have, bound, &[])))
    }

    /// Whether a type parameter's bounds provide `bound`.
    pub(crate) fn bound_in_env(&self, name: &str, bound: &Bound, env: &Env) -> bool {
        env.iter().any(|(n, bounds)| {
            n == name
                && bounds.iter().any(|b| self.bound_closure(b).iter().any(|have| self.bound_provides(have, bound, &[])))
        })
    }

    /// Whether `Type.default()` applies.
    pub(crate) fn has_default(&self, ty: &Ty) -> bool {
        self.has_default_in(ty, &[])
    }

    /// `has_default` with the bounds of the type parameters in scope (issues #69 and #1191).
    pub(crate) fn has_default_in(&self, ty: &Ty, env: &Env) -> bool {
        // The default list is empty and belongs to the default allocator, like the default map.
        if let Some((_, alloc)) = self.list_parts(ty) {
            return alloc.is_global();
        }
        // The default map is empty and belongs to the default allocator.
        if let Some((_, _, alloc)) = self.map_parts(ty) {
            return alloc.is_global();
        }
        // `Option<T>` defaults to `None`, whatever `T` is.
        if self.option_payload(ty).is_some() {
            return true;
        }
        match ty {
            Ty::Unit
            | Ty::Bool
            | Ty::Char
            | Ty::Int(_)
            | Ty::Float(_)
            | Ty::Str
            | Ty::String
            | Ty::Error
            | Ty::Never => true,
            Ty::Param(_) | Ty::Projection { .. } => self.env_provides(ty, &Bound::Default, env),
            Ty::Tuple(ts) => ts.iter().all(|t| self.has_default_in(t, env)),
            Ty::Struct(a) => {
                let s = &self.structs[a.id];
                self.implements_default_iface(ty, env)
                    || (s.derives.default
                        && self.with_derive_guard(ty, crate::globals::DeriveQuery::Default, || {
                            s.fields.iter().all(|f| self.has_default_in(&f.ty, env))
                        }))
            }
            Ty::Enum(a) => {
                if self.implements_default_iface(ty, env) {
                    return true;
                }
                let e = &self.enums[a.id];
                if !e.derives.default {
                    return false;
                }
                let mut defaults = e.variants.iter().filter(|v| v.default_span.is_some());
                match (defaults.next(), defaults.next()) {
                    (Some(v), None) => self.with_derive_guard(ty, crate::globals::DeriveQuery::Default, || {
                        v.fields.iter().all(|f| self.has_default_in(&f.ty, env))
                    }),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// The method `name` that the bounds of a type parameter provide: its parameters (the receiver first, if it
    /// has one) and result, with `Self` replaced by the parameter, whether it has a receiver, and whether it is
    /// `unsafe`.
    pub(crate) fn bound_method(&self, recv: &Ty, name: &str, env: &Env) -> Option<(Signature, bool, bool)> {
        for bound in self.env_bounds_of(recv, env) {
            for b in self.bound_closure(&bound) {
                let Bound::User(i, args) = b else { continue };
                let iface = &self.interfaces[i];
                if let Some(m) = iface.methods.iter().find(|m| m.name == name) {
                    // `Self` is the receiver and the interface's parameters are the bound's arguments.
                    let mut subst: Vec<(String, Ty)> = vec![("Self".to_string(), recv.clone())];
                    subst.extend(iface.params.iter().cloned().zip(args.iter().cloned()));
                    let sig = &m.sig;
                    let params = sig.params.iter().map(|p| self.subst_param(p, &subst)).collect();
                    let ret = self.subst_ty(&sig.ret, &subst);
                    return Some((Signature::new(params, ret, sig.has_self), sig.has_self, m.is_unsafe));
                }
            }
        }
        None
    }

    /// Whether the bounds of the type parameter `recv` provide `name` as an associated constant (AT8).
    pub(crate) fn bound_const(&self, recv: &Ty, name: &str, env: &Env) -> bool {
        for bound in self.env_bounds_of(recv, env) {
            for b in self.bound_closure(&bound) {
                let Bound::User(i, _) = b else { continue };
                if let Some(m) = self.interfaces[i].methods.iter().find(|m| m.name == name) {
                    return m.is_const;
                }
            }
        }
        false
    }

    /// The own type parameters of the method `name` that the bounds of a type parameter provide, when it has any
    /// (`fn from_iter<I: Iterator<T>>(own it: I): Self`, or the default `fn map<U, F: FnMut(T): U>` of `Iterator<T>`).
    /// The result is the names, their bounds with the interface's parameters replaced by the bound's arguments, and
    /// those replacements themselves, which a caller seeds its inference with. `None` for a method without its own
    /// type parameters.
    pub(crate) fn bound_method_generics(&self, recv: &Ty, name: &str, env: &Env) -> Option<BoundMethodGenerics> {
        for bound in self.env_bounds_of(recv, env) {
            for b in self.bound_closure(&bound) {
                let Bound::User(i, args) = b else { continue };
                let iface = &self.interfaces[i];
                let Some(m) = iface.methods.iter().find(|m| m.name == name) else { continue };
                if !m.generic {
                    return None;
                }
                let subst: Vec<(String, Ty)> = iface.params.iter().cloned().zip(args.iter().cloned()).collect();
                let bounds =
                    m.bounds.iter().map(|bs| bs.iter().map(|b| self.subst_bound(b, &subst)).collect()).collect();
                return Some((m.params.clone(), bounds, subst));
            }
        }
        None
    }

    /// `name` for one more instance: the spelling itself the first time, and `name#2`, `name#3`, ... after that.
    pub(crate) fn unique_instance_name(&mut self, name: String) -> String {
        let count = self.instance_name_counts.or_insert(name.clone(), 0);
        *count += 1;
        if *count == 1 { name } else { format!("{name}#{count}") }
    }

    /// `Self`-free spelling of a type for names of instances: `Stack<i32>`.
    pub(crate) fn instance_name(name: &str, args: &[Ty]) -> String {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        format!("{name}<{}>", args.join(", "))
    }
}

/// The index of the type parameter a projection starts from (`I` in `I.Item`), when `subject` is a projection on one of
/// `params`; `None` for any other type. A `where` predicate on such a projection is a projected bound on that parameter
/// (spec/associated-types.md, AT7).
pub(crate) fn projection_owner(subject: &Ty, params: &[&str]) -> Option<usize> {
    let Ty::Projection { self_ty, .. } = subject else { return None };
    let Ty::Param(name) = &**self_ty else { return None };
    params.iter().position(|p| *p == &**name)
}

pub(crate) fn param_ty(name: &str) -> Ty {
    Ty::Param(std::sync::Arc::from(name))
}

/// The typed-tree capability of a written closure type or bound.
pub(crate) fn ast_kind(kind: ast::FnKind) -> FnKind {
    match kind {
        ast::FnKind::C | ast::FnKind::CVariadic | ast::FnKind::Fn => FnKind::Fn,
        ast::FnKind::FnMut => FnKind::FnMut,
        ast::FnKind::FnOnce => FnKind::FnOnce,
    }
}

/// The position of the span used for diagnostics that have no better place (the whole program).
pub(crate) fn nowhere(file: carrot_diag::FileId) -> Span {
    Span::new(file, 0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use carrot_tir::{AdtRef, IntTy};

    fn param(name: &str) -> Ty {
        param_ty(name)
    }

    fn i32_() -> Ty {
        Ty::Int(IntTy::I32)
    }

    fn bool_() -> Ty {
        Ty::Bool
    }

    fn bindings(pat: &Ty, act: &Ty) -> Vec<(String, Ty)> {
        bindings_in(&Globals::default(), pat, act)
    }

    fn bindings_in(g: &Globals, pat: &Ty, act: &Ty) -> Vec<(String, Ty)> {
        let mut out = Vec::new();
        g.unify(pat, act, &mut out);
        out
    }

    use crate::testutil::lang_globals;

    fn closure_ty(kind: FnKind, ret: Ty) -> Ty {
        Ty::Fn {
            sig: std::sync::Arc::new(FnSig { variadic: false, params: vec![i32_()], ret: Box::new(ret) }),
            kind,
            borrowed: false,
            send: tir::FnSend::unknown(),
        }
    }

    #[test]
    fn a_closure_unifies_with_its_signature_at_a_higher_capability() {
        // An `Fn` closure value may fill a declared `FnMut` or `FnOnce` parameter (CL5), so unifying it binds
        // the declared signature's parameters: `fn once<U>(f: FnOnce(i32): U)` infers `U` from `|n| n * 2`.
        assert_eq!(
            bindings(&closure_ty(FnKind::FnOnce, param("U")), &closure_ty(FnKind::Fn, i32_())),
            vec![("U".to_string(), i32_())]
        );
        assert_eq!(
            bindings(&closure_ty(FnKind::FnMut, param("U")), &closure_ty(FnKind::Fn, i32_())),
            vec![("U".to_string(), i32_())]
        );
        // The other direction is not usable (CL5), so it binds nothing.
        assert_eq!(bindings(&closure_ty(FnKind::Fn, param("U")), &closure_ty(FnKind::FnMut, i32_())), vec![]);
    }

    /// A pattern, the actual type, and the bindings unifying them must produce.
    type Case = (Ty, Ty, Vec<(String, Ty)>);

    #[test]
    fn binds_a_parameter_to_the_actual_type() {
        assert_eq!(bindings(&param("T"), &i32_()), vec![("T".to_string(), i32_())]);
        // A parameter that already stands for a type is not a binding site.
        assert_eq!(bindings(&i32_(), &i32_()), vec![]);
        assert_eq!(bindings(&param("T"), &Ty::Str), vec![("T".to_string(), Ty::Str)]);
    }

    #[test]
    fn binds_parameters_in_nested_positions() {
        let mut g = lang_globals();
        let cases: Vec<Case> = vec![
            (g.test_option(param("T")), g.test_option(i32_()), vec![("T".into(), i32_())]),
            (
                g.test_result(param("T"), param("E")),
                g.test_result(i32_(), bool_()),
                vec![("T".into(), i32_()), ("E".into(), bool_())],
            ),
            (
                Ty::Heap(Box::new(param("T")), carrot_tir::Alloc::Global),
                Ty::Heap(Box::new(bool_()), carrot_tir::Alloc::Global),
                vec![("T".into(), bool_())],
            ),
            (
                Ty::Heap(Box::new(param("T")), carrot_tir::Alloc::Global),
                Ty::Heap(Box::new(i32_()), carrot_tir::Alloc::Global),
                vec![("T".into(), i32_())],
            ),
            (Ty::CPtr(Box::new(param("T"))), Ty::CPtr(Box::new(bool_())), vec![("T".into(), bool_())]),
            (Ty::Slice(Box::new(param("T"))), Ty::Slice(Box::new(Ty::Str)), vec![("T".into(), Ty::Str)]),
            (Ty::Array(Box::new(param("T")), 3), Ty::Array(Box::new(i32_()), 3), vec![("T".into(), i32_())]),
            (
                Ty::Ref { mutable: true, inner: Box::new(param("T")) },
                Ty::Ref { mutable: true, inner: Box::new(bool_()) },
                vec![("T".into(), bool_())],
            ),
            (
                Ty::Tuple(vec![param("A"), param("B")]),
                Ty::Tuple(vec![i32_(), Ty::Str]),
                vec![("A".into(), i32_()), ("B".into(), Ty::Str)],
            ),
        ];
        for (pat, act, want) in cases {
            assert_eq!(bindings_in(&g, &pat, &act), want, "unifying {pat} with {act}");
        }
    }

    #[test]
    fn keeps_the_first_binding_of_a_parameter() {
        let mut out = Vec::new();
        let pat = Ty::Tuple(vec![param("T"), param("T")]);
        let act = Ty::Tuple(vec![i32_(), bool_()]);
        Globals::default().unify(&pat, &act, &mut out);
        assert_eq!(out, vec![("T".to_string(), i32_())]);
    }

    #[test]
    fn error_and_never_actuals_bind_nothing() {
        let mut g = lang_globals();
        let pattern = g.test_option(param("T"));
        for actual in [Ty::Error, Ty::Never] {
            let mut out = Vec::new();
            g.unify(&param("T"), &actual, &mut out);
            assert!(out.is_empty(), "{actual}");
            // `Option<Error>` is `Error`, and `Option<!>` is an instance whose argument binds nothing.
            let wrapped = g.test_option(actual);
            let mut out = Vec::new();
            g.unify(&pattern, &wrapped, &mut out);
            assert!(out.is_empty());
        }
    }

    #[test]
    fn mismatched_shapes_bind_nothing() {
        let mut g = lang_globals();
        let option = g.test_option(param("T"));
        assert!(bindings_in(&g, &option, &Ty::Heap(Box::new(i32_()), carrot_tir::Alloc::Global)).is_empty());
        assert!(bindings(&Ty::Tuple(vec![param("T")]), &Ty::Tuple(vec![i32_(), bool_()])).is_empty());
        assert!(
            bindings(&Ty::Heap(Box::new(param("T")), carrot_tir::Alloc::Global), &Ty::CPtr(Box::new(i32_())))
                .is_empty()
        );
    }

    #[test]
    fn struct_and_enum_instances_unify_through_their_template() {
        let mut g = Globals::default();
        let pattern = Ty::Struct(AdtRef { id: 0, name: std::sync::Arc::from("Pair<T>"), second_class: false });
        let actual = Ty::Struct(AdtRef { id: 1, name: std::sync::Arc::from("Pair<i32>"), second_class: false });
        g.adt_origin.insert((false, 0), (7, vec![param("T")]));
        g.adt_origin.insert((false, 1), (7, vec![i32_()]));
        let mut out = Vec::new();
        g.unify(&pattern, &actual, &mut out);
        assert_eq!(out, vec![("T".to_string(), i32_())]);

        // A different template never unifies, even when both sides are structs.
        let other = Ty::Struct(AdtRef { id: 2, name: std::sync::Arc::from("Other<i32>"), second_class: false });
        g.adt_origin.insert((false, 2), (8, vec![i32_()]));
        let mut out = Vec::new();
        g.unify(&pattern, &other, &mut out);
        assert!(out.is_empty());

        let enum_pattern = Ty::Enum(AdtRef { id: 0, name: std::sync::Arc::from("Opt<T>"), second_class: false });
        let enum_actual = Ty::Enum(AdtRef { id: 1, name: std::sync::Arc::from("Opt<bool>"), second_class: false });
        g.adt_origin.insert((true, 0), (9, vec![param("T")]));
        g.adt_origin.insert((true, 1), (9, vec![bool_()]));
        let mut out = Vec::new();
        g.unify(&enum_pattern, &enum_actual, &mut out);
        assert_eq!(out, vec![("T".to_string(), bool_())]);
    }

    #[test]
    fn subst_replaces_parameters_deeply() {
        let mut g = lang_globals();
        let env = vec![("T".to_string(), i32_()), ("E".to_string(), bool_())];
        let result_pattern = g.test_result(param("T"), param("E"));
        let result_actual = g.test_result(i32_(), bool_());
        assert_eq!(g.subst_ty(&param("T"), &env), i32_());
        // A parameter that is not in the environment stays as it is.
        assert_eq!(g.subst_ty(&param("U"), &env), param("U"));
        let ty = Ty::Tuple(vec![
            param("T"),
            result_pattern,
            Ty::CPtr(Box::new(param("T"))),
            Ty::Ref { mutable: false, inner: Box::new(param("T")) },
        ]);
        let want = Ty::Tuple(vec![
            i32_(),
            result_actual,
            Ty::CPtr(Box::new(i32_())),
            Ty::Ref { mutable: false, inner: Box::new(i32_()) },
        ]);
        assert_eq!(g.subst_ty(&ty, &env), want);
    }

    #[test]
    fn ty_has_param_sees_through_constructors() {
        let mut g = lang_globals();
        let option_t = g.test_option(param("T"));
        let option_i32 = g.test_option(i32_());
        assert!(g.ty_has_param(&param("T")));
        assert!(g.ty_has_param(&option_t));
        assert!(g.ty_has_param(&Ty::Tuple(vec![i32_(), Ty::Heap(Box::new(param("T")), carrot_tir::Alloc::Global)])));
        assert!(!g.ty_has_param(&option_i32));
        assert!(!g.ty_has_param(&Ty::Str));

        let instance = Ty::Struct(AdtRef { id: 0, name: std::sync::Arc::from("Box<T>"), second_class: false });
        g.adt_origin.insert((false, 0), (7, vec![param("T")]));
        assert!(g.ty_has_param(&instance));
        g.adt_origin.insert((false, 0), (7, vec![i32_()]));
        assert!(!g.ty_has_param(&instance));
    }

    #[test]
    fn ty_depth_counts_nested_constructors_and_adt_instances() {
        let mut g = lang_globals();
        assert_eq!(g.ty_depth(&i32_()), 0);
        assert_eq!(g.ty_depth(&Ty::Str), 0);
        assert_eq!(g.ty_depth(&param("T")), 0);
        assert_eq!(g.ty_depth(&Ty::Tuple(vec![i32_(), bool_()])), 1);

        let opt1 = g.test_option(i32_());
        assert_eq!(g.ty_depth(&opt1), 1);

        // Nested generic ADT instances accumulate depth through `adt_origin`.
        let mut cur = i32_();
        for expected in 1..=10 {
            let id = expected + 100;
            g.adt_origin.insert((false, id), (7, vec![cur]));
            cur = Ty::Struct(AdtRef { id, name: std::sync::Arc::from("W"), second_class: false });
            assert_eq!(g.ty_depth(&cur), expected);
        }
        assert_eq!(g.max_type_depth(&[i32_(), cur.clone()]), 10);

        // A DAG that duplicates a deep subtree in two tuple fields still computes the exact depth quickly.
        let dag = Ty::Tuple(vec![cur.clone(), cur]);
        assert_eq!(g.ty_depth(&dag), 11);
    }

    #[test]
    fn projections_stay_symbolic_until_the_self_type_is_known() {
        let g = Globals::default();
        let projection = Ty::Projection {
            self_ty: Box::new(param("T")),
            iface: 0,
            iface_name: std::sync::Arc::from("Container"),
            args: Vec::new(),
            name: std::sync::Arc::from("Item"),
        };
        assert!(g.ty_has_param(&projection), "a projection belongs to symbolic code");
        assert!(!projection.is_second_class(), "a projection is opaque, not a view");
        assert_eq!(projection.to_string(), "<T as Container>.Item");
        // No impl is known, so substituting the self type keeps the projection for the concrete instance to
        // resolve.
        assert_eq!(g.subst_ty(&projection, &[("T".to_string(), i32_())]).to_string(), "<i32 as Container>.Item");
    }

    #[test]
    fn instance_names_spell_their_arguments() {
        assert_eq!(Globals::instance_name("Stack", &[i32_()]), "Stack<i32>");
        assert_eq!(Globals::instance_name("Pair", &[i32_(), bool_()]), "Pair<i32, bool>");
    }

    #[test]
    fn bounds_carry_what_they_imply() {
        let mut g = Globals::default();
        assert_eq!(g.bound_closure(&Bound::Ord), vec![Bound::Ord, Bound::Eq]);
        assert_eq!(g.bound_closure(&Bound::Copy), vec![Bound::Copy, Bound::Clone]);
        assert_eq!(g.bound_closure(&Bound::Hash), vec![Bound::Hash]);

        // A user interface brings what its `requires` clause lists.
        g.interfaces.push(InterfaceInfo {
            name: "Show".into(),
            module: 0,
            params: Vec::new(),
            bounds: Vec::new(),
            requires: vec![Bound::Eq],
            assoc: Vec::new(),
            assoc_bounds: Vec::new(),
            methods: Vec::new(),
        });
        assert_eq!(g.bound_closure(&Bound::User(0, Vec::new())), vec![Bound::User(0, Vec::new()), Bound::Eq]);
    }

    #[test]
    fn interface_queries_cover_std_types() {
        let mut g = lang_globals();
        let map = g.test_map(Ty::String, i32_());

        // `Hash` covers text, lists, and maps, and requires the element types (issue #716).
        assert!(g.has_hash(&Ty::String));
        assert!(g.has_hash(&Ty::Str));
        assert!(g.has_hash(&map));
        assert!(!g.has_hash(&Ty::Float(carrot_tir::FloatTy::F64)), "a float has no Hash");

        // `Default` is the empty container, and only for the default allocator.
        assert!(g.has_default(&map));

        // `Ord` covers `Option` and `Result` (issue #716).
        let option = g.test_option(i32_());
        let result = g.test_result(i32_(), i32_());
        assert!(g.has_ord(&option));
        assert!(g.has_ord(&result));
    }

    #[test]
    fn a_bound_provides_its_generic_methods_with_the_arguments_substituted() {
        // `interface Mapper<T> { fn get(self): T; fn pair<U, F: Show<T>>(self, f: F): U }`, reached through `M: Mapper<i32>`.
        let mut g = Globals::default();
        let method = |name: &str, generic: bool, params: Vec<String>, bounds: Vec<Vec<Bound>>| IfaceMethod {
            name: name.into(),
            sig: Signature::placeholder(),
            has_default: true,
            is_const: false,
            is_unsafe: false,
            generic,
            params,
            bounds,
        };
        g.interfaces.push(InterfaceInfo {
            name: "Mapper".into(),
            module: 0,
            params: vec!["T".into()],
            bounds: vec![Vec::new()],
            requires: Vec::new(),
            assoc: Vec::new(),
            assoc_bounds: Vec::new(),
            methods: vec![
                method("get", false, Vec::new(), Vec::new()),
                method(
                    "pair",
                    true,
                    vec!["U".into(), "F".into()],
                    vec![Vec::new(), vec![Bound::User(1, vec![param("T")])]],
                ),
            ],
        });
        let env: &[(String, Vec<Bound>)] = &[("M".to_string(), vec![Bound::User(0, vec![i32_()])])];

        let (own, bounds, base) = g.bound_method_generics(&param("M"), "pair", env).expect("pair is generic");
        assert_eq!(own, vec!["U".to_string(), "F".to_string()]);
        assert_eq!(bounds, vec![Vec::new(), vec![Bound::User(1, vec![i32_()])]], "T is the bound's argument");
        assert_eq!(base, vec![("T".to_string(), i32_())]);

        // A method without type parameters of its own is not generic, and a name no bound provides is absent.
        assert!(g.bound_method_generics(&param("M"), "get", env).is_none());
        assert!(g.bound_method_generics(&param("M"), "missing", env).is_none());
        assert!(g.bound_method_generics(&i32_(), "pair", env).is_none());
    }

    #[test]
    fn satisfies_reads_the_bounds_of_a_type_parameter() {
        let mut g = lang_globals();
        let env: &[(String, Vec<Bound>)] = &[("T".to_string(), vec![Bound::Ord])];
        assert!(g.satisfies(&param("T"), &Bound::Ord, env));
        assert!(g.satisfies(&param("T"), &Bound::Eq, env), "Ord implies Eq");
        assert!(!g.satisfies(&param("T"), &Bound::Hash, env));
        assert!(!g.satisfies(&param("U"), &Bound::Copy, env));

        // Concrete types answer from their own rules; `Error` and `Never` satisfy everything.
        assert!(g.satisfies(&i32_(), &Bound::Copy, &[]));
        let option = g.test_option(i32_());
        assert!(g.satisfies(&option, &Bound::Hash, &[]));
        assert!(!g.satisfies(&Ty::String, &Bound::Copy, &[]));
        assert!(g.satisfies(&Ty::Error, &Bound::Hash, &[]));
        assert!(g.satisfies(&Ty::Never, &Bound::Copy, &[]));
    }

    #[test]
    fn satisfies_reads_the_projected_bounds_of_a_projection() {
        // `where T.Item: Eq` puts a projected bound beside `T`, and the projection is what it bounds (AT7).
        let g = Globals::default();
        let item = Ty::Projection {
            self_ty: Box::new(param("T")),
            iface: 0,
            iface_name: std::sync::Arc::from("Container"),
            args: Vec::new(),
            name: std::sync::Arc::from("Item"),
        };
        let other = Ty::Projection {
            self_ty: Box::new(param("T")),
            iface: 0,
            iface_name: std::sync::Arc::from("Container"),
            args: Vec::new(),
            name: std::sync::Arc::from("Other"),
        };
        let env: &[(String, Vec<Bound>)] =
            &[("T".to_string(), vec![Bound::Projected(item.clone(), Box::new(Bound::Ord))])];
        assert!(g.satisfies(&item, &Bound::Ord, env));
        assert!(g.satisfies(&item, &Bound::Eq, env), "Ord implies Eq on a projection too");
        assert!(!g.satisfies(&item, &Bound::Hash, env));
        // The projected bound is about `item` alone, not about `T` or its other projections.
        assert!(!g.satisfies(&param("T"), &Bound::Eq, env));
        assert!(!g.satisfies(&other, &Bound::Eq, env));
        // Substituting a concrete self type checks the projection's bound on that type's binding.
        let concrete = &[("T".to_string(), i32_())];
        assert!(
            !g.satisfies_with(&param("T"), &Bound::Projected(item.clone(), Box::new(Bound::Eq)), &[], concrete),
            "no impl binds `Item` for i32, so the projection stays opaque and the bound is not met"
        );
    }
}
