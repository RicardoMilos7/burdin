// Built-output regressions for the shared Radish shell, run by check:links.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';

const dist = new URL('../dist/radish/', import.meta.url);
const source = new URL('../src/styles/desktop-ui.css', import.meta.url);

function checkLandmarks(html, where) {
    // These known shell elements must remain outside the one main landmark.
    const main = [...html.matchAll(/<main\b[^>]*>/g)];
    const end = [...html.matchAll(/<\/main\s*>/g)];
    const header = [...html.matchAll(/<header\b[^>]*class="radish-top"[^>]*>/g)];
    const footer = [...html.matchAll(/<footer\b[^>]*class="radish-footer"[^>]*>/g)];
    assert.equal(main.length, 1, `${where}: one main landmark`);
    assert.equal(end.length, 1, `${where}: one main closing tag`);
    assert.equal(header.length, 1, `${where}: one banner`);
    assert.equal(footer.length, 1, `${where}: one contentinfo`);
    assert.match(main[0][0], /\bid="main"/, `${where}: skip target`);
    assert.match(main[0][0], /\btabindex="-1"/, `${where}: native fragment focus target`);
    assert.ok(header[0].index < main[0].index, `${where}: banner outside main`);
    assert.ok(footer[0].index > end[0].index, `${where}: contentinfo outside main`);
    if (where !== 'fixture' && where !== 'broken fixture') {
        assert.equal([...html.slice(main[0].index, end[0].index).matchAll(/<h1\b/g)].length, 1, `${where}: one page heading in main`);
    }
    assert.match(html.slice(0, header[0].index), /<a\b[^>]*class="skip"[^>]*href="#main"[^>]*>Skip to content<\/a>/, `${where}: skip link before navigation`);
    assert.equal([...html.matchAll(/\bid="main"/g)].length, 1, `${where}: unique skip target`);
}

// Keep the checker itself sensitive to the original failures.
const fixture = '<a class="skip" href="#main">Skip to content</a><header class="radish-top"></header><main id="main" tabindex="-1">content</main><footer class="radish-footer"></footer>';
checkLandmarks(fixture, 'fixture');
for (const broken of [
    fixture.replace('<header class="radish-top"></header>', '').replace('content', '<header class="radish-top"></header>content'),
    fixture.replace('<footer class="radish-footer"></footer>', '').replace('content', 'content<footer class="radish-footer"></footer>'),
    fixture.replace(' tabindex="-1"', ''),
    fixture.replace('href="#main"', 'href="#missing"'),
]) assert.throws(() => checkLandmarks(broken, 'broken fixture'));

let pages = 0;
function checkPages(directory) {
    for (const entry of readdirSync(directory, { withFileTypes: true })) {
        const path = new URL(entry.name + (entry.isDirectory() ? '/' : ''), directory);
        if (entry.isDirectory()) checkPages(path);
        else if (entry.name.endsWith('.html')) {
            checkLandmarks(readFileSync(path, 'utf8'), path.pathname);
            pages += 1;
        }
    }
}
checkPages(dist);
assert.ok(pages >= 4, 'Radish overview, examples, architecture and handbook must be built');

// Compare the explicit stacking rules; browser focus/activation is checked separately.
const css = readFileSync(source, 'utf8');
const rule = (selector) => css.slice(css.indexOf(selector + ' {')).split('}')[0];
const layer = (selector) => Number(/z-index:\s*(\d+)/.exec(rule(selector))?.[1]);
assert.ok(layer('.radish-site .skip') > layer('.radish-site .radish-top'), 'skip link must paint above the sticky header');
assert.match(rule('.radish-site .skip'), /background:\s*var\(--ui-paper\)/);
assert.match(rule('.radish-site .skip'), /color:\s*var\(--ui-ink\)/);
assert.match(rule('.radish-site .skip:focus-visible'), /outline:\s*3px solid var\(--ui-accent\)/);
console.log(`Radish accessibility: ${pages} routes with banner/main/contentinfo, focusable skip target and visible skip-link styling`);
