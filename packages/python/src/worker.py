"""Private wire adapter: one trusted local callable and two bounded byte files."""
import importlib.util
import pathlib
import sys

module_path, name, request, response, *import_root = sys.argv[1:]
limit = 1024 * 1024
if not name.isascii() or not name.isidentifier() or name.startswith("_"):
    sys.exit(21)
if not pathlib.Path(module_path).is_file():
    sys.exit(21)
sys.path.extend(import_root)
try:
    spec = importlib.util.spec_from_file_location("_carrot_python_module", module_path)
    if spec is None or spec.loader is None:
        sys.exit(21)
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    fn = module.__dict__.get(name)
    if not callable(fn):
        sys.exit(21)
    with open(request, "rb") as stream:
        payload = stream.read(limit + 1)
    if len(payload) > limit:
        sys.exit(23)
    output = fn(payload)
except Exception:
    sys.exit(22)
if type(output) is not bytes:
    sys.exit(24)
if len(output) > limit:
    sys.exit(23)
pathlib.Path(response).write_bytes(output)
