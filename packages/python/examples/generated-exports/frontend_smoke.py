"""Test the Python frontend with a small stand-in dispatcher (POSIX)."""

import inspect
import json
from pathlib import Path
import stat
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "runtime"))
from carrot_exports import CarrotExportError, CarrotProtocolError, CarrotTimeout, load


def function(name, result, *parameters):
    return {
        "name": name,
        "parameters": [{"name": pname, "type": ptype} for pname, ptype in parameters],
        "result": result,
    }


def raises(expected, fn, *args, **kwargs):
    try:
        fn(*args, **kwargs)
    except expected:
        return
    raise AssertionError(f"expected {expected.__name__}")


dispatch = """import json
from pathlib import Path
import sys
import time

op, request, response = sys.argv[1:]
request = Path(request)
response = Path(response)
assert request.is_absolute() and response.is_absolute()
data = json.loads(request.read_text(encoding="utf-8"))
if op == "sum_values":
    result = sum(data["values"]) + data["offset"]
elif op == "describe":
    result = {"title": data["title"], "ok": True, "values": [1, 2]}
elif op == "failed":
    sys.exit(12)
elif op == "slow":
    time.sleep(20)
elif op == "bad":
    response.write_bytes(b"1e500")
    sys.exit(0)
elif op == "large":
    response.write_bytes(b" " * (1024 * 1024 + 1))
    sys.exit(0)
else:
    raise RuntimeError(op)
response.write_text(json.dumps(result), encoding="utf-8")
"""

with tempfile.TemporaryDirectory(prefix="carrot-python-frontend-") as directory:
    work = Path(directory)
    executable = work / "test runner"
    executable.write_text(f"#!{sys.executable}\n{dispatch}", encoding="utf-8")
    executable.chmod(stat.S_IRUSR | stat.S_IWUSR | stat.S_IXUSR)
    metadata = work / "exports.json"
    schema = {"version": 1, "language": "python", "module": "fixture", "functions": [
        function("sum_values", "i32", ("values", "List<i32>"), ("offset", "i32")),
        function("describe", "Report", ("title", "String")),
        function("failed", "()"),
        function("slow", "()"),
        function("bad", "f64"),
        function("large", "String"),
    ]}
    metadata.write_text(json.dumps(schema), encoding="utf-8")
    exports = load(executable, metadata, timeout=1.0)
    assert exports.sum_values([1, 2], offset=3) == 6
    assert exports.sum_values(values=[-1], offset=3) == 2
    assert inspect.signature(exports.sum_values).parameters["values"].annotation == list[int]
    assert inspect.signature(exports.sum_values).return_annotation is int
    title = "raíces 🌱\0"
    assert exports.describe(title) == {"title": title, "ok": True, "values": [1, 2]}
    raises(TypeError, exports.sum_values, [1])
    raises(TypeError, exports.sum_values, [1], 3, offset=4)
    raises(CarrotProtocolError, exports.describe, "x" * (1024 * 1024))
    raises(CarrotProtocolError, exports.describe, float("nan"))
    raises(CarrotExportError, exports.failed)
    raises(CarrotProtocolError, exports.bad)
    raises(CarrotProtocolError, exports.large)
    raises(CarrotTimeout, exports.slow)
    assert exports.sum_values([2], 4) == 6
    schema["functions"].append(schema["functions"][0])
    metadata.write_text(json.dumps(schema), encoding="utf-8")
    raises(CarrotProtocolError, load, executable, metadata)

print("Python export frontend passed named calls, hints, errors, timeouts and wire bounds")
