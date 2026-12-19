import { statSync, readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { jsonValue, max, PayloadLimit } from './json-value.mjs';

const [modulePath, name, inputPath, outputPath, mode] = process.argv.slice(2);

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
