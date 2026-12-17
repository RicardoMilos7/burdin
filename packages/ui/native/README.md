# Optional desktop providers

The host loads SDL 3.2 at run time, not at link time. `sdl_abi.h` describes
the small subset used here. Compile `tests/native_host.c` with
`CARROT_CHECK_SDL_ABI` and upstream headers to verify the event layout.
See [the platform design](../../../spec/ui-platform.md) for deployment.

`accesskit.h` is the unmodified C header from [AccessKit C
0.24.0](https://github.com/AccessKit/accesskit-c/tree/0.24.0),
commit `ce2ce6f463609c61b96f4b35bb7d85b609c15f1c`, under the MIT
licence in `LICENSE.accesskit`. Build that release with
`cargo build --release --locked` in its own checkout. Install the
resulting shared library on the loader's search path as
`libaccesskit-0.24.0.so`, `libaccesskit-0.24.0.dylib` or
`accesskit-0.24.0.dll`, or set `CARROT_ACCESSKIT_LIBRARY` to the absolute
path to that exact library. AccessKit's ABI is release-specific; do not
substitute other releases. Nothing is downloaded by the compiler.

The screen reader can request activation while the UI thread is idle.
The callback posts a token-only wake-up, then the main thread supplies the
full tree on the next presentation. On Linux, AT-SPI can invoke callbacks
on another thread. Requests are queued, checked against the window's
generation and routed by stable node ID. Disabling the adapter is not
equivalent to disabling the headless accessibility checker.
