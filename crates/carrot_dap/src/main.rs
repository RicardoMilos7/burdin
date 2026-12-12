//! `carrot-dap`: the Debug Adapter Protocol server without the driver (`spec/debug.md`, DBG11). It needs
//! `carrot` on `PATH` (or `CARROT_DAP_DRIVER`) only when a launch request names a `.ct` target.

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(carrot_dap::serve_stdio() as u8)
}
