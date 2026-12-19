import { readFile } from "node:fs/promises";
import assert from "node:assert/strict";

for (const path of process.argv.slice(2)) {
    const bytes = await readFile(path);
    const module = await WebAssembly.compile(bytes); // Full engine validation.
    const imports = WebAssembly.Module.imports(module);
    const exports = new Map(WebAssembly.Module.exports(module).map(({name, kind}) => [name, kind]));
    assert(imports.every(({module, kind}) => module === "carrot_host" && kind === "function"), path);
    for (const name of ["carrot_start", "carrot_alloc", "carrot_free"]) {
        assert.equal(exports.get(name), "function", path);
    }
    assert.equal(exports.get("memory"), "memory", path);
    assert.deepEqual(Array.from(bytes.subarray(0, 8)), [0, 97, 115, 109, 1, 0, 0, 0], path);
    // Section id 8 would run guest code before instantiate returns. Walk only
    // lengths, since compilation above already validates the full contents.
    for (let cursor = 8; cursor < bytes.length;) {
        const section = bytes[cursor++];
        assert.notEqual(section, 8, `${path}: guest must have no start section`);
        let size = 0;
        for (let shift = 0;; shift += 7) {
            assert(shift < 35 && cursor < bytes.length, path);
            const byte = bytes[cursor++];
            size += (byte & 0x7f) * 2 ** shift;
            if (!(byte & 0x80)) break;
        }
        cursor += size;
        assert(cursor <= bytes.length, path);
    }
}
