#!/usr/bin/env bash
# Only deterministic PCM tests, injected C mocks, and non-audio example paths.
# This deliberately does not load a provider or play/record real audio.
set -euo pipefail

cd "$(dirname "$0")/.."
repo="$PWD"
if [[ "$(uname -s)" == MSYS* || "$(uname -s)" == MINGW* ]]; then
    carrot=${CARROT:-target/ci/carrot.exe}
else
    carrot=${CARROT:-target/ci/carrot}
fi
if ! command -v "$carrot" >/dev/null; then
    echo "Build the checkout's driver first: cargo build --offline --locked --profile ci -p carrot_driver --bin carrot" >&2
    exit 1
fi

scratch=$(mktemp -d "${TMPDIR:-/tmp}/carrot-audio-offline.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
cp -R packages/audio "$scratch/audio"
export CARROT_PACKAGES="$repo/packages"
export CARROT_HOME="$scratch/home"
"$carrot" fmt --check "$scratch/audio"
"$carrot" lint "$scratch/audio"
"$carrot" test "$scratch/audio"
"$carrot" test "$scratch/audio" --release
"$carrot" test "$scratch/audio" --doc
help=$("$carrot" run "$scratch/audio/examples/tone.ct" -- --help)
[[ "$help" == tone\ --play\ * ]]
mic_help=$("$carrot" run "$scratch/audio/examples/mic_meter.ct" -- --help)
[[ "$mic_help" == mic_meter\ --record-default\ * ]]
unattended=$("$carrot" run "$scratch/audio/examples/tone.ct" -- --choose-output < /dev/null)
[[ "$unattended" == "Choosing an audio output requires an interactive terminal. No audio was opened." ]]

# SDL3_INCLUDE_DIR is optional and must point to an existing local SDL3
# include directory. Even the ABI-specific fixture never loads the library.
(
    cd "$scratch"
    args=()
    case "$(uname -s)" in
        MSYS*|MINGW*)
            if [[ -n "${SDL3_INCLUDE_DIR:-}" ]]; then
                args=("/DCARROT_CHECK_SDL_AUDIO_ABI" "/I$(cygpath -w "$SDL3_INCLUDE_DIR")")
            fi
            MSYS2_ARG_CONV_EXCL='*' cl /nologo /std:c11 /O2 /Fe:audio-mock.exe "${args[@]}" audio/tests/playback_mock.c
            ./audio-mock.exe
            MSYS2_ARG_CONV_EXCL='*' cl /nologo /std:c11 /O2 /Fe:recording-mock.exe "${args[@]}" audio/tests/recording_mock.c
            ./recording-mock.exe
            MSYS2_ARG_CONV_EXCL='*' cl /nologo /std:c11 /O2 /Fe:capture-ring-mock.exe audio/tests/capture_ring_mock.c
            ./capture-ring-mock.exe
            MSYS2_ARG_CONV_EXCL='*' cl /nologo /std:c11 /O2 /DCARROT_CAPTURE_RING_NO_ATOMICS=1 /Fe:capture-ring-disabled.exe audio/tests/capture_ring_mock.c
            ./capture-ring-disabled.exe
            ;;
        Linux|Darwin)
            if [[ -n "${SDL3_INCLUDE_DIR:-}" ]]; then
                args=(-DCARROT_CHECK_SDL_AUDIO_ABI "-I$SDL3_INCLUDE_DIR")
            fi
            libs=()
            if [[ "$(uname -s)" == Linux ]]; then
                libs=(-ldl -pthread)
            fi
            "${CC:-cc}" -std=c11 -O2 -Wall -Wextra -Werror "${args[@]}" audio/tests/playback_mock.c "${libs[@]}" -o audio-mock
            ./audio-mock
            "${CC:-cc}" -std=c11 -O2 -Wall -Wextra -Werror "${args[@]}" audio/tests/recording_mock.c "${libs[@]}" -o recording-mock
            ./recording-mock
            "${CC:-cc}" -std=c11 -O2 -Wall -Wextra -Werror -pthread audio/tests/capture_ring_mock.c -o capture-ring-mock
            ./capture-ring-mock
            "${CC:-cc}" -std=c11 -O2 -Wall -Wextra -Werror -pthread -DCARROT_CAPTURE_RING_NO_ATOMICS=1 audio/tests/capture_ring_mock.c -o capture-ring-disabled
            ./capture-ring-disabled
            ;;
        *)
            echo "Run the native playback mock on Linux, macOS or Windows/MSVC." >&2
            exit 1
            ;;
    esac
)
