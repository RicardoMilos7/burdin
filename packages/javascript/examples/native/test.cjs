const assert = require('node:assert/strict');
const { transform } = require(process.argv[2]);
const input = Buffer.from([0, 65, 195, 169, 255]);
assert.deepEqual(transform(transform(input, 3), 3), input);
const utf8 = Buffer.from("Radish café\u0000", "utf8");
assert.equal(transform(transform(utf8, 3), 3).toString("utf8"), "Radish café\u0000");
assert.notEqual(transform(input, 3), input);
assert.deepEqual(transform(Buffer.alloc(0), 3), Buffer.alloc(0));
assert.throws(() => transform(input, 0), { code: 'ERR_CARROT_TRANSFORM' });
assert.throws(() => transform(input, 2.5), { code: 'ERR_CARROT_ARGUMENT' });
assert.throws(() => transform(Buffer.alloc(1048577), 3), { code: 'ERR_CARROT_ARGUMENT' });
assert.throws(() => transform("wrong", 3), { code: 'ERR_CARROT_ARGUMENT' });
assert.throws(() => transform(input), { code: 'ERR_CARROT_ARGUMENT' });
assert.throws(() => transform(input, 3, 'extra'), { code: 'ERR_CARROT_ARGUMENT' });
for (const key of [NaN, Infinity, -1, 256, '3', null]) {
  assert.throws(() => transform(input, key), { code: 'ERR_CARROT_ARGUMENT' });
}

const parent = Buffer.from([255, 0, 65, 195, 169, 255]);
const view = parent.subarray(1, -1);
const result = transform(view, 255);
assert.deepEqual(transform(result, 255), view);
assert.deepEqual(parent, Buffer.from([255, 0, 65, 195, 169, 255]));
result[0] = 123;
assert.equal(view[0], 0);
const limit = Buffer.alloc(1048576, 42);
assert.deepEqual(transform(transform(limit, 3), 3), limit);
for (let i = 0; i < 128; i++) {
  const byte = Buffer.from([i]);
  assert.deepEqual(transform(transform(byte, 3), 3), byte);
}
console.log('Native Carrot addon passed');
