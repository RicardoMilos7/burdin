// The modules of the embedded standard library, in the order the compiler loads them. Both the build script, which
// packages them as `std.ctlib`, and the package loader include this file, so the two cannot disagree.
// `std/src/builtins.ct` (declarations for the tools) and `std/src/testout.ct` (used by std's own tests) are not here.

/// The modules of the embedded standard library, in load order.
pub const STD_MODULES: [&str; 54] = [
    "alloc", "io", "fs", "glob", "env", "process", "mem", "iter", "fmt", "ops", "target", "build", "cmp", "hash", "option",
    "set", "deque", "heap", "unicode", "text", "sort", "map", "encoding", "float", "bytes", "lazy", "path", "rw",
    "int", "list", "task", "channel", "marker", "atomic", "sync", "thread", "reactor", "net", "time", "random",
    "slice", "serialize", "parallel", "anyerror", "assert", "testing", "reflect", "cstring", "pty", "range", "array",
    "concurrency", "dylib", "browser_host",
];
