//! `carrot-lsp`: the language server without the rest of the driver (`spec/lsp.md`). Editors run `carrot lsp`; this
//! binary exists so the server can be built and tested without LLVM.

/// The stack the server runs on, as large as the one the driver gives the compiler: the checker recurses over the
/// program, and Windows gives the main thread 1 MiB. Only the pages used are committed.
const STACK: usize = 1 << 30;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("carrot-lsp {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if let Some(other) = args.iter().find(|a| *a != "--stdio") {
        eprintln!("carrot-lsp: unknown argument `{other}` (the server speaks LSP on standard input and output)");
        std::process::exit(2);
    }
    let server = std::thread::Builder::new().name("carrot-lsp".into()).stack_size(STACK).spawn(carrot_lsp::serve_stdio);
    let status = match server.map(|server| server.join()) {
        Ok(Ok(status)) => status,
        Ok(Err(_)) => 101,
        Err(e) => {
            eprintln!("carrot-lsp: cannot start the server: {e}");
            2
        }
    };
    std::process::exit(status);
}
