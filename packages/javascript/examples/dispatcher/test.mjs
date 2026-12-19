import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';
import { CarrotModule, createBindings } from '../../src/carrot-client.mjs';

const executable = process.argv[2];
const module = new CarrotModule(executable);
const schema = JSON.parse(await readFile(new URL('schema.json', import.meta.url), 'utf8'));
const exports = createBindings(executable, schema);
const greeting = 'café\u0000';
const options = { text: greeting, count: 2 };
const expected = { words: [greeting, greeting], repeated: true };
assert.deepEqual(await exports.repeat(options), expected);
assert.deepEqual(await module.bind('repeat')(options), expected);
assert.deepEqual(await Promise.all([exports.repeat(options), exports.repeat(options)]), [expected, expected]);
assert.deepEqual(await exports.repeat({ text: '', count: 0 }), { words: [], repeated: false });
await assert.rejects(exports.repeat({ count: 2 }), { code: 'ARGUMENTS' });
await assert.rejects(exports.repeat({ ...options, extra: true }), { code: 'ARGUMENTS' });
await assert.rejects(module.call('repeat', { ...options, count: 9007199254740992 }), { code: 'ARGUMENTS' });
await assert.rejects(module.call('repeat', { ...options, text: 'a'.repeat(1048577) }), { code: 'INPUT_LIMIT' });
await assert.rejects(exports.repeat({ text: 'oops', count: 100 }), { code: 'CARROT_ERROR' });
await assert.rejects(exports.repeat({ text: 'oops', count: 'wrong' }), { code: 'CARROT_ERROR' });
await assert.rejects(module.call('broken'), { code: 'RESULT' });
await assert.rejects(module.call('oversized'), { code: 'OUTPUT_LIMIT' });
await assert.rejects(new CarrotModule(executable, { timeoutMs: 200 }).call('timeout'), { code: 'TIMEOUT' });
await assert.rejects(new CarrotModule(executable + '.missing').call('repeat'), { code: 'SPAWN' });
assert.deepEqual(await exports.repeat(options), expected);
if (process.argv[3]) {
  const { connect } = await import(pathToFileURL(process.argv[3]).href);
  assert.deepEqual(await connect(executable).repeat(options), expected);
}
console.log('Typed Carrot dispatcher client passed');
