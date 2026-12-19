//! The task runtime's primitives as built-in calls (`spec/tasks.md`, TK2; `spec/io.md`, IO2). Each one calls the
//! function of the same name in the runtime IR (`taskrt.rs`), which is linked in on first use.

use super::{Codegen, GenResult, Mode, llvm_err};
use carrot_tir::{self as tir, IntTy, RtOp, Ty};
use inkwell::values::{BasicMetadataValueEnum, BasicValueEnum, FunctionValue};

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    /// The runtime function behind a primitive, linking the task runtime in the first time.
    pub(super) fn rt_function(&mut self, name: &str) -> GenResult<FunctionValue<'ctx>> {
        if self.triple.starts_with("wasm32-") {
            return Err(format!("the native task/socket runtime primitive `{name}` is not available on WASI"));
        }
        if !self.tasks_linked {
            // The functions the linked-in IR defines are recorded for the `-g` frame table (`spec/debug.md`,
            // DBG2): they are internal, so the table's sweep over the module's external functions cannot find
            // them, but a panic in scheduler code can stop inside one.
            let before: std::collections::HashSet<_> =
                self.module.get_functions().map(|f| f.get_name().to_string_lossy().to_string()).collect();
            // The archive's first member is the sole owner of the context-switch assembly. Other
            // partitioned jobs intentionally allow weak copies in each unit that uses the runtime.
            let weak = self.partition.is_some() && !matches!(self.library_code, crate::LibraryCode::Build { .. });
            crate::taskrt::link(self.cx, self.module, &self.triple, weak)?;
            for f in self.module.get_functions() {
                if !before.contains(&f.get_name().to_string_lossy().to_string()) {
                    self.taskrt_fns.push(f);
                }
            }
            self.tasks_linked = true;
        }
        self.module.get_function(name).ok_or_else(|| format!("the task runtime has no `{name}`"))
    }

    /// Calls the primitive `op`. A closure argument is passed as its code and record pointers: the runtime runs it
    /// once and the closure body frees the record, so the drop glue (the third word) is not needed.
    pub(super) fn rt_primitive(&mut self, op: RtOp, args: &'a [tir::Expr]) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        let name = match op {
            RtOp::ThreadStart => "carrot_rt_thread_start",
            RtOp::ThreadYield => "carrot_rt_thread_yield",
            RtOp::MutexNew => "carrot_rt_mutex_new",
            RtOp::MutexLock => "carrot_rt_mutex_lock",
            RtOp::MutexUnlock => "carrot_rt_mutex_unlock",
            RtOp::MutexFree => "carrot_rt_mutex_free",
            RtOp::CondNew => "carrot_rt_cond_new",
            RtOp::CondWait => "carrot_rt_cond_wait",
            RtOp::CondWaitTimeout => "carrot_rt_cond_wait_timeout",
            RtOp::CondSignal => "carrot_rt_cond_signal",
            RtOp::CondBroadcast => "carrot_rt_cond_broadcast",
            RtOp::CondFree => "carrot_rt_cond_free",
            RtOp::CtxMain => "carrot_rt_ctx_main",
            RtOp::CtxNew => "carrot_rt_ctx_new",
            RtOp::CtxSwitch => "carrot_rt_ctx_switch",
            RtOp::CtxFree => "carrot_rt_ctx_free",
            RtOp::TlsGet => "carrot_rt_tls_get",
            RtOp::TlsSet => "carrot_rt_tls_set",
            RtOp::TlsUserGet => "carrot_rt_tls_user_get",
            RtOp::TlsUserSet => "carrot_rt_tls_user_set",
            RtOp::GlobalGet => "carrot_rt_global_get",
            RtOp::GlobalSet => "carrot_rt_global_set",
            RtOp::SpinLock => "carrot_rt_spin_lock",
            RtOp::SpinUnlock => "carrot_rt_spin_unlock",
            RtOp::ConfigGet => "carrot_rt_config_get",
            RtOp::ConfigSet => "carrot_rt_config_set",
            RtOp::CpuCount => "carrot_rt_cpu_count",
            RtOp::IoNew => "carrot_rt_io_new",
            RtOp::IoWatch => "carrot_rt_io_watch",
            RtOp::IoUnwatch => "carrot_rt_io_unwatch",
            RtOp::IoPoll => "carrot_rt_io_poll",
            RtOp::IoWake => "carrot_rt_io_wake",
            RtOp::IoGlobalGet => "carrot_rt_io_global_get",
            RtOp::IoGlobalSet => "carrot_rt_io_global_set",
            RtOp::PoolSubmit | RtOp::PoolSubmitRaw => "carrot_rt_pool_submit",
            RtOp::NetSocket => "carrot_rt_net_socket",
            RtOp::NetBind => "carrot_rt_net_bind",
            RtOp::NetListen => "carrot_rt_net_listen",
            RtOp::NetAccept => "carrot_rt_net_accept",
            RtOp::NetConnect => "carrot_rt_net_connect",
            RtOp::NetSend => "carrot_rt_net_send",
            RtOp::NetRecv => "carrot_rt_net_recv",
            RtOp::NetSendTo => "carrot_rt_net_send_to",
            RtOp::NetRecvFrom => "carrot_rt_net_recv_from",
            RtOp::NetClose => "carrot_rt_net_close",
            RtOp::NetShutdown => "carrot_rt_net_shutdown",
            RtOp::NetError => "carrot_rt_net_error",
            RtOp::NetSetNoDelay => "carrot_rt_net_set_nodelay",
            RtOp::NetLocalAddr => "carrot_rt_net_local_addr",
            RtOp::NetPeerAddr => "carrot_rt_net_peer_addr",
            RtOp::NetLastPeer => "carrot_rt_net_last_peer",
            RtOp::NetLastError => "carrot_rt_net_last_error",
        };
        let function = self.rt_function(name)?;
        let mut values: Vec<BasicMetadataValueEnum<'ctx>> = Vec::new();
        for (i, arg) in args.iter().enumerate() {
            if op.takes_closure() && i + 1 == args.len() {
                let value = self.expr_mode(arg, Mode::Move)?;
                let value = self.need(value, &arg.ty);
                let closure = value.into_struct_value();
                let code = self.builder.build_extract_value(closure, 0, "code").map_err(llvm_err)?;
                let env = self.builder.build_extract_value(closure, 1, "env").map_err(llvm_err)?;
                if op == RtOp::ThreadStart
                    && let Some(untrack) = self.rt.untrack
                {
                    // A thread may run until the process ends, so the leak check of a test must not count the record
                    // its closure lives in.
                    self.builder.build_call(untrack, &[env.into()], "").map_err(llvm_err)?;
                }
                values.push(code.into());
                values.push(env.into());
                continue;
            }
            match op {
                // The socket buffer is the caller's list: the runtime appends to it after growing it
                // (`spec/io.md`, IO5), exactly like the file primitives.
                RtOp::NetRecv | RtOp::NetRecvFrom if i == 1 => {
                    let Some(ptr) = self.place_ptr(arg)? else {
                        return Err("the socket read buffer is not a place".into());
                    };
                    values.push(ptr.into());
                }
                // A `str` host is a pair of a pointer and a length, and a byte slice the same.
                RtOp::NetBind | RtOp::NetConnect if i == 1 => {
                    let (ptr, len) = self.str_parts(arg)?;
                    values.push(ptr.into());
                    values.push(len.into());
                }
                RtOp::NetSend if i == 1 => {
                    let slice = self.expr_mode(arg, Mode::Use)?;
                    let slice = self.need(slice, &Ty::Slice(Box::new(Ty::Int(IntTy::U8)))).into_struct_value();
                    let ptr = self.builder.build_extract_value(slice, 0, "").map_err(llvm_err)?;
                    let len = self.builder.build_extract_value(slice, 1, "").map_err(llvm_err)?;
                    values.push(ptr.into());
                    values.push(len.into());
                }
                RtOp::NetSendTo if i == 1 => {
                    let slice = self.expr_mode(arg, Mode::Use)?;
                    let slice = self.need(slice, &Ty::Slice(Box::new(Ty::Int(IntTy::U8)))).into_struct_value();
                    let ptr = self.builder.build_extract_value(slice, 0, "").map_err(llvm_err)?;
                    let len = self.builder.build_extract_value(slice, 1, "").map_err(llvm_err)?;
                    values.push(ptr.into());
                    values.push(len.into());
                }
                RtOp::NetSendTo if i == 2 => {
                    let (ptr, len) = self.str_parts(arg)?;
                    values.push(ptr.into());
                    values.push(len.into());
                }
                _ => {
                    let value = self.expr_mode(arg, Mode::Use)?;
                    let value = self.need(value, &arg.ty);
                    values.push(value.into());
                }
            }
        }
        let call = self.builder.build_call(function, &values, "").map_err(llvm_err)?;
        Ok(call.try_as_basic_value().basic())
    }
}
