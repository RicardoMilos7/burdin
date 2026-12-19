import { copyFile, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const [, , schemaFile, output] = process.argv;
if (process.argv.length !== 4) {
  console.error('Usage: generate-client.mjs <generated-schema.json> <new-output-directory>');
  process.exitCode = 2;
} else {
  try {
    await generate(schemaFile, output);
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}

async function generate(file, directory) {
  const schema = JSON.parse(await readFile(file, 'utf8'));
  if (schema?.version !== 1 || schema.language !== 'javascript' ||
      !Array.isArray(schema.types) || !Array.isArray(schema.functions)) {
    throw new TypeError('Expected a version 1 JavaScript export schema');
  }
  const typeNames = new Set();
  for (const type of schema.types) addName(typeNames, type.name);

  function toType(source, depth = 0) {
    if (typeof source !== 'string' || depth > 64) throw new TypeError('Invalid Carrot type');
    const type = source.trim();
    if (type === 'String') return 'string';
    if (type === 'bool') return 'boolean';
    if (type === 'i32' || type === 'f64') return 'number';
    if (type === '()') return 'null';
    if (typeNames.has(type)) return `CarrotTypes[${JSON.stringify(type)}]`;
    const wrapper = /^(List|Option)<(.+)>$/.exec(type);
    if (!wrapper) throw new TypeError(`Unsupported Carrot type: ${type}`);
    const value = toType(wrapper[2], depth + 1);
    return wrapper[1] === 'Option' ? `(${value} | null)` : `Array<${value}>`;
  }

  function fields(params) {
    const fieldNames = new Set();
    return params.map(({ name, type }) => {
      addName(fieldNames, name);
      return `${JSON.stringify(name)}: ${toType(type)};`;
    }).join(' ');
  }

  const types = schema.types.map(({ name, fields: members }) =>
    `    ${JSON.stringify(name)}: { ${fields(members)} };`);
  const methodNames = new Set();
  const functions = schema.functions.map(({ name, parameters, result }) => {
    addName(methodNames, name);
    const args = parameters.length === 0 ? '' : `args: { ${fields(parameters)} }`;
    return `    ${JSON.stringify(name)}(${args}): Promise<${toType(result)}>;`;
  });
  const declarations = [
    '// Generated from a Carrot JavaScript export schema. Do not edit.',
    "export { CarrotCallError } from './carrot-client.mjs';",
    'export interface CarrotTypes {', ...types, '}',
    'export interface CarrotExports {', ...functions, '}',
    'export declare function connect(executable: string, options?: { timeoutMs?: number }): CarrotExports;',
    '',
  ].join('\n');
  const source = [
    '// Generated from a Carrot JavaScript export schema. Do not edit.',
    "import { createBindings } from './carrot-client.mjs';",
    "export { CarrotCallError } from './carrot-client.mjs';",
    // Parse data instead of inserting an object literal with special __proto__ keys.
    `const schema = JSON.parse(${JSON.stringify(JSON.stringify(schema))});`,
    'export function connect(executable, options) {',
    '  return createBindings(executable, schema, options);',
    '}',
    '',
  ].join('\n');

  await mkdir(directory);
  try {
    for (const part of ['carrot-client.mjs', 'carrot-client.d.mts', 'json-value.mjs']) {
      await copyFile(new URL(part, import.meta.url), join(directory, part));
    }
    await writeFile(join(directory, 'index.mjs'), source, { flag: 'wx' });
    await writeFile(join(directory, 'index.d.mts'), declarations, { flag: 'wx' });
  } catch (error) {
    await rm(directory, { recursive: true, force: true });
    throw error;
  }
}

function addName(names, name) {
  if (typeof name !== 'string' || !/^[A-Za-z_][A-Za-z0-9_]*$/.test(name) || names.has(name)) {
    throw new TypeError('Duplicate or invalid identifier in export schema');
  }
  names.add(name);
}
