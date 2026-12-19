import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync } from 'node:fs';

const dist = new URL('../dist/', import.meta.url);
const base = (process.env.CARROT_SITE_BASE || '/').replace(/\/?$/, '/');
const site = process.env.CARROT_SITE_URL || 'https://ricardomilos7.github.io';
const pages = readdirSync(new URL('radish/', dist), { recursive: true })
    .filter((name) => name.endsWith('.html'));
assert.ok(pages.length >= 13, 'expected landing, examples, architecture and all Radish docs routes');

const attributes = (tag) => Object.fromEntries([...tag.matchAll(/([\w:-]+)="([^"]*)"/g)].map((m) => [m[1], m[2]]));
for (const path of pages) {
    const html = readFileSync(new URL('radish/' + path.replaceAll('\\', '/'), dist), 'utf8');
    const head = html.slice(0, html.indexOf('</head>'));
    const title = /<title>([^<]+)<\/title>/.exec(head)?.[1];
    assert.ok(title, `missing title: ${path}`);
    const meta = new Map([...head.matchAll(/<meta\b[^>]*>/g)].map(([tag]) => {
        const a = attributes(tag);
        return [a.property || a.name, a.content];
    }));
    const canonical = [...head.matchAll(/<link\b[^>]*>/g)]
        .map(([tag]) => attributes(tag)).find((a) => a.rel === 'canonical')?.href;
    const expected = new URL(base + 'radish/' + path.replaceAll('\\', '/').replace(/index\.html$/, ''), site).href;
    assert.equal(canonical, expected, `canonical route: ${path}`);
    assert.equal(meta.get('og:url'), expected, `Open Graph URL: ${path}`);
    assert.equal(meta.get('og:type'), 'website');
    assert.equal(meta.get('og:site_name'), 'Radish');
    assert.equal(meta.get('og:title'), title);
    assert.equal(meta.get('twitter:title'), title);
    assert.ok(meta.get('description'), `missing description: ${path}`);
    assert.equal(meta.get('og:description'), meta.get('description'));
    assert.equal(meta.get('twitter:description'), meta.get('description'));
    assert.equal(meta.get('twitter:card'), 'summary_large_image');
    assert.equal(meta.get('og:image'), meta.get('twitter:image'));
    const image = new URL(meta.get('og:image'));
    assert.equal(image.origin, new URL(site).origin);
    assert.ok(image.pathname.startsWith(base), `preview image ignores site base: ${path}`);
    const file = new URL(image.pathname.slice(base.length), dist);
    assert.ok(existsSync(file), `missing preview image: ${image.href}`);
    assert.equal(readFileSync(file).subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
    assert.ok(meta.get('og:image:alt'));
    assert.equal(meta.get('og:image:alt'), meta.get('twitter:image:alt'));
}
console.log(`Radish social previews: ${pages.length} route-specific titles, canonical URLs and existing PNGs verified`);
