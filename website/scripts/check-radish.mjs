import './check-radish-example-provenance.mjs';
import './check-radish-accessibility.mjs';
import './check-radish-captures.mjs';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import './check-example-copy.mjs';
import './check-radish-social.mjs';
import './check-radish-status.mjs';

const read = (path) => readFileSync(new URL('../dist/' + path, import.meta.url), 'utf8');
const html = read('radish/index.html');
const examples = read('radish/examples/index.html');
const architecture = read('radish/architecture/index.html');
const start = read('radish/docs/index.html');
const data = read('radish/docs/data/index.html');
const styling = read('radish/docs/styling/index.html');

// Landing and shared header.
assert.match(html, /<h1[^>]*>Radish/);
assert.match(html, /<nav[^>]*aria-label="Radish"/);
assert.doesNotMatch(html, /aria-label="Search documentation"/);
assert.doesNotMatch(html, /Switch to Night/i);
assert.doesNotMatch(html, /data-ui-theme/);
assert.match(html, /<header class="radish-top">[\s\S]*data-radish-theme[\s\S]*<\/header>/);
assert.match(html, /<header class="radish-top">[\s\S]*aria-label="Toggle dark mode"[\s\S]*<\/header>/);
assert.match(html, /<a href="[^"]*\/radish\/" aria-current="page">Overview<\/a>/);
for (const href of ['/radish/examples/', '/radish/architecture/', '/radish/docs/']) {
    assert.ok(html.includes(`${href}"`), `missing Radish header link: ${href}`);
}

// The back-to-Carrot link is Carrot, the Carrot icon, and an external arrow.
assert.match(
    html,
    /<a href="[^"]*\/" class="radish-carrot"[^>]*>\s*<span>Carrot<\/span>\s*<img src="[^"]*\/logo\.svg"[^>]*>\s*<span class="radish-carrot-arrow"[^>]*>↗<\/span>\s*<\/a>/,
);
assert.doesNotMatch(html, /Carrot language/);

// The main Carrot site and Radish share the same theme key, and Radish applies it before paint.
assert.match(read('index.html'), /localStorage\.getItem\('carrot-theme'\)/);
for (const page of [html, examples, architecture, start]) {
    assert.ok(page.includes('carrot-theme'), 'Radish page does not read the shared carrot-theme key');
    const head = page.slice(0, page.indexOf('<body'));
    assert.ok(head.includes('carrot-theme'), 'theme script must run in the document head');
    assert.ok(head.includes('dataset.theme'), 'theme script must apply data-theme immediately');
    assert.match(page, /data-radish-theme/);
}
const carrot = read('index.html');
assert.match(carrot, /Explore Radish, the desktop UI framework/);

// Only Counter currently ships both palette captures; don't imply collection-wide parity.
assert.ok(examples.includes('Counter in day and night'));
assert.doesNotMatch(examples, /Day and night ready/);

// Multi-route navigation and active states.
assert.match(examples, /<h1[^>]*>Examples/);
assert.match(examples, /<a href="[^"]*\/radish\/examples\/" aria-current="page">Examples<\/a>/);
assert.match(architecture, /<h1[^>]*>Architecture/);
assert.match(architecture, /<a href="[^"]*\/radish\/architecture\/" aria-current="page">Architecture<\/a>/);
assert.match(start, /<a href="[^"]*\/radish\/docs\/" aria-current="page">Docs<\/a>/);
const docRoutes = readdirSync(new URL('../src/content/docs/radish/docs/', import.meta.url), { recursive: true })
    .filter((name) => /\.mdx?$/.test(name))
    .map((name) => ('docs/' + name.replaceAll('\\', '/').replace(/\.mdx?$/, '').replace(/(?:^|\/)index$/, '')).replace(/\/$/, ''));
for (const path of docRoutes) {
    const doc = read('radish/' + path + '/index.html');
    assert.match(doc, /aria-label="Radish documentation"/);
    assert.match(doc, /<nav[^>]*aria-label="Radish"/);
    assert.match(doc, /data-radish-theme/);
}

// Docs cross-links keep pointing at real capture entries on the landing/Examples pages.
assert.match(html, /id="dui-screens-title"/);
assert.ok(html.includes('/radish/docs/#navigate-between-screens'), 'missing navigation guide link');
assert.ok(start.includes('id="navigate-between-screens"'), 'missing navigation guide section');
assert.ok(html.includes('/radish/docs/data/#find-a-record-by-name'), 'missing Find guide link');
assert.ok(html.includes('id="capture-find-commands"'), 'missing Find and recent commands gallery entry');
assert.match(html, /alt="[^"]*STRASSE[^"]*Straße[^"]*marked Recent\./);
assert.ok(data.includes('id="find-a-record-by-name"'), 'missing Find guide section');
assert.ok(data.includes('#capture-find-commands'), 'missing Find software capture link');
assert.ok(styling.includes('#capture-find-commands'), 'missing recent commands software capture link');

// Major public features retain discoverable, executable guide sections.
assert.ok(data.includes('id="choose-from-a-searchable-combo"'));
assert.ok(data.replace(/<[^>]*>/g, '').includes('carrot test packages/radish/examples/reorder.ct'));
assert.ok(styling.includes('id="install-a-native-menu-and-route-commands"'));
assert.ok(styling.includes('id="show-focus-on-actionable-labels"'));
assert.ok(styling.includes('id="position-responsive-overlays"'));
assert.ok(styling.includes('id="keep-grid-columns-separate"'));
const desktop = read('radish/docs/desktop/index.html');
assert.ok(desktop.includes('id="wire-a-close-guard-to-the-runner"'));
for (const [page, command] of [[styling, 'commands.ct'], [desktop, 'unsaved_note.ct']]) {
    assert.ok(page.replace(/<[^>]*>/g, '').includes('carrot test packages/radish/examples/' + command));
}

// The headless example matrix and the seven-file capture command stay documented.
const testing = read('radish/docs/testing/index.html');
assert.ok(testing.replace(/<[^>]*>/g, '').includes('carrot run tests/s3_ui/form'), 'testing guide omits the form command');
assert.match(testing, /<td><code>form<\/code><\/td>/);
for (const name of ['counter-day', 'counter-night', 'controls', 'tasks', 'form', 'browser', 'chart']) {
    assert.ok(testing.includes(`<code>${name}.png</code>`), `testing guide omits capture output: ${name}`);
}

assert.ok(read('radish/docs/rendering/index.html').includes('id="give-a-custom-widget-real-accessibility-semantics"'));

// Every card that offers copy ships an initially empty live region and focusable source.
for (const card of examples.match(/<article\b[^>]*data-example-card[^>]*>[\s\S]*?<\/article>/g) ?? []) {
    if (!card.includes('data-example-copy')) continue;
    assert.match(card, /<span\b(?=[^>]*role="status")(?=[^>]*aria-live="polite")(?=[^>]*data-copy-status)[^>]*><\/span>/);
    assert.match(card, /<pre\b[^>]*tabindex="0"[^>]*><code\b/);
}
assert.ok(examples.includes('data-example-copy'), 'expected copyable examples');

// Every real capture ships at the documented 900 x 532 size.
const captures = ['counter-day', 'counter-night', 'controls', 'tasks', 'form', 'browser', 'chart', 'harvest-sync', 'delivery-date', 'find-commands', 'filters', 'reorder', 'navigation', 'dual-search', 'inspector', 'inspector-tree', 'unsaved-note', 'undo-notice'];
for (const name of captures) {
    const bytes = readFileSync(new URL('../dist/radish/' + name + '.png', import.meta.url));
    assert.equal(bytes.subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
    assert.equal(bytes.readUInt32BE(16), 900);
    assert.equal(bytes.readUInt32BE(20), 532);
}
for (const name of ['counter-day', 'counter-night', 'controls', 'tasks', 'navigation', 'find-commands', 'harvest-sync', 'delivery-date', 'unsaved-note']) {
    assert.ok(html.includes('/radish/' + name + '.png'), `landing page is missing capture: ${name}`);
}
for (const name of ['counter-day', 'counter-night', 'form', 'filters', 'navigation', 'tasks', 'undo-notice', 'delivery-date', 'chart']) {
    assert.ok(examples.includes('/radish/' + name + '.png'), `examples page is missing capture: ${name}`);
}

// Header theme control toggles the shared theme key and both palette hooks.
const saved = new Map([['carrot-theme', 'dark']]);
const root = { dataset: { theme: 'dark' } };
const stage = { dataset: { style: 'day' } };
let click;
const button = {
    attributes: new Map([['aria-pressed', 'false']]),
    setAttribute(name, value) { this.attributes.set(name, value); },
    addEventListener(name, fn) { assert.equal(name, 'click'); click = fn; },
};
globalThis.document = {
    documentElement: root,
    querySelectorAll: (selector) =>
        selector === '[data-desktop-ui]' ? [stage] : selector === '[data-radish-theme]' ? [button] : [],
};
globalThis.window = { addEventListener() {} };
globalThis.matchMedia = () => ({ matches: false, addEventListener() {} });
Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: { getItem: (key) => saved.get(key), setItem: (key, value) => saved.set(key, value) },
});
await import('../src/scripts/desktop-ui.ts');
assert.equal(stage.dataset.style, 'night');
assert.equal(button.attributes.get('aria-pressed'), 'true');
assert.equal(root.dataset.theme, 'dark');
click();
assert.equal(root.dataset.theme, 'light');
assert.equal(stage.dataset.style, 'day');
assert.equal(saved.get('carrot-theme'), 'light');
assert.equal(button.attributes.get('aria-pressed'), 'false');
click();
assert.equal(root.dataset.theme, 'dark');
assert.equal(stage.dataset.style, 'night');
assert.equal(saved.get('carrot-theme'), 'dark');
assert.equal(button.attributes.get('aria-pressed'), 'true');
console.log(`Radish: ${captures.length} real PNG screenshots, 3 routes, and shared day/night control verified`);
