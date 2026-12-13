// Check the foreground/background pairs used by the landing page, docs and syntax themes.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { ironDark, ironLight } from '../src/styles/code-themes.mjs';

function luminance(hex) {
	const [r, g, b] = hex.slice(1).match(/../g).map((pair) => {
		const c = parseInt(pair, 16) / 255;
		return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
	});
	return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

const css = readFileSync(new URL('../src/styles/theme.css', import.meta.url), 'utf8');
for (const theme of [ironLight, ironDark]) {
	const block = css.split(`:root[data-theme='${theme.type}'] {`)[1].split('}')[0];
	const colors = Object.fromEntries([...block.matchAll(/--([\w-]+): (#[\da-f]{6});/gi)].map(([, key, hex]) => [key, hex]));
	let minimum = Infinity;
	function check(foreground, background) {
		const [lo, hi] = [foreground, background].map(luminance).sort((a, b) => a - b);
		const ratio = (hi + 0.05) / (lo + 0.05);
		assert(ratio >= 4.5, `${foreground} on ${background} has contrast ${ratio}`);
		minimum = Math.min(minimum, ratio);
	}
	for (const text of ['white', 'gray-1', 'gray-2', 'gray-3', 'text-accent']) {
		for (const surface of ['black', 'bg-nav', 'gray-6']) {
			check(colors['sl-color-' + text], colors['sl-color-' + surface]);
		}
	}
	check(colors['carrot-button-fg'], colors['carrot-button-bg']);
	check(colors['carrot-window-title-fg'], colors['carrot-window-title-bg']);
	check(colors['carrot-window-run-fg'], colors['carrot-window-run-bg']);
	check(colors['carrot-window-run-cmd'], colors['carrot-window-run-bg']);
	assert.notEqual(
		colors['carrot-window-title-bg'],
		colors['carrot-code-bg'],
		`${theme.type} window title background must differ from code background`,
	);
	assert.notEqual(
		colors['carrot-window-run-bg'],
		colors['carrot-code-bg'],
		`${theme.type} window run background must differ from code background`,
	);
	for (const token of theme.tokenColors) check(token.settings.foreground, theme.colors['editor.background']);
	console.log(`${theme.type} text contrast ≥ ${minimum.toFixed(2)}:1`);
}
