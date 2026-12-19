// Checks every Carrot program on the site against the compiler.
//
//   1. examples/*.ct: each program is run. Its standard output must equal examples/<name>.out, and its
//      exit status must equal examples/<name>.status (0 when that file is absent). A program's
//      standard input comes from examples/<name>.in when that file exists.
//   2. snippets/*.ct: each program must compile and run without error.
//   3. Native desktop examples are compiled without opening a window.
//   4. The ```carrot code blocks in src/content/docs: each block must compile. A block without
//      `fn main` gets an empty one appended, so a block of declarations is checked too. A block with
//      `test` items is run with `carrot test`; Radish blocks execute with `run` (or `check` for
//      explicit `no-run` native-window snippets). Other guides are checked without execution.
//      A block whose info string says `fragment` (```carrot fragment) is not checked.
//   5. Embedded Radish sources are checked; the headless Architecture program also runs.
//
// The compiler is `carrot` on the PATH, or the path in the CARROT environment variable.
// Usage: node scripts/check-examples.mjs [--filter source-label]

import { spawnSync } from 'node:child_process';
import './check-site-example-sources.mjs';
import { documentationSource, embeddedSources } from './site-example-sources.mjs';
import { examples as radishCards } from '../src/components/radish/examples.ts';
import { counterSource } from '../src/components/radish/architecture-example.ts';
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, extname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(fileURLToPath(new URL('..', import.meta.url)));
const carrot = process.env.CARROT || 'carrot';
const args = process.argv.slice(2);
if (args.length && (args.length !== 2 || args[0] !== '--filter' || !args[1])) {
    throw new Error('Usage: node scripts/check-examples.mjs [--filter source-label]');
}
const filter = args[1];
const selected = (label) => !filter || label.includes(filter);
const workDir = mkdtempSync(join(tmpdir(), 'carrot-site-'));

let failures = 0;
let passed = 0;

function fail(where, message) {
	failures += 1;
	console.error(`FAIL ${where}\n${message.trimEnd()}\n`);
}

function pass() {
	passed += 1;
}

function readOptional(path) {
	try {
		return readFileSync(path, 'utf8');
	} catch {
		return undefined;
	}
}

function normalize(text) {
	return text.replace(/\r\n/g, '\n').trimEnd();
}

function listFiles(dir, predicate) {
	const found = [];
	for (const entry of readdirSync(dir)) {
		const path = join(dir, entry);
		if (statSync(path).isDirectory()) {
			found.push(...listFiles(path, predicate));
		} else if (predicate(path)) {
			found.push(path);
		}
	}
	return found.sort();
}

const exampleTimeoutMs = 60_000;
// An executable Radish guide block can build the UI stack from an empty package cache.
// Keep the ordinary check budget for type checks, snippets and other examples.
const radishExecutableTimeoutMs = 180_000;

function runCarrot(args, input, timeout = exampleTimeoutMs) {
	return spawnSync(carrot, args, { encoding: 'utf8', input: input ?? '', timeout });
}

function outputOf(result) {
	const details = [];
	if (result.error) details.push(`${result.error.code ?? 'spawn error'}: ${result.error.message}`);
	if (result.signal) details.push(`signal: ${result.signal}`);
	return [`${result.stdout ?? ''}${result.stderr ?? ''}`, ...details].filter(Boolean).join('\n');
}

// 1. Examples: run, compare the output and the exit status.
const examplesDir = join(root, 'examples');
for (const file of listFiles(examplesDir, (p) => extname(p) === '.ct')) {
	const name = relative(root, file);
	if (!selected(name)) continue;
	const base = join(examplesDir, basename(file, '.ct'));
	const expectedOut = readOptional(`${base}.out`);
	if (expectedOut === undefined) {
		fail(name, `missing ${basename(base)}.out with the expected standard output`);
		continue;
	}
	const expectedStatus = Number(readOptional(`${base}.status`)?.trim() ?? '0');
	const stdin = readOptional(`${base}.in`) ?? '';
	const result = runCarrot(['run', file], stdin);
	if (result.error) {
		fail(name, outputOf(result));
		continue;
	}
	const actual = normalize(result.stdout ?? '');
	if (actual !== normalize(expectedOut)) {
		fail(name, `standard output differs from ${basename(base)}.out\n--- expected\n${normalize(expectedOut)}\n--- actual\n${actual}`);
	} else if (result.status !== expectedStatus) {
		fail(name, `exit status ${result.status}, expected ${expectedStatus}\n${outputOf(result)}`);
	} else {
		pass();
	}
}

// 2. Snippets: each must compile and run.
const snippetsDir = join(root, 'snippets');
for (const file of listFiles(snippetsDir, (p) => extname(p) === '.ct')) {
	const name = relative(root, file);
	if (!selected(name)) continue;
	const result = runCarrot(['run', file]);
	if (result.status !== 0) {
		fail(name, `exit status ${result.status}\n${outputOf(result)}`);
	} else {
		pass();
	}
}

// Desktop examples are checked but not run here. A package target is checked
// as one unit; its internal modules are not standalone applications.
const nativeExamples = listFiles(join(root, 'native-examples'), (p) => extname(p) === '.ct');
const radishExamples = join(root, '..', 'packages', 'radish', 'examples');
for (const entry of readdirSync(radishExamples, { withFileTypes: true })) {
	const target = join(radishExamples, entry.name);
	if (entry.isFile() && extname(target) === '.ct') {
		nativeExamples.push(target);
	} else if (entry.isDirectory() && readOptional(join(target, 'carrot.toml')) !== undefined) {
		nativeExamples.push(target);
	}
}
for (const target of nativeExamples.sort()) {
	if (!selected(relative(root, target))) continue;
	const result = runCarrot(['check', target]);
	if (result.status !== 0) fail(relative(root, target), outputOf(result));
	else pass();
}

// 4. All docs compile; Radish docs also execute assertions unless explicitly `no-run`.
const docsDir = join(root, 'src', 'content', 'docs');
const blockPattern = /^```carrot([^\n]*)\n([\s\S]*?)^```[ \t]*$/gm;
let blockIndex = 0;
for (const file of listFiles(docsDir, (p) => /\.mdx?$/.test(p))) {
	const text = readFileSync(file, 'utf8');
	const name = relative(root, file);
	for (const match of text.matchAll(blockPattern)) {
		blockIndex += 1;
		const info = match[1].trim();
		if (info.split(/\s+/).includes('fragment')) {
			continue;
		}
		const line = text.slice(0, match.index).split('\n').length;
		const where = `${name}:${line} (code block)`;
		if (!selected(where)) continue;
		const radish = relative(docsDir, file).split(/[\\/]/)[0] === 'radish';
		const block = documentationSource(match[2], { info, radish });
		const path = join(workDir, `block-${blockIndex}.ct`);
		writeFileSync(path, block.source);
		const timeout = radish && (block.command === 'run' || block.command === 'test')
			? radishExecutableTimeoutMs : exampleTimeoutMs;
		const result = runCarrot([block.command, path], undefined, timeout);
		if (result.status !== 0) {
			fail(where, `exit status ${result.status}\n${outputOf(result)}`);
		} else {
			pass();
		}
	}
}

// 5. Check the same embedded strings used by the Examples and Architecture pages.
for (const { name, source, command } of embeddedSources(radishCards, counterSource)) {
    if (!selected(name)) continue;
    const path = join(workDir, `embedded-${++blockIndex}.ct`);
    writeFileSync(path, source);
    const result = runCarrot([command, path]);
    if (result.status !== 0) fail(name, `exit status ${result.status}\n${outputOf(result)}`);
    else pass();
}

rmSync(workDir, { recursive: true, force: true });
if (filter && passed + failures === 0) fail(filter, 'No Carrot programs matched this source label.');

if (failures > 0) {
	console.error(`${failures} check(s) failed, ${passed} passed.`);
	process.exit(1);
}
console.log(`All ${passed} Carrot programs on the site check out.`);
