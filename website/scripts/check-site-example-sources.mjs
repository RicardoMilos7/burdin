import assert from 'node:assert/strict';
import { documentationSource, embeddedSources } from './site-example-sources.mjs';

// A normal Radish main must be executed, so its assertions cannot silently pass a type check.
const brokenAssertion = 'fn main() { assert(false) }';
assert.deepEqual(documentationSource(brokenAssertion, { radish: true }), {
    source: brokenAssertion, command: 'run',
});
assert.equal(documentationSource(brokenAssertion).command, 'check');
assert.equal(documentationSource(brokenAssertion, { radish: true, info: 'no-run' }).command, 'check');
assert.equal(documentationSource(brokenAssertion, { radish: true, info: 'fragment' }), undefined);
const tests = documentationSource('test "a condition" { assert(false)? }', { radish: true });
assert.equal(tests.command, 'test');
assert.equal(documentationSource('test \"native\" {}', { radish: true, info: 'no-run' }).command, 'check');
assert.match(tests.source, /fn main\(\) \{\}/);
assert.equal(documentationSource('fn helper() {}', { radish: true }).command, 'run');

// Use exactly the strings the cards and Architecture page render, without lossy regex extraction.
const syntaxError = 'fn main( INVALID';
const embedded = embeddedSources([{ id: 'card', source: syntaxError }], brokenAssertion);
assert.equal(embedded[0].name, 'src/components/radish/examples.ts#card');
assert.equal(embedded[0].source, syntaxError);
assert.equal(embedded[0].command, 'check');
assert.equal(embedded[1].source, brokenAssertion);
assert.equal(embedded[1].command, 'run');
assert.throws(() => embeddedSources([{ id: 'card', source: '' }], brokenAssertion), /Missing source/);
assert.throws(() => embeddedSources([{ id: 'a', source: 'x' }, { id: 'a', source: 'y' }], 'z'), /duplicate/);
console.log('Website source policy: Radish assertions execute, native no-run compiles, embedded sources checked');
