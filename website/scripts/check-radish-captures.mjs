// A valid gallery anchor is not enough: it must actually display the promised capture.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';

const root = new URL('../', import.meta.url);
const dist = new URL('dist/', root);
const pages = new Map();
function collect(directory, prefix = 'radish/') {
    for (const entry of readdirSync(directory, { withFileTypes: true })) {
        const path = new URL(entry.name + (entry.isDirectory() ? '/' : ''), directory);
        if (entry.isDirectory()) collect(path, prefix + entry.name + '/');
        else if (entry.name.endsWith('.html')) pages.set(prefix + entry.name, readFileSync(path, 'utf8'));
    }
}
collect(new URL('radish/', dist));
const images = (html, path = 'radish/index.html') => [...html.matchAll(/<img\b[^>]*>/g)].map(([tag]) => ({
    src: new URL(/\bsrc="([^"]*)"/.exec(tag)?.[1] ?? '', 'https://radish.test/' + path).pathname,
    alt: /\balt="([^"]*)"/.exec(tag)?.[1],
}));
const allImages = [...pages].flatMap(([path, html]) => images(html, path));
// Guide-only captures keep the exact viewport from their runnable examples.
const guideCaptures = new Map([
    ['configured-window.png', { path: 'radish/docs/desktop/index.html', width: 840, height: 500 }],
    ['virtual-gallery.png', { path: 'radish/docs/data/index.html', width: 520, height: 360 }],
    ['raster-pdf-preview.png', { path: 'radish/docs/rendering/index.html', width: 510, height: 660 }],
]);
const captures = readdirSync(new URL('public/radish/', root)).filter((name) => name.endsWith('.png'));
for (const name of captures) {
    const displayed = allImages.filter(({ src }) => src?.endsWith('/radish/' + name));
    assert.ok(displayed.length, `orphaned Radish capture is never displayed: ${name}`);
    assert.ok(displayed.every(({ alt }) => alt?.trim()), `capture needs descriptive alt text: ${name}`);
    const bytes = readFileSync(new URL('dist/radish/' + name, root));
    assert.equal(bytes.subarray(0, 8).toString('hex'), '89504e470d0a1a0a', name);
    const guide = guideCaptures.get(name);
    if (guide) {
        const html = pages.get(guide.path);
        assert.ok(html, `missing capture guide: ${guide.path}`);
        assert.ok(images(html, guide.path).some(({ src, alt }) =>
            src?.endsWith('/radish/' + name) && alt?.trim()), `${guide.path} must display ${name}`);
    }
    assert.equal(bytes.readUInt32BE(16), guide?.width ?? 900, name);
    assert.equal(bytes.readUInt32BE(20), guide?.height ?? 532, name);
}

// Register the image each guide promises. Unknown gallery links must be registered too,
// so adding a generic but semantically wrong anchor cannot silently pass check:links.
const promises = new Map([
    ['radish/docs/index.html', [
        ['radish/#capture-dual-search', 'dual-search.png'],
    ]],
    ['radish/docs/data/index.html', [
        ['radish/#dui-screens-title', 'combo-popup.png'],
        ['radish/#capture-find-commands', 'find-commands.png'],
        ['radish/#capture-reorder', 'reorder.png'],
    ]],
    ['radish/docs/styling/index.html', [
        ['radish/#capture-inspector', 'inspector.png'],
        ['radish/examples/#undo-notices', 'undo-notice.png'],
        ['radish/#capture-find-commands', 'find-commands.png'],
        ['radish/examples/#layout-and-styling', 'filters.png'],
    ]],
    ['radish/docs/forms/index.html', [
        ['radish/#dui-screens-title', 'delivery-date.png'],
    ]],
    ['radish/docs/desktop/index.html', [
        ['radish/#dui-screens-title', 'unsaved-note.png'],
    ]],
    ['radish/docs/full-stack/index.html', [
        ['radish/#dui-screens-title', 'harvest-sync.png'],
    ]],
    ['radish/docs/testing/index.html', [
        ['radish/#dui-screens-title', 'navigation.png'],
    ]],
]);
const escape = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
function region(html, anchor) {
    const match = new RegExp(`<(?<tag>figure|article|section)\\b[^>]*\\bid="${escape(anchor)}"[^>]*>[\\s\\S]*?<\\/\\k<tag>>`).exec(html);
    assert.ok(match, `capture link needs a displayed gallery entry: #${anchor}`);
    return match[0];
}
function checkPromise(target, href, image) {
    const anchor = href.split('#')[1];
    assert.ok(images(region(target, anchor)).some(({ src, alt }) => src?.endsWith('/radish/' + image) && alt?.trim()), `${href} does not display ${image}`);
}
const fixture = '<figure id="capture-test"><img src="/base/radish/test.png" alt="A test capture"></figure>';
checkPromise(fixture, 'radish/#capture-test', 'test.png');
assert.throws(() => checkPromise(fixture, 'radish/#capture-test', 'another.png'));
assert.throws(() => checkPromise(fixture, 'radish/#missing', 'test.png'));

let links = 0;
for (const [path, html] of pages) {
    if (!path.startsWith('radish/docs/')) continue;
    const expected = promises.get(path) ?? [];
    const galleryLinks = [...html.matchAll(/<a\b[^>]*\bhref="([^"]*)"/g)]
        .map(([, href]) => {
            const url = new URL(href, 'https://radish.test/' + path);
            return url.pathname + url.hash;
        })
        .filter((href) => /\/radish\/(?:examples\/)?#(?:capture-|dui-screens-title|undo-notices|layout-and-styling)/.test(href));
    assert.equal(galleryLinks.length, expected.length, `${path}: register every guide capture link`);
    for (const [suffix, image] of expected) {
        const href = galleryLinks.find((link) => link.endsWith('/' + suffix));
        assert.ok(href, `${path}: missing promised capture link ${suffix}`);
        const target = suffix.split('#')[0] + 'index.html';
        assert.ok(pages.has(target), `missing target page ${target}`);
        checkPromise(pages.get(target), href, image);
        links += 1;
    }
}
console.log(`Radish captures: all ${captures.length} PNGs displayed with alt text; ${links} guide links display the promised image`);
