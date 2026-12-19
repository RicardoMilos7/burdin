import { spawn } from 'node:child_process';
import { constants } from 'node:fs';
import { mkdtemp, open, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { isAbsolute, join } from 'node:path';
import { jsonValue, max, PayloadLimit } from './json-value.mjs';

export class CarrotCallError extends Error {
  constructor(code, message, cause) {
    super(message, { cause });
    this.name = 'CarrotCallError';
    this.code = code;
  }
}

function callError(code, message, cause) {
  return new CarrotCallError(code, message, cause);
}

function run(executable, args, timeout) {
  return new Promise((resolve, reject) => {
    const child = spawn(executable, args, { stdio: 'ignore', windowsHide: true });
    let expired = false;
    const timer = setTimeout(() => {
      expired = true;
      child.kill('SIGKILL');
    }, timeout);
    child.once('error', (cause) => {
      clearTimeout(timer);
      reject(callError(expired ? 'TIMEOUT' : 'SPAWN',
        expired ? 'Carrot runner timed out' : 'Could not start Carrot runner', cause));
    });
    child.once('exit', (code) => {
      clearTimeout(timer);
      if (expired) reject(callError('TIMEOUT', 'Carrot runner timed out'));
      else if (code !== 0) reject(callError('CARROT_ERROR', 'Carrot runner rejected the call'));
      else resolve();
    });
  });
}

async function readResult(path) {
  const file = await open(path, constants.O_RDONLY | (constants.O_NONBLOCK ?? 0) |
    (constants.O_NOFOLLOW ?? 0));
  try {
    const info = await file.stat();
    if (!info.isFile()) throw new TypeError('Expected a regular result file');
    if (info.size > max) throw new PayloadLimit();
    const bytes = Buffer.alloc(info.size + 1);
    let used = 0;
    while (used < bytes.length) {
      const entry = await file.read(bytes, used, bytes.length - used, used);
      if (entry.bytesRead === 0) break;
      used += entry.bytesRead;
    }
    if (used > max) throw new PayloadLimit();
    if (used !== info.size) throw new TypeError('Carrot result file size changed');
    const text = new TextDecoder('utf-8', { fatal: true }).decode(bytes.subarray(0, used));
    const value = JSON.parse(text);
    jsonValue(value); // Validate numeric precision and depth before returning.
    return value;
  } finally {
    await file.close();
  }
}

/** Client for a trusted, compiled Carrot dispatcher. Each call starts it once. */
export class CarrotModule {
  #executable;
  #timeout;

  constructor(executable, { timeoutMs = 30_000 } = {}) {
    if (typeof executable !== 'string' || !isAbsolute(executable) ||
        !Number.isInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 2_147_483_647) {
      throw callError('CONFIGURATION', 'Use an absolute runner path and a positive timeout in milliseconds');
    }
    this.#executable = executable;
    this.#timeout = timeoutMs;
  }

  /** Binds an exported operation to a regular async JavaScript function. */
  bind(name) {
    return (args) => this.call(name, args);
  }

  async call(name, args = {}) {
    if (typeof name !== 'string' || !/^[A-Za-z_][A-Za-z0-9_]*$/.test(name) ||
        args === null || typeof args !== 'object' || Array.isArray(args)) {
      throw callError('ARGUMENTS', 'Expected a Carrot operation name and an argument object');
    }
    let payload;
    try {
      payload = Buffer.from(JSON.stringify(jsonValue(args)));
    } catch (cause) {
      if (cause instanceof PayloadLimit) throw callError('INPUT_LIMIT', 'Carrot input exceeds 1 MiB');
      throw callError('ARGUMENTS', 'Carrot arguments must be supported JSON values', cause);
    }
    if (payload.byteLength > max) throw callError('INPUT_LIMIT', 'Carrot input exceeds 1 MiB');

    let scratch;
    try {
      scratch = await mkdtemp(join(tmpdir(), 'carrot-js-'));
      const request = join(scratch, 'request.json');
      const response = join(scratch, 'response.json');
      await writeFile(request, payload, { flag: 'wx', mode: 0o600 });
      await run(this.#executable, [name, request, response], this.#timeout);
      try {
        return await readResult(response);
      } catch (cause) {
        if (cause instanceof PayloadLimit) throw callError('OUTPUT_LIMIT', 'Carrot output exceeds 1 MiB');
        throw callError('RESULT', 'Carrot runner did not return valid JSON', cause);
      }
    } catch (cause) {
      if (cause instanceof CarrotCallError) throw cause;
      throw callError('IO', 'Could not exchange JSON with Carrot runner', cause);
    } finally {
      if (scratch !== undefined) await rm(scratch, { recursive: true, force: true });
    }
  }
}

/** Turns a version-1 annotation-generated schema into named async functions. */
export function createBindings(executable, schema, options) {
  function validName(name) {
    return typeof name === 'string' && /^[A-Za-z_][A-Za-z0-9_]*$/.test(name);
  }
  if (schema?.version !== 1 || schema.language !== 'javascript' || !Array.isArray(schema.functions)) {
    throw callError('CONFIGURATION', 'Expected a version 1 JavaScript export schema');
  }
  const client = new CarrotModule(executable, options);
  const bindings = Object.create(null);
  for (const definition of schema.functions) {
    if (!validName(definition?.name) || !Array.isArray(definition.parameters) ||
        Object.hasOwn(bindings, definition.name)) {
      throw callError('CONFIGURATION', 'Invalid or duplicate Carrot operation');
    }
    const names = new Set();
    for (const param of definition.parameters) {
      if (!validName(param?.name) || names.has(param.name)) {
        throw callError('CONFIGURATION', 'Invalid or duplicate Carrot parameter');
      }
      names.add(param.name);
    }
    const name = definition.name;
    bindings[name] = async (args = {}) => {
      if (args === null || typeof args !== 'object' || Array.isArray(args)) {
        throw callError('ARGUMENTS', 'Expected a Carrot argument object');
      }
      const fields = Reflect.ownKeys(args);
      if (fields.length !== names.size || fields.some((field) => !names.has(field))) {
        throw callError('ARGUMENTS', 'Argument names do not match the Carrot export schema');
      }
      return client.call(name, args);
    };
  }
  return Object.freeze(bindings);
}
