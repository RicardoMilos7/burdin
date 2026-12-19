#!/bin/sh
# Build the adapter once; install that exact wheel into each supplied CPython.
set -eu

if [ "$#" -lt 1 ]; then
    echo "Usage: $0 /absolute/path/to/python3 [/absolute/path/to/another-python3 ...]" >&2
    exit 2
fi
example=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
cp -R "$example/carrot" "$scratch/carrot"
cp "$example/adapter.c" "$example/setup.py" "$scratch/"
(
    cd "$scratch"
    "${CARROT:-carrot}" build --offline --lib carrot -o "$scratch/libcarrot_bytes.a"
    builder=$1
    CARROT_ABI3_LIBRARY="$scratch/libcarrot_bytes.a" "$builder" -I setup.py bdist_wheel
    set -- dist/*.whl "$@"
    wheel=$1
    shift
    [ -f "$wheel" ]
    for python do
        case "$python" in
            /*) ;;
            *) echo "Pass absolute interpreter paths: $python" >&2; exit 2 ;;
        esac
        "$python" --version
        rm -rf -- "$scratch/site"
        "$builder" -I -m pip --python "$python" --disable-pip-version-check --no-cache-dir \
            install --no-index --no-deps --target "$scratch/site" "$wheel"
        # Run in a fresh process; expose exactly the offline installation target.
        PYTHONPATH="$scratch/site" "$python" -s -X dev "$example/smoke.py"
    done
)
