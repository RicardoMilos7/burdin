"""Standard-library frontend for Carrot's generated Python export dispatchers."""

import inspect
import json
import keyword
import math
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace


MAX_WIRE_BYTES = 1024 * 1024


class CarrotExportError(RuntimeError):
    """The configured runner could not complete a typed call."""


class CarrotTimeout(CarrotExportError):
    """The runner exceeded the configured time limit."""


class CarrotProtocolError(CarrotExportError):
    """An input or response violated the bounded JSON protocol."""


def _absolute(path):
    path = Path(path)
    if not path.is_absolute():
        raise ValueError(f"expected an absolute path: {path}")
    return path


def _reject_constant(_):
    raise ValueError("nonfinite JSON value")


def _finite_float(value):
    number = float(value)
    if not math.isfinite(number):
        raise ValueError("nonfinite JSON value")
    return number


def _read_json(path):
    try:
        with path.open("rb") as stream:
            wire = stream.read(MAX_WIRE_BYTES + 1)
        if len(wire) > MAX_WIRE_BYTES:
            raise CarrotProtocolError("JSON exceeds the 1 MiB wire limit")
        return json.loads(
            wire.decode("utf-8"), parse_constant=_reject_constant, parse_float=_finite_float,
        )
    except (OSError, ValueError, RecursionError) as err:
        raise CarrotProtocolError("could not read a UTF-8 JSON response or schema") from err


def _write_json(path, value):
    encoder = json.JSONEncoder(allow_nan=False, ensure_ascii=False, separators=(",", ":"))
    try:
        with path.open("wb") as stream:
            size = 0
            for chunk in encoder.iterencode(value):
                encoded = chunk.encode("utf-8")
                size += len(encoded)
                if size > MAX_WIRE_BYTES:
                    raise CarrotProtocolError("JSON exceeds the 1 MiB wire limit")
                stream.write(encoded)
    except (OSError, ValueError, TypeError, RecursionError) as err:
        raise CarrotProtocolError("could not encode the arguments as UTF-8 JSON") from err


def _name(value):
    if (not isinstance(value, str) or not value.isascii() or not value.isidentifier()
            or value.startswith("_") or keyword.iskeyword(value)):
        raise CarrotProtocolError(f"invalid exported Python identifier: {value!r}")
    return value


_TYPES = {
    "bool": bool,
    "String": str,
    "str": str,
    "f32": float,
    "f64": float,
    "()": type(None),
    **{f"{prefix}{size}": int for prefix in ("i", "u") for size in (8, 16, 32, 64, 128)},
    "isize": int,
    "usize": int,
}


def _annotation(value, depth=0):
    if not isinstance(value, str) or not value:
        raise CarrotProtocolError("an export is missing its Carrot type")
    if value in _TYPES:
        return _TYPES[value]
    if depth < 16 and value.endswith(">"):
        if value.startswith("List<"):
            return list[_annotation(value[5:-1].strip(), depth + 1)]
        if value.startswith("Option<"):
            item = _annotation(value[7:-1].strip(), depth + 1)
            if isinstance(item, type):
                return item | None
    # Keep unfamiliar types as schema names. Never evaluate them as Python.
    return value


def _method(executable, entry, timeout):
    if not isinstance(entry, dict) or not isinstance(entry.get("parameters"), list):
        raise CarrotProtocolError("invalid Carrot function schema")
    name = _name(entry.get("name"))
    parameters = []
    for param in entry["parameters"]:
        if not isinstance(param, dict):
            raise CarrotProtocolError("invalid Carrot parameter schema")
        parameters.append(inspect.Parameter(
            _name(param.get("name")),
            inspect.Parameter.POSITIONAL_OR_KEYWORD,
            annotation=_annotation(param.get("type")),
        ))
    try:
        signature = inspect.Signature(
            parameters, return_annotation=_annotation(entry.get("result")),
        )
    except ValueError as err:
        raise CarrotProtocolError(f"invalid parameter list for {name}") from err

    def call(*args, **kwargs):
        arguments = signature.bind(*args, **kwargs).arguments
        with tempfile.TemporaryDirectory(prefix="carrot-python-") as work:
            directory = Path(work).resolve()
            request = directory / "request.json"
            response = directory / "response.json"
            _write_json(request, arguments)
            try:
                status = subprocess.run(
                    [str(executable), name, str(request), str(response)],
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    timeout=timeout,
                    check=False,
                )
            except subprocess.TimeoutExpired as err:
                raise CarrotTimeout(f"Carrot export {name} timed out") from err
            except OSError as err:
                raise CarrotExportError(f"could not start Carrot export {name}") from err
            if status.returncode:
                raise CarrotExportError(
                    f"Carrot export {name} exited with status {status.returncode}"
                )
            return _read_json(response)

    call.__name__ = name
    call.__qualname__ = name
    call.__signature__ = signature
    call.__annotations__ = {
        **{param.name: param.annotation for param in parameters},
        "return": signature.return_annotation,
    }
    call.__doc__ = f"Call the Carrot export {name}."
    return name, call


def load(executable, schema, *, timeout=10.0):
    """Bind named, typed callables from a trusted runner and its version-1 schema.

    Calls accept normal positional or keyword arguments. The runner is launched
    directly for every call and is responsible for deserializing Carrot types.
    Timeout handling reaps the direct subprocess, not arbitrary descendants.
    """
    executable = _absolute(executable)
    schema = _read_json(_absolute(schema))
    if (not isinstance(schema, dict) or type(schema.get("version")) is not int
            or schema["version"] != 1 or schema.get("language") != "python"
            or not isinstance(schema.get("functions"), list)):
        raise CarrotProtocolError("expected a version-1 Python export schema")
    if isinstance(timeout, bool) or not isinstance(timeout, (int, float)):
        raise ValueError("timeout must be a positive finite number of seconds")
    if not math.isfinite(timeout) or timeout <= 0:
        raise ValueError("timeout must be a positive finite number of seconds")
    methods = {}
    for entry in schema["functions"]:
        name, method = _method(executable, entry, timeout)
        if name in methods:
            raise CarrotProtocolError(f"duplicate Carrot export {name}")
        methods[name] = method
    return SimpleNamespace(**methods)
