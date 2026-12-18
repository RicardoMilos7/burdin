# Provider ABI

`wgpu.h` (gfx-rs, MIT OR Apache-2.0) and `webgpu.h` (WebGPU native,
BSD-3-Clause) are unmodified from the [wgpu-native v29.0.1.1 release](https://github.com/gfx-rs/wgpu-native/releases/tag/v29.0.1.1),
`wgpu-linux-x86_64-release.zip`, `include/webgpu/`. See adjacent license
files. The optional runtime installer pins the archive SHA256 per platform.
Nothing is downloaded when Carrot builds a program.

`packages/gpu` automatically discovers the bundled `wgpu-native v29.0.1.1`
shipped with Carrot releases: it looks beside the executable, in `lib/`, in
`providers/`, in `CARROT_HOME/lib/`, in `~/.local/state/carrot/lib/`, and in
installed toolchains. `CARROT_WGPU_LIBRARY` remains available as an explicit
override that points at a specific library file.

Regenerate from a Linux x86-64 checkout with:

    python3 packages/gpu/tools/bindgen.py --carrot target/ci/carrot

Pass `--check` for the golden check or `--raw /tmp/wgpu.ct` to see the
full output of `carrot bindgen`. C callbacks and by-value aggregate
arguments cannot cross Carrot's C ABI. Instead of linking libwgpu into
every application and exporting raw handles, the generator projects the
standard WGPUProc bindings and required native extensions into a private
typed runtime dispatch table. The SHA256 golden covers the complete raw
module, including descriptors, layout checks and constants.
