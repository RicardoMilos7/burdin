"""Private wire adapter for a single call to a trusted local module."""

import importlib.util
import json
import pathlib
import sys


def write_json(path, value, limit):
    encoder = json.JSONEncoder(ensure_ascii=False, allow_nan=False, separators=(",", ":"))
    count = 0
    with open(path, "wb") as stream:
        try:
            for chunk in encoder.iterencode(value):
                encoded = chunk.encode("utf-8")
                count += len(encoded)
                if count > limit:
                    return 23
                stream.write(encoded)
        except (ValueError, TypeError, RecursionError, UnicodeError):
            return 26
    return 0


def main():
    mode, module_path, name, request, response, *import_root = sys.argv[1:]
    limit = 1024 * 1024
    if not name.isascii() or not name.isidentifier() or name.startswith("_"):
        return 21
    if not pathlib.Path(module_path).is_file():
        return 21
    with open(request, "rb") as stream:
        payload = stream.read(limit + 1)
    if len(payload) > limit:
        return 23
    if mode == "json":
        try:
            arguments = json.loads(payload)
        except (ValueError, RecursionError):
            return 25
        if not isinstance(arguments, (list, dict)):
            return 25

    sys.path.extend(import_root)
    try:
        spec = importlib.util.spec_from_file_location("_carrot_python_module", module_path)
        if spec is None or spec.loader is None:
            return 21
        module = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = module
        spec.loader.exec_module(module)
        fn = module.__dict__.get(name)
        if not callable(fn):
            return 21
        if mode == "bytes":
            output = fn(payload)
        elif isinstance(arguments, list):
            output = fn(*arguments)
        else:
            output = fn(**arguments)
    except Exception:
        return 22
    if mode == "json":
        return write_json(response, output, limit)
    if type(output) is not bytes:
        return 24
    if len(output) > limit:
        return 23
    pathlib.Path(response).write_bytes(output)
    return 0


if __name__ == "__main__":
    sys.exit(main())
