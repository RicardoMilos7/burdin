// @ts-check
import { readFileSync } from 'node:fs';
import { defineConfig } from 'astro/config';
import mdx from '@astrojs/mdx';
import { ironDark, ironLight } from './src/styles/code-themes.mjs';

// Where the site is published. GitHub Pages serves a project site from /<repo>/, so the deploy workflow sets
// CARROT_SITE_BASE=/carrot/; a local build (and a custom domain later) keeps the root.
const base = process.env.CARROT_SITE_BASE || '/';
const site = process.env.CARROT_SITE_URL || 'https://ricardomilos7.github.io';

// The landing page points at the latest published release. Ask GitHub for it at build time (the release workflow
// dispatches a rebuild when it publishes one); an offline build falls back to the workspace manifest's version.
const carrotManifest = readFileSync(new URL('../Cargo.toml', import.meta.url), 'utf8');
const carrotVersion = /^version = "([^"]+)"/m.exec(carrotManifest)?.[1];
if (!carrotVersion) throw new Error('Cargo.toml has no workspace version');
const repo = 'RicardoMilos7/carrot';
const release = {
	version: carrotVersion,
	url: `https://github.com/${repo}/releases/tag/v${carrotVersion}`,
};
try {
	const headers = {
		Accept: 'application/vnd.github+json',
		'User-Agent': 'carrot-website',
		...(process.env.GITHUB_TOKEN ? { Authorization: `Bearer ${process.env.GITHUB_TOKEN}` } : {}),
	};
	const response = await fetch(`https://api.github.com/repos/${repo}/releases/latest`, {
		headers,
		signal: AbortSignal.timeout(5000),
	});
	if (!response.ok) throw new Error(`GitHub API returned ${response.status}`);
	const data = await response.json();
	const version = typeof data.tag_name === 'string' ? data.tag_name.replace(/^v/, '') : '';
	if (!version) throw new Error('the latest release has no tag');
	release.version = version;
	release.url =
		typeof data.html_url === 'string' ? data.html_url : `https://github.com/${repo}/releases/tag/v${version}`;
} catch (error) {
	console.warn(`Using Cargo.toml version ${carrotVersion}: ${String(error)}`);
}

// The highlighter reads the same TextMate grammar as the VS Code extension, so the site and the
// editor color Carrot code the same way. The grammar is named `carrot` (`ct` is an alias).
const carrotGrammar = JSON.parse(
	readFileSync(new URL('../editors/vscode/syntaxes/carrot.tmLanguage.json', import.meta.url), 'utf8'),
);
carrotGrammar.name = 'carrot';

const docsChannel = process.env.CARROT_DOCS_CHANNEL === 'nightly' ? 'nightly' : 'stable';

// https://astro.build/config
export default defineConfig({
	// The dev toolbar adds a script and a dozen modules to every page in development.
	devToolbar: { enabled: false },
	site,
	base,
	vite: {
		define: {
			__CARROT_RELEASE_VERSION__: JSON.stringify(release.version),
			__CARROT_RELEASE_URL__: JSON.stringify(release.url),
			__CARROT_DOCS_CHANNEL__: JSON.stringify(docsChannel),
		},
	},
	markdown: {
		shikiConfig: {
			langs: [carrotGrammar],
			themes: { light: ironLight, dark: ironDark },
			langAlias: { ct: 'carrot', console: 'shellsession' },
		},
	},
	integrations: [mdx()],
});
