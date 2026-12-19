import { statSync, readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const [modulePath, name, inputPath, outputPath, mode] = process.argv.slice(2);
const max = 1024 * 1024;
class PayloadLimit extends RangeError {}

// Reject values that JSON.stringify would silently coerce or omit. Copy own
// data properties only; do not invoke getters or custom serialization.
function jsonValue(value, seen = new Set(), budget = { left: max }, depth = 0) {
  if (--budget.left < 0) throw new PayloadLimit();
  if (depth > 64) throw new RangeError();
  if (typeof value === 'string') {
    budget.left -= value.length;
    if (budget.left < 0) throw new PayloadLimit();
    return value;
  }
  if (value === null || typeof value === 'boolean') return value;
  if (typeof value === 'number' && Number.isFinite(value) &&
      (!Number.isInteger(value) || Number.isSafeInteger(value))) return value;
  if (typeof value !== 'object' || seen.has(value)) throw new TypeError();
  seen.add(value);
  let result;
  if (Array.isArray(value)) {
    if (value.length > budget.left) throw new PayloadLimit();
    if (Reflect.ownKeys(value).length !== value.length + 1) throw new TypeError();
    result = [];
    for (let i = 0; i < value.length; i++) {
      const field = Object.getOwnPropertyDescriptor(value, i);
      if (!field || !Object.hasOwn(field, 'value')) throw new TypeError();
      result.push(jsonValue(field.value, seen, budget, depth + 1));
    }
  } else {
    const proto = Object.getPrototypeOf(value);
    if (proto !== null && proto !== Object.prototype) throw new TypeError();
    result = Object.create(null);
    for (const key of Reflect.ownKeys(value)) {
      const field = Object.getOwnPropertyDescriptor(value, key);
      if (typeof key !== 'string' || !field.enumerable || !Object.hasOwn(field, 'value'))
        throw new TypeError();
      budget.left -= key.length;
      result[key] = jsonValue(field.value, seen, budget, depth + 1);
    }
  }
  seen.delete(value);
  return result;
}

try {
  const size = statSync(inputPath).size;
  if (size > max) throw new RangeError();
  const input = readFileSync(inputPath);
  let args = [input];
  if (mode === 'json') {
    try {
      args = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(input));
      if (!Array.isArray(args) || args.length > 64) throw new TypeError();
      // It is already plain parsed JSON; validate numeric range and depth.
      jsonValue(args);
    } catch {
      process.exit(24);
    }
  }
  const local = await import(pathToFileURL(modulePath).href);
  if (!Object.hasOwn(local, name) || typeof local[name] !== 'function') {
    process.exitCode = 20;
  } else {
    let result = await local[name](...args);
    if (mode === 'json') {
      try {
        result = Buffer.from(JSON.stringify(jsonValue(result)));
      } catch (error) {
        process.exit(error instanceof PayloadLimit ? 22 : 25);
      }
    }
    if (!(result instanceof Uint8Array)) {
      process.exitCode = 21;
    } else if (result.byteLength > max) {
      process.exitCode = 22;
    } else {
      writeFileSync(outputPath, result, { flag: 'wx' });
    }
  }
} catch {
  process.exitCode = 23;
}
