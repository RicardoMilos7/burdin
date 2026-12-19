//! Runtime capability checking for WebAssembly, after compile-time condition evaluation (WA6).
//!
//! Start at the executable entry points. Names here are resolved standard-library module identities, not source
//! spelling: aliases, generic instances, and function values are checked the same way as direct calls. Ordinary
//! native builds never run this walk. WASI's own libc calls in the embedded standard library are not native FFI.

use carrot_diag::{Code, Diagnostics, FileId, SourceMap, Span};
use carrot_tir::visit::{self, Visit};
use carrot_tir::{self as tir, Builtin, ExprKind, Ty};
use std::collections::HashSet;

/// Classification of a resolved source module, supplied by the package loader.
#[derive(Clone, Copy, Default)]
pub enum Module {
    /// An embedded std module with a supported or mixed surface.
    Std,
    Reactor,
    Concurrency,
    Network,
    NativeService,
    /// The compilation's own package.
    Entry,
    #[default]
    Dependency,
}

impl Module {
    fn is_std(self) -> bool {
        matches!(self, Self::Std | Self::Reactor | Self::Concurrency | Self::Network | Self::NativeService)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Feature {
    Concurrency,
    Network,
    Process,
    NativeService,
    NativeFfi,
    BrowserOsService,
}

impl Feature {
    fn diagnostic(self) -> (Code, &'static str) {
        match self {
            Self::Concurrency => (Code::WASM_CONCURRENCY, "native tasks, threads, and synchronization"),
            Self::Network => (Code::WASM_NETWORK, "native sockets and socket networking"),
            Self::Process => (Code::WASM_PROCESS, "launching OS processes and using their pipes"),
            Self::NativeService => (Code::WASM_NATIVE_SERVICE, "native libraries, terminals, and memory maps"),
            Self::NativeFfi => (Code::WASM_NATIVE_FFI, "native C ABI calls"),
            Self::BrowserOsService => {
                (Code::BROWSER_OS_SERVICE, "OS files, environment variables, standard input, and synchronous sleep")
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Body {
    Function(usize),
    Closure(usize),
}

/// Reports unsupported operations reachable in a complete, evaluated program.
pub fn check(program: &tir::Program, modules: &[Module], sources: &SourceMap, target: &str, diags: &mut Diagnostics) {
    let mut walk = Walk {
        program,
        modules,
        sources,
        target,
        diags,
        pending: Vec::new(),
        functions: vec![false; program.functions.len()],
        closures: vec![false; program.closures.len()],
        types: HashSet::new(),
        emitted: HashSet::new(),
        browser_os: Vec::new(),
        process_spans: HashSet::new(),
        locals: &[],
        bindings: Vec::new(),
        origin: None,
    };
    for root in program
        .main
        .into_iter()
        .chain(program.static_init)
        .chain(program.tests.iter().map(|test| test.func))
        .chain(program.test_hooks.iter().map(|hook| hook.func))
    {
        walk.function(root, program.functions[root.0].span);
    }
    // C ABI exports are roots in code generation even when main does not call them.
    for (i, f) in program.functions.made().filter(|(_, f)| f.exported) {
        if matches!(walk.module(f.span), Module::Entry) && !f.name.starts_with(tir::BROWSER_EXPORT_PREFIX) {
            // The declaration check supplies E0314 on this source span.
            continue;
        }
        walk.function(tir::FuncId(i), f.span);
    }
    while let Some((body, origin)) = walk.pending.pop() {
        let (f, captures) = match body {
            Body::Function(i) => (&program.functions[i], &[][..]),
            Body::Closure(i) => (&program.closures[i].func, program.closures[i].captures.as_slice()),
        };
        walk.origin = origin;
        walk.locals = &f.locals;
        // A folded-out conditional leaves its locals in the slots table. Only surviving bindings, types in
        // evaluated expressions, and the function's parameters and captures can require implicit operations.
        walk.block(&f.body);
        for id in f.params.iter().copied().chain(captures.iter().map(|c| c.local)) {
            walk.local(id);
        }
    }
    // A native process helper may also touch the host environment or current directory. At the same
    // originating call span, the process error already identifies the unsupported operation.
    for span in std::mem::take(&mut walk.browser_os) {
        if !walk.process_spans.contains(&(span.file, span.lo, span.hi)) {
            walk.emit(Feature::BrowserOsService, span);
        }
    }
}

struct Walk<'a> {
    program: &'a tir::Program,
    modules: &'a [Module],
    sources: &'a SourceMap,
    target: &'a str,
    diags: &'a mut Diagnostics,
    pending: Vec<(Body, Option<Span>)>,
    functions: Vec<bool>,
    closures: Vec<bool>,
    types: HashSet<(bool, usize)>,
    emitted: HashSet<(Feature, FileId, u32)>,
    browser_os: Vec<Span>,
    process_spans: HashSet<(FileId, u32, u32)>,
    locals: &'a [tir::Local],
    bindings: Vec<tir::LocalId>,
    /// For operations reached through the standard library, prefer its nearest user-side call site.
    origin: Option<Span>,
}

impl Walk<'_> {
    fn module(&self, span: Span) -> Module {
        self.modules.get(span.file.0 as usize).copied().unwrap_or_default()
    }

    fn report(&mut self, feature: Feature, span: Span) {
        let span = self.origin.unwrap_or(span);
        if feature == Feature::BrowserOsService {
            self.browser_os.push(span);
            return;
        }
        if feature == Feature::Process && self.target == "wasm32-unknown-unknown" {
            self.process_spans.insert((span.file, span.lo, span.hi));
        }
        self.emit(feature, span);
    }

    fn emit(&mut self, feature: Feature, span: Span) {
        // A constructor and the implicit drop of its result can reach the same unavailable service. Report one
        // capability error per source line instead of multiple diagnostics for the same operation.
        let line = if (span.file.0 as usize) < self.sources.len() {
            self.sources.get(span.file).line_col(span.lo).0
        } else {
            span.lo
        };
        if self.emitted.insert((feature, span.file, line)) {
            let (code, unavailable) = feature.diagnostic();
            self.diags.error(code, span, format!("{unavailable} are not supported on target `{}`", self.target));
        }
    }

    fn function(&mut self, id: tir::FuncId, call: Span) {
        let Some(f) = self.program.functions.get(id.0) else { return };
        let module = self.module(f.span);
        let refused = match module {
            Module::Concurrency => Some(Feature::Concurrency),
            Module::Network => Some(Feature::Network),
            Module::NativeService => Some(Feature::NativeService),
            Module::Reactor if matches!(f.name.as_str(), "std.reactor.wait_ready" | "std.reactor.set_nonblocking") => {
                Some(Feature::Concurrency)
            }
            _ if f.exported && !f.name.starts_with(tir::BROWSER_EXPORT_PREFIX) => Some(Feature::NativeFfi),
            _ => None,
        };
        if let Some(feature) = refused {
            self.report(feature, call);
        } else if f.body_checked && !f.symbolic && !std::mem::replace(&mut self.functions[id.0], true) {
            let origin = if module.is_std() { self.origin.or(Some(call)) } else { None };
            self.pending.push((Body::Function(id.0), origin));
        }
    }

    fn local(&mut self, id: tir::LocalId) {
        let local = &self.locals[id.0];
        self.ty(&local.ty, local.span);
    }

    /// The implicit calls that code generation can make for allocators, destructors and derived operations.
    fn ty(&mut self, ty: &Ty, span: Span) {
        match ty {
            Ty::Struct(a) | Ty::Enum(a) => {
                let is_enum = matches!(ty, Ty::Enum(_));
                if !self.types.insert((is_enum, a.id)) {
                    return;
                }
                let (derives, drop) = if is_enum {
                    let def = &self.program.enums[a.id];
                    for field in def.variants.iter().flat_map(|variant| &variant.fields) {
                        self.ty(&field.ty, span);
                    }
                    (&def.derives, def.drop_method)
                } else {
                    let def = &self.program.structs[a.id];
                    for field in &def.fields {
                        self.ty(&field.ty, span);
                    }
                    (&def.derives, def.drop_method)
                };
                for id in [drop, derives.eq_method, derives.lt_method, derives.clone_method, derives.hash_method]
                    .into_iter()
                    .flatten()
                    .chain(self.program.allocator_functions(ty).into_iter().flatten())
                {
                    self.function(id, span);
                }
            }
            Ty::Ref { inner, .. } | Ty::Slice(inner) | Ty::Array(inner, _) | Ty::CPtr(inner) => self.ty(inner, span),
            Ty::Heap(inner, allocator) => {
                self.ty(inner, span);
                if let tir::Alloc::Value(allocator) = allocator {
                    self.ty(allocator, span);
                }
            }
            Ty::Tuple(items) => {
                for item in items {
                    self.ty(item, span);
                }
            }
            _ => {}
        }
    }
}

impl Visit for Walk<'_> {
    fn expr(&mut self, e: &tir::Expr) {
        match e.kind {
            ExprKind::Call(id, ..) => self.function(id, e.span),
            ExprKind::Closure { closure, .. } => {
                if !std::mem::replace(&mut self.closures[closure], true) {
                    self.pending.push((Body::Closure(closure), self.origin));
                }
            }
            ExprKind::BoxAny { vtable, .. } | ExprKind::AnyView { vtable, .. } => {
                for f in self.program.vtable_functions(vtable) {
                    self.function(f, e.span);
                }
            }
            ExprKind::Builtin(
                Builtin::ReadToString
                | Builtin::WriteFile
                | Builtin::FileOpen
                | Builtin::FileRead
                | Builtin::FileWrite
                | Builtin::FileSeek
                | Builtin::FileSize
                | Builtin::FileSync
                | Builtin::FileSetLen
                | Builtin::FileClose
                | Builtin::FileError
                | Builtin::ReadDir
                | Builtin::DirOpen
                | Builtin::DirNext
                | Builtin::DirClose
                | Builtin::CreateDir
                | Builtin::RemoveDir
                | Builtin::RemoveFile
                | Builtin::RenamePath
                | Builtin::Metadata
                | Builtin::Canonicalize
                | Builtin::EnvGet
                | Builtin::EnvSet
                | Builtin::EnvSetBytes
                | Builtin::EnvRemove
                | Builtin::EnvList
                | Builtin::CurrentDir
                | Builtin::SetCurrentDir
                | Builtin::SetCurrentDirBytes
                | Builtin::StdinReadLine
                | Builtin::StdinReadToString
                | Builtin::StdinRead
                | Builtin::StdinReadUntil
                | Builtin::StdinError
                | Builtin::Sleep,
                ..,
            ) if self.target == "wasm32-unknown-unknown" => self.report(Feature::BrowserOsService, e.span),
            ExprKind::Builtin(Builtin::DnsLookup, ..) => self.report(Feature::Network, e.span),
            ExprKind::Builtin(Builtin::Rt(_), ..) => self.report(Feature::Concurrency, e.span),
            ExprKind::Builtin(
                Builtin::RunCommand
                | Builtin::ProcessSpawn
                | Builtin::ProcessPipe
                | Builtin::ProcessFork
                | Builtin::ProcessWait
                | Builtin::ProcessClose
                | Builtin::PipeReadToString
                | Builtin::PipeReadLine
                | Builtin::PipeReadBoth
                | Builtin::PipeWrite
                | Builtin::PipeClose,
                ..,
            ) => self.report(Feature::Process, e.span),
            ExprKind::ExternCall(..) | ExprKind::CFunction { .. } if !self.module(e.span).is_std() => {
                self.report(Feature::NativeFfi, e.span);
            }
            _ => {}
        }
        self.ty(&e.ty, e.span);
        visit::walk_expr(self, e);
    }

    fn pat(&mut self, pat: &tir::Pat) {
        visit::pat_locals(pat, &mut self.bindings);
        while let Some(id) = self.bindings.pop() {
            self.local(id);
        }
    }
}
