//! Browser-only runtime pieces. Heap storage and ownership remain entirely
//! within this instance's linear memory. Host capabilities are named imports,
//! not unresolved libc calls or WASI syscalls.

use crate::emit::GenResult;
use inkwell::attributes::AttributeLoc;
use inkwell::context::Context;
use inkwell::memory_buffer::MemoryBuffer;
use inkwell::module::{Linkage, Module};
use inkwell::types::FunctionType;
use inkwell::values::FunctionValue;

const HEAP_IR: &str = include_str!("browserrt/heap.ll");

/// Links the checked-in freestanding provider without a toolchain at build time.
pub(crate) fn link_heap<'ctx>(cx: &'ctx Context, module: &Module<'ctx>) -> GenResult<()> {
    let buffer = MemoryBuffer::create_from_memory_range_copy(HEAP_IR.as_bytes(), "carrot_browser_heap");
    let heap = cx.create_module_from_ir(buffer).map_err(|e| format!("invalid Carrot browser heap IR: {e}"))?;
    heap.set_triple(&module.get_triple());
    heap.set_data_layout(&module.get_data_layout());
    module.link_in_module(heap).map_err(|e| format!("cannot link Carrot browser heap: {e}"))
}

/// Declare a capability, using explicit WebAssembly import module/name attributes.
pub(crate) fn import<'ctx>(
    cx: &'ctx Context,
    module: &Module<'ctx>,
    name: &str,
    ty: FunctionType<'ctx>,
) -> FunctionValue<'ctx> {
    let symbol = format!("carrot_host.{name}");
    module.get_function(&symbol).unwrap_or_else(|| {
        let f = module.add_function(&symbol, ty, Some(Linkage::External));
        f.add_attribute(AttributeLoc::Function, cx.create_string_attribute("wasm-import-module", "carrot_host"));
        f.add_attribute(AttributeLoc::Function, cx.create_string_attribute("wasm-import-name", name));
        f
    })
}

pub(crate) fn export<'ctx>(cx: &'ctx Context, function: FunctionValue<'ctx>, name: &str) {
    function.add_attribute(AttributeLoc::Function, cx.create_string_attribute("wasm-export-name", name));
}
