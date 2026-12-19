//! Private, backend-neutral C ABI for the single runtime owned by a Carrot program or its `std` archive.
//!
//! This is an internal compiler contract, not part of Carrot’s source-level FFI or package ABI. Runtime storage
//! must stay behind calls so different code generators never allocate independent buffers or argument state.

#[derive(Clone, Copy)]
pub(crate) enum Parameter {
    I32,
    #[cfg(feature = "cranelift")]
    I64,
    Ptr,
    #[cfg(feature = "cranelift")]
    Usize,
}

/// A non-variadic C-ABI function returning void.
pub(crate) struct Procedure<const N: usize> {
    pub(crate) name: &'static str,
    pub(crate) params: [Parameter; N],
}

/// `(argc: i32, argv: *mut *mut char) -> void`. Once per native process entry, before profile hooks, stack guard
/// setup and statics: records process arguments, selects binary or buffered handle mode, and registers the
/// canonical stdout flush. This is not a JIT lifecycle API: the owner must outlive the process's `atexit` callback.
pub(crate) const PREPARE_PROCESS_IO: Procedure<2> =
    Procedure { name: "carrot_rt_prepare_process_io", params: [Parameter::I32, Parameter::Ptr] };

#[cfg(feature = "cranelift")]
pub(crate) const INSTALL_STACK_GUARD: Procedure<0> = Procedure { name: "carrot_rt_install_stack_guard", params: [] };

/// fd, bytes, byte count, append newline. Buffering and short writes stay entirely in the runtime.
#[cfg(feature = "cranelift")]
pub(crate) const PRINT: Procedure<4> =
    Procedure { name: "carrot_rt_print", params: [Parameter::I32, Parameter::Ptr, Parameter::Usize, Parameter::I32] };

/// Message, snippet, and source filename as pointer/length pairs, then line and column. Does not return.
#[cfg(feature = "cranelift")]
pub(crate) const PANIC_CONTEXT: Procedure<8> = Procedure {
    name: "carrot_rt_panic_ctx",
    params: [
        Parameter::Ptr,
        Parameter::Usize,
        Parameter::Ptr,
        Parameter::Usize,
        Parameter::Ptr,
        Parameter::Usize,
        Parameter::I32,
        Parameter::I32,
    ],
};

/// Unsigned 64-bit index and length (even when the source operands originated in a narrower type),
/// source filename pointer and byte count, then line and column. The bounds panic does not return.
#[cfg(feature = "cranelift")]
pub(crate) const PANIC_BOUNDS: Procedure<6> = Procedure {
    name: "carrot_rt_panic_bounds",
    params: [Parameter::I64, Parameter::I64, Parameter::Ptr, Parameter::Usize, Parameter::I32, Parameter::I32],
};

impl<const N: usize> Procedure<N> {
    pub(crate) fn llvm_params<'a>(
        &self,
        cx: &'a inkwell::context::Context,
        usize_ty: inkwell::types::IntType<'a>,
    ) -> [inkwell::types::BasicMetadataTypeEnum<'a>; N] {
        // The size type is only needed by the experimental runtime's richer procedures.
        let _ = usize_ty;
        self.params.map(|p| match p {
            Parameter::I32 => cx.i32_type().into(),
            #[cfg(feature = "cranelift")]
            Parameter::I64 => cx.i64_type().into(),
            Parameter::Ptr => cx.ptr_type(inkwell::AddressSpace::default()).into(),
            #[cfg(feature = "cranelift")]
            Parameter::Usize => usize_ty.into(),
        })
    }
}

pub(crate) fn panic_snippet(sources: &carrot_diag::SourceMap, span: carrot_diag::Span) -> String {
    if span.lo >= span.hi {
        return String::new();
    }
    let sf = sources.get(span.file);
    let (line_no, col_no) = sf.line_col(span.lo);
    let Some(src_line) = sf.text.lines().nth(line_no.saturating_sub(1) as usize) else {
        return String::new();
    };
    if src_line.trim().is_empty() || src_line.len() > 200 {
        return String::new();
    }
    let num = line_no.to_string();
    let gutter = " ".repeat(num.len());
    let caret_pad = " ".repeat(col_no.saturating_sub(1) as usize);
    let width = ((span.hi - span.lo) as usize)
        .clamp(1, src_line.len().saturating_sub(col_no.saturating_sub(1) as usize).max(1));
    let carets = "^".repeat(width.min(40));
    format!("{gutter} |\n{num} | {src_line}\n{gutter} | {caret_pad}{carets}\n")
}
