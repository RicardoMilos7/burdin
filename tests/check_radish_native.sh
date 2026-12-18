#!/usr/bin/env bash
# Linux desktop presentation and GPU checks with pinned providers. This runs only on CI or by explicit invocation.
set -euo pipefail

compiler=${CARROT:-target/ci/carrot}
work=${RUNNER_TEMP:-${TMPDIR:-/tmp}}
sdl=$(mktemp -d "$work/radish-sdl.XXXXXX")
trap 'rm -rf "$sdl"' EXIT

# SDL is a test dependency, never downloaded by the Radish application or the Carrot compiler.
git clone --quiet --depth 1 --branch release-3.2.28 https://github.com/libsdl-org/SDL.git "$sdl/repo"
test "$(git -C "$sdl/repo" rev-parse HEAD)" = 7f3ae3d57459e59943a4ecfefc8f6277ec6bf540
cmake -S "$sdl/repo" -B "$sdl/build" -DCMAKE_BUILD_TYPE=Release -DSDL_STATIC=OFF -DSDL_SHARED=ON -DSDL_WAYLAND=OFF -DSDL_TESTS=OFF -DSDL_EXAMPLES=OFF
cmake --build "$sdl/build" -j 3 --target SDL3-shared

export CARROT_PACKAGES="$PWD/packages"
export LP_NUM_THREADS=${LP_NUM_THREADS:-2}
export LD_LIBRARY_PATH="$sdl/build:${LD_LIBRARY_PATH:-}"
export CARROT_WGPU_LIBRARY=$(python3 packages/gpu/tools/provider.py "$sdl/wgpu")
export VK_DRIVER_FILES=$(find /usr/share/vulkan/icd.d -name 'lvp*.json' -print -quit)
test -f "$VK_DRIVER_FILES"

python3 tests/check_gpu.py --carrot "$compiler" --provider "$CARROT_WGPU_LIBRARY" --require-software --require-backend Vulkan
python3 -B tests/test_gpu_backends.py
python3 tests/check_gpu_backends.py --carrot "$compiler" --provider "$CARROT_WGPU_LIBRARY" --require-software --require-backend Vulkan
CARROT_FONTS_REQUIRE_COLOR=1 CARROT_UI_REQUIRE_GPU=1 CARROT_UI_TEST_BACKEND=vulkan \
  "$compiler" run tests/s3_fonts/color
cc -std=c11 -O2 -Wall -Wextra -Werror -DCARROT_CHECK_SDL_ABI -I"$sdl/repo/include" packages/radish/tests/native_host.c -ldl -o "$sdl/host"
SDL_VIDEODRIVER=dummy "$sdl/host"

# Use the existing local SDL build and its own notice. A staged desktop app
# must find both the provider and its asset without the builder's environment.
"$compiler" build packages/radish/examples/bundled.ct -o "$sdl/greeting"
printf 'Fresh Radish\n' > "$sdl/greeting.txt"
cat > "$sdl/app.json" <<'JSON'
{
  "name": "Greeting", "identifier": "org.example.greeting", "version": "1.0.0",
  "target": "linux-x86_64", "executable": "greeting",
  "assets": {"greeting.txt": "greeting.txt"},
  "providers": {
    "sdl3": {"file": "build/libSDL3.so.0", "version": "3.2.28", "license": "repo/LICENSE.txt"}
  }
}
JSON
python3 packages/radish/tools/stage.py "$sdl/app.json" "$sdl/bundle"
staged=$(cd / && env -i HOME="$sdl" PATH=/usr/bin:/bin SDL_VIDEODRIVER=dummy GSETTINGS_BACKEND=memory "$sdl/bundle/run" --smoke)
printf '%s\n' "$staged"
test "$staged" = $'Asset: Fresh Radish\nFirst frame: Software'

# The low-level probe above tests ABI, while the actual package suite checks
# Runner events, fallback, and pixel parity with an adapter required.
CARROT_WINDOW_BACKEND=headless \
  CARROT_UI_TEST_DESKTOP=1 CARROT_UI_TEST_GPU_DESKTOP=1 \
  CARROT_UI_REQUIRE_GPU=1 CARROT_UI_TEST_BACKEND=Vulkan \
  "$compiler" test packages/radish

SDL_VIDEODRIVER=x11 xvfb-run -a "$compiler" run packages/radish/examples/gpu_window.ct

# A successful GPU frame can still be a readback into the CPU window. Demand
# the swapchain path when testing the real application Runner under X11.
"$compiler" build --release packages/radish/examples/first_frame.ct -o "$sdl/first-frame"
first_frame=$(SDL_VIDEODRIVER=x11 RADISH_STARTUP_GPU=1 xvfb-run -a "$sdl/first-frame")
printf '%s\n' "$first_frame"
if ! [[ "$first_frame" =~ ^gpu-surface[[:space:]][0-9]+$ ]]; then
  printf '%s\n' 'Expected a direct Radish GPU surface, not GPU readback.' >&2
  exit 1
fi
