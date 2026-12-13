//! The CPU sampling profiler runtime (`spec/profile.md`, PF3), written as LLVM IR text and linked into the program
//! only when building for `carrot profile`.

use crate::emit::GenResult;
use inkwell::context::Context;
use inkwell::memory_buffer::MemoryBuffer;
use inkwell::module::{Linkage, Module};

const UNIX_IR: &str = include_str!("profrt/unix.ll");
const WINDOWS_IR: &str = include_str!("profrt/windows.ll");

/// Links the CPU sampling profiler runtime into `module` for the target named by `triple`.
pub(crate) fn link<'ctx>(cx: &'ctx Context, module: &Module<'ctx>, triple: &str) -> GenResult<()> {
    let windows = triple.contains("windows");
    let darwin = triple.contains("darwin") || triple.contains("apple");
    let aarch64 = triple.starts_with("aarch64") || triple.starts_with("arm64");

    let text = if windows {
        let (ctx_size, ctx_flags, ctx_flags_off, pc_off, sp_off, lr_off, is_arm64) = if aarch64 {
            // ARM64 CONTEXT: 912 bytes, ContextFlags at 0, CONTEXT_ARM64_CONTROL | CONTEXT_ARM64_INTEGER = 0x00400003
            // Lr (X30) at 0xF8 (248), Sp at 0x100 (256), Pc at 0x108 (264)
            (912u32, 0x0040_0003u32, 0u32, 264u32, 256u32, 248u32, 1u32)
        } else {
            // AMD64 CONTEXT: 1232 bytes, ContextFlags at 0x30 (48),
            // CONTEXT_AMD64 | CONTEXT_CONTROL | CONTEXT_INTEGER = 0x00100003
            // Rsp at 0x98 (152), Rip at 0xF8 (248)
            (1232u32, 0x0010_0003u32, 48u32, 248u32, 152u32, 0u32, 0u32)
        };
        WINDOWS_IR
            .replace("@CTX_SIZE@", &ctx_size.to_string())
            .replace("@CTX_FLAGS@", &ctx_flags.to_string())
            .replace("@CTX_FLAGS_OFF@", &ctx_flags_off.to_string())
            .replace("@PC_OFF@", &pc_off.to_string())
            .replace("@SP_OFF@", &sp_off.to_string())
            .replace("@LR_OFF@", &lr_off.to_string())
            .replace("@IS_ARM64@", &is_arm64.to_string())
    } else {
        let (sa_size, sa_flags_off, sa_flags, is_linux, sys_perf, mctx_off, pc_off, fp_off) = if darwin {
            if aarch64 {
                // macOS arm64: sizeof(sigaction)=16, sa_flags at 12, SA_SIGINFO|SA_RESTART = 0x42
                // ucontext->uc_mcontext at offset 48; inside mcontext: __fp (x29) at 248, __pc at 272
                (16u32, 12u32, 0x42u32, 0u32, 0u32, 48u32, 272u32, 248u32)
            } else {
                // macOS x86_64: ucontext->uc_mcontext at offset 48; inside mcontext: rbp at 64, rip at 144
                (16u32, 12u32, 0x42u32, 0u32, 0u32, 48u32, 144u32, 64u32)
            }
        } else if aarch64 {
            // Linux aarch64: sizeof(sigaction)=152, sa_flags at 136, SA_SIGINFO|SA_RESTART = 0x10000004
            // SYS_perf_event_open = 241, ucontext pc=440, fp=416 (inline in ucontext, mctx_off=0)
            (152u32, 136u32, 0x1000_0004u32, 1u32, 241u32, 0u32, 440u32, 416u32)
        } else {
            // Linux x86_64: sizeof(sigaction)=152, sa_flags at 136, SA_SIGINFO|SA_RESTART = 0x10000004
            // SYS_perf_event_open = 298, ucontext RIP=168, RBP=120 (inline in ucontext, mctx_off=0)
            (152u32, 136u32, 0x1000_0004u32, 1u32, 298u32, 0u32, 168u32, 120u32)
        };
        UNIX_IR
            .replace("@SA_SIZE@", &sa_size.to_string())
            .replace("@SA_FLAGS_OFF@", &sa_flags_off.to_string())
            .replace("@SA_FLAGS@", &sa_flags.to_string())
            .replace("@IS_LINUX@", &is_linux.to_string())
            .replace("@SYS_PERF_EVENT_OPEN@", &sys_perf.to_string())
            .replace("@MCTX_OFF@", &mctx_off.to_string())
            .replace("@PC_OFF@", &pc_off.to_string())
            .replace("@FP_OFF@", &fp_off.to_string())
    };

    let buffer = MemoryBuffer::create_from_memory_range_copy(text.as_bytes(), "carrot_profrt");
    let part = cx.create_module_from_ir(buffer).map_err(|e| format!("the carrot_profrt IR is invalid: {e}"))?;
    part.set_triple(&module.get_triple());
    part.set_data_layout(&module.get_data_layout());
    module.link_in_module(part).map_err(|e| format!("linking carrot_profrt failed: {e}"))?;

    for function in module.get_functions() {
        if function.count_basic_blocks() > 0
            && function.get_name().to_bytes().starts_with(b"carrot_rt_cpu_prof_")
            && function.get_linkage() == Linkage::External
        {
            function.set_linkage(Linkage::Internal);
        }
    }
    Ok(())
}
