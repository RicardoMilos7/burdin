import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const html = readFileSync(new URL('../dist/radish/index.html', import.meta.url), 'utf8');
assert.match(html, /<h1[^>]*>Radish/);
assert.match(html, /<nav[^>]*aria-label="Radish"/);
assert.doesNotMatch(html, /aria-label="Search documentation"/);
for (const path of ['docs', 'docs/migration', 'docs/testing', 'docs/full-stack', 'docs/forms', 'docs/data', 'docs/styling']) {
    const doc = readFileSync(new URL('../dist/radish/' + path + '/index.html', import.meta.url), 'utf8');
    assert.match(doc, /aria-label="Radish documentation"/);
    assert.match(doc, /<nav[^>]*aria-label="Radish"/);
}
const carrot = readFileSync(new URL('../dist/index.html', import.meta.url), 'utf8');
assert.match(carrot, /Explore Radish, the desktop UI framework/);

for (const group of ['apps', 'controls', 'projects']) {
    assert.ok(html.includes(`id="gallery-${group}"`), `missing Radish screenshot group: ${group}`);
}
assert.ok(html.includes('/radish/docs/#navigate-between-screens'), 'missing navigation guide link');
const start = readFileSync(new URL('../dist/radish/docs/index.html', import.meta.url), 'utf8');
assert.ok(start.includes('id="navigate-between-screens"'), 'missing navigation guide section');
assert.ok(html.includes('/radish/docs/data/#find-a-record-by-name'), 'missing Find guide link');
assert.ok(html.includes('id="capture-find-commands"'), 'missing Find and recent commands gallery entry');
assert.match(html, /alt="[^"]*STRASSE[^"]*Straße[^"]*marked Recent\./);
const data = readFileSync(new URL('../dist/radish/docs/data/index.html', import.meta.url), 'utf8');
assert.ok(data.includes('id="find-a-record-by-name"'), 'missing Find guide section');
assert.ok(data.includes('#capture-find-commands'), 'missing Find software capture link');
const styling = readFileSync(new URL('../dist/radish/docs/styling/index.html', import.meta.url), 'utf8');
assert.ok(styling.includes('#capture-find-commands'), 'missing recent commands software capture link');
const captures = ['counter-day', 'counter-night', 'controls', 'tasks', 'form', 'browser', 'chart', 'harvest-sync', 'delivery-date', 'find-commands', 'filters', 'reorder', 'navigation', 'dual-search', 'inspector', 'unsaved-note', 'undo-notice'];
for (const name of captures) {
    assert.ok(html.includes('/radish/' + name + '.png'));
    const bytes = readFileSync(new URL('../dist/radish/' + name + '.png', import.meta.url));
    assert.equal(bytes.subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
    assert.equal(bytes.readUInt32BE(16), 900);
    assert.equal(bytes.readUInt32BE(20), 532);
}

let click;
const theme = {
    attributes: new Map([['disabled', '']]),
    setAttribute(name, value) { this.attributes.set(name, value); },
    removeAttribute(name) { this.attributes.delete(name); },
    addEventListener(name, fn) { assert.equal(name, 'click'); click = fn; },
};
const label = { textContent: '' };
const main = { night: false, toggleAttribute(name, state) { assert.equal(name, 'data-ui-night'); this.night = state; } };
const stage = {
    dataset: {},
    closest: () => main,
    querySelector: (selector) => selector === '[data-ui-theme]' ? theme : label,
};
globalThis.document = { documentElement: { dataset: {} }, querySelectorAll: () => [stage] };
const saved = new Map();
Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: { getItem: (key) => saved.get(key), setItem: (key, value) => saved.set(key, value) },
});
await import('../src/scripts/desktop-ui.ts');
assert.equal(theme.attributes.get('aria-pressed'), 'false');
assert.equal(theme.attributes.has('disabled'), false);
assert.equal(label.textContent, 'Switch to Night');
click();
assert.equal(theme.attributes.get('aria-pressed'), 'true');
assert.equal(stage.dataset.style, 'night');
assert.equal(document.documentElement.dataset.theme, 'dark');
assert.equal(main.night, true);
assert.equal(saved.get('carrot-desktop-ui'), 'night');
assert.equal(label.textContent, 'Switch to Day');
click();
assert.equal(theme.attributes.get('aria-pressed'), 'false');
assert.equal(stage.dataset.style, 'day');
assert.equal(document.documentElement.dataset.theme, 'light');
assert.equal(main.night, false);
console.log(`Radish: ${captures.length} real PNG screenshots and day/night control verified`);
