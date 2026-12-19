import { statSync, readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const [modulePath, name, inputPath, outputPath] = process.argv.slice(2);
const max = 1024 * 1024;
try {
  const size = statSync(inputPath).size;
  if (size > max) throw new RangeError();
  const input = readFileSync(inputPath);
  const local = await import(pathToFileURL(modulePath).href);
  if (!Object.hasOwn(local, name) || typeof local[name] !== 'function') {
    process.exitCode = 20;
  } else {
    const result = await local[name](input);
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
