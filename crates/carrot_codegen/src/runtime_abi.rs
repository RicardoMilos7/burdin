//! Private, backend-neutral C ABI for the single runtime owned by a Carrot program or its `std` archive.
//!
//! This is an internal compiler contract, not part of Carrot’s source-level FFI or package ABI. Runtime storage
//! must stay behind calls so different code generators never allocate independent buffers or argument state.

#[derive(Clone, Copy)]
pub(crate) enum Parameter {
    I32,
    Ptr,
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
