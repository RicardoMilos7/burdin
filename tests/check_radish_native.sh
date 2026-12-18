#!/usr/bin/env bash
# Linux desktop presentation and GPU checks with pinned providers. This runs only on CI or by explicit invocation.
set -euo pipefail

compiler=${CARROT:-target/ci/carrot}
work=${RUNNER_TEMP:-${TMPDIR:-/tmp}}
temp=$(mktemp -d "$work/radish-native.XXXXXX")
trap 'rm -rf "$temp"' EXIT

export CARROT_PACKAGES="$PWD/packages"
export LP_NUM_THREADS=${LP_NUM_THREADS:-2}
export CARROT_WGPU_LIBRARY=$(python3 packages/gpu/tools/provider.py "$temp/wgpu")
export VK_DRIVER_FILES=$(find /usr/share/vulkan/icd.d -name 'lvp*.json' -print -quit)
test -f "$VK_DRIVER_FILES"

python3 tests/check_gpu.py --carrot "$compiler" --provider "$CARROT_WGPU_LIBRARY" --require-software --require-backend Vulkan
python3 -B tests/test_gpu_backends.py
python3 tests/check_gpu_backends.py --carrot "$compiler" --provider "$CARROT_WGPU_LIBRARY" --require-software --require-backend Vulkan
CARROT_FONTS_REQUIRE_COLOR=1 CARROT_UI_REQUIRE_GPU=1 CARROT_UI_TEST_BACKEND=vulkan \
  "$compiler" run tests/s3_fonts/color

# The C bridge's own fixtures, with no display: menu shortcuts and the Win32 notification lifecycle.
cc -std=c11 -O2 -Wall -Wextra -Werror packages/radish/tests/desktop_keys.c packages/window/native/carrot_window.c \
  -pthread -ldl -lm -o "$temp/desktop-keys"
"$temp/desktop-keys"
cc -std=c11 -O2 -Wall -Wextra -Werror packages/radish/tests/windows_notification.c -o "$temp/notification"
"$temp/notification"

# A staged desktop app must find its asset without the builder's environment, and needs no bundled library.
"$compiler" build packages/radish/examples/bundled.ct -o "$temp/greeting"
printf 'Fresh Radish\n' > "$temp/greeting.txt"
cat > "$temp/app.json" <<'JSON'
{
  "name": "Greeting", "identifier": "org.example.greeting", "version": "1.0.0",
  "target": "linux-x86_64", "executable": "greeting",
  "assets": {"greeting.txt": "greeting.txt"},
  "providers": {}
}
JSON
python3 packages/radish/tools/stage.py "$temp/app.json" "$temp/bundle"
staged=$(cd / && env -i HOME="$temp" PATH=/usr/bin:/bin CARROT_WINDOW_BACKEND=headless GSETTINGS_BACKEND=memory "$temp/bundle/run" --smoke)
printf '%s\n' "$staged"
test "$staged" = $'Asset: Fresh Radish\nFirst frame: Software'

# The package suite checks Runner events, fallback, and pixel parity with an adapter required.
CARROT_WINDOW_BACKEND=headless \
  CARROT_UI_TEST_DESKTOP=1 CARROT_UI_TEST_GPU_DESKTOP=1 \
  CARROT_UI_REQUIRE_GPU=1 CARROT_UI_TEST_BACKEND=Vulkan \
  "$compiler" test packages/radish

CARROT_WINDOW_BACKEND=x11 xvfb-run -a "$compiler" run packages/radish/examples/gpu_window.ct

# A successful GPU frame can still be a readback into the CPU window. Demand
# the swapchain path when testing the real application Runner under X11.
"$compiler" build --release packages/radish/examples/first_frame.ct -o "$temp/first-frame"
first_frame=$(CARROT_WINDOW_BACKEND=x11 RADISH_STARTUP_GPU=1 xvfb-run -a "$temp/first-frame")
printf '%s\n' "$first_frame"
if ! [[ "$first_frame" =~ ^gpu-surface[[:space:]][0-9]+$ ]]; then
  printf '%s\n' 'Expected a direct Radish GPU surface, not GPU readback.' >&2
  exit 1
fi
