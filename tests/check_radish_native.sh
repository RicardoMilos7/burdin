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
export LD_LIBRARY_PATH="$sdl/build:${LD_LIBRARY_PATH:-}"
export CARROT_WGPU_LIBRARY=$(python3 packages/gpu/tools/provider.py "$sdl/wgpu")
export VK_DRIVER_FILES=$(find /usr/share/vulkan/icd.d -name 'lvp*.json' -print -quit)
test -f "$VK_DRIVER_FILES"

python3 tests/check_gpu.py --carrot "$compiler" --provider "$CARROT_WGPU_LIBRARY" --require-software --require-backend Vulkan
python3 tests/check_gpu_backends.py --carrot "$compiler" --provider "$CARROT_WGPU_LIBRARY" --require-software --require-backend Vulkan
cc -std=c11 -O2 -Wall -Wextra -Werror -DCARROT_CHECK_SDL_ABI -I"$sdl/repo/include" packages/radish/tests/native_host.c -ldl -o "$sdl/host"
SDL_VIDEODRIVER=dummy "$sdl/host"
SDL_VIDEODRIVER=x11 xvfb-run -a "$compiler" run packages/radish/examples/gpu_window.ct
