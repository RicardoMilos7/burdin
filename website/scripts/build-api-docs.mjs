// Generates the API reference with `carrot doc`: one static site per official package under
// public/api/<name>/, and the standard library's under public/api/std/ when the compiler can
// document it (`carrot doc --std`). The pages are the compiler's own output, so they always match
// the source; the website only links to them (src/pages/api/index.astro).
//
// The compiler is `carrot` on the PATH, or the path in the CARROT environment variable.
// Usage: node scripts/build-api-docs.mjs

import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(fileURLToPath(new URL('..', import.meta.url)));
const packagesDir = resolve(root, '..', 'packages');
const out = join(root, 'public', 'api');
const carrot = process.env.CARROT || 'carrot';

// The output is regenerated from scratch, so a package that was removed leaves no pages behind.
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

function doc(args, name) {
	const result = spawnSync(carrot, ['doc', ...args, '-o', join(out, name)], { encoding: 'utf8' });
	if (result.error) {
		console.error(`error: cannot run ${carrot}: ${result.error.message}`);
		process.exit(2);
	}
	return result;
}

function verifyRadishReference(dir) {
	const home = readFileSync(join(dir, 'index.html'), 'utf8');
	const modules = home.match(/<h2 id="modules">Modules<\/h2>\s*<table[^>]*>([\s\S]*?)<\/table>/)?.[1];
	const names = [...(modules ?? '').matchAll(/class="item-kind-module" href="[^"]+">([^<]+)<\/a>/g)];
	if (!names.length || names.some(([, name]) =>
		/(?:^|\.)(?:\w+_tests|data_bench|render_cpu|render_gpu|layout|retained)$/.test(name))) {
		throw new Error('the Radish API overview exposes an internal module, or the module table is missing');
	}
	const exports = home.match(/<h2 id="reexports">Re-exports<\/h2>\s*<table[^>]*>([\s\S]*?)<\/table>/)?.[1];
	const links = [...(exports ?? '').matchAll(/href="([^"]+)"/g)];
	if (!links.length || !home.includes('/carrot/radish/docs/')) {
		throw new Error('the Radish API overview is missing re-export links or the handbook');
	}
	for (const [, href] of links) {
		if (/^https?:\/\//.test(href)) continue;
		const [file, fragment] = href.split('#');
		const target = join(dir, file || 'index.html');
		if (!existsSync(target) || (fragment && !readFileSync(target, 'utf8').includes(`id="${fragment}"`))) {
			throw new Error(`broken Radish re-export link: ${href}`);
		}
	}

	const search = readFileSync(join(dir, 'search-index.js'), 'utf8');
	const assignment = search.match(/^window\.CARROT_DOC_INDEX = (\[[\s\S]*\]);\s*$/);
	if (!assignment) throw new Error('the Radish API search index is missing its data array');
	const entries = JSON.parse(assignment[1]);
	for (const name of ['ComboChoice', 'text_input', 'Effect', 'Driver', 'button']) {
		const matches = entries.filter((entry) => entry.n === name && entry.p === `radish.${name}`);
		if (matches.length !== 1 || !existsSync(join(dir, matches[0].u.split('#')[0]))) {
			throw new Error(`missing or duplicate Radish import in API search: radish.${name}`);
		}
	}
}

let failures = 0;

// The standard library is built into the compiler, so it is not documented as an ordinary package:
// `--std` documents the one this compiler carries.
const std = doc(['--std'], 'std');
if (std.status === 0) {
	console.log('std: documented');
} else {
	rmSync(join(out, 'std'), { recursive: true, force: true });
	console.log('std: skipped (this compiler cannot document the standard library; the site links to the guide page)');
}

const packages = readdirSync(packagesDir, { withFileTypes: true })
	.filter((entry) => entry.isDirectory() && existsSync(join(packagesDir, entry.name, 'carrot.toml')))
	.map((entry) => entry.name)
	.sort();

for (const name of packages) {
	const result = doc([join(packagesDir, name)], name);
	if (result.status === 0) {
		try {
			if (name === 'radish') verifyRadishReference(join(out, name));
			console.log(`${name}: documented`);
		} catch (error) {
			failures += 1;
			console.error(`FAIL ${name}\n${error.message}\n`);
		}
	} else {
		failures += 1;
		console.error(`FAIL ${name}\n${(result.stderr || result.stdout).trimEnd()}\n`);
	}
}

console.log(`\n${packages.length - failures} of ${packages.length} packages documented in ${out}`);
process.exit(failures === 0 ? 0 : 1);
