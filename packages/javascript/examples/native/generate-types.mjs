import { readFileSync } from 'node:fs';

const schema = JSON.parse(readFileSync(new URL('./schema.json', import.meta.url), 'utf8'));
const types = Object.freeze({ bytes: 'Buffer', byte: 'number' });
const identifier = /^[a-zA-Z_$][a-zA-Z0-9_$]*$/;
const names = new Set();
const lines = ['// Generated from schema.json; do not edit.', 'import type { Buffer } from "node:buffer";', ''];
for (const { name, args, returns } of schema) {
  if (!identifier.test(name) || names.has(name) || !Array.isArray(args) || !Object.hasOwn(types, returns)) {
    throw new TypeError('Invalid native export');
  }
  names.add(name);
  const params = new Set();
  const inputs = args.map(({ name, type }) => {
    if (!identifier.test(name) || params.has(name) || !Object.hasOwn(types, type)) {
      throw new TypeError('Invalid native parameter');
    }
    params.add(name);
    return `${name}: ${types[type]}`;
  });
  lines.push(`export function ${name}(${inputs.join(', ')}): ${types[returns]};`);
}
console.log(lines.join('\n'));
