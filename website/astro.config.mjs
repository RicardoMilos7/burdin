// @ts-check
import { readFileSync } from 'node:fs';
import { defineConfig } from 'astro/config';
import mdx from '@astrojs/mdx';
import { ironDark, ironLight } from './src/styles/code-themes.mjs';

// Where the site is published. GitHub Pages serves a project site from /<repo>/, so the deploy workflow sets
// CARROT_SITE_BASE=/carrot/; a local build (and a custom domain later) keeps the root.
const base = process.env.CARROT_SITE_BASE || '/';
const site = process.env.CARROT_SITE_URL || 'https://ricardomilos7.github.io';

// The highlighter reads the same TextMate grammar as the VS Code extension, so the site and the
// editor color Carrot code the same way. The grammar is named `carrot` (`ct` is an alias).
const carrotGrammar = JSON.parse(
	readFileSync(new URL('../editors/vscode/syntaxes/carrot.tmLanguage.json', import.meta.url), 'utf8'),
);
carrotGrammar.name = 'carrot';

// https://astro.build/config
export default defineConfig({
	// The dev toolbar adds a script and a dozen modules to every page in development.
	devToolbar: { enabled: false },
	site,
	base,
	markdown: {
		shikiConfig: {
			langs: [carrotGrammar],
			themes: { light: ironLight, dark: ironDark },
			langAlias: { ct: 'carrot', console: 'shellsession' },
		},
	},
	integrations: [mdx()],
});
