import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { examples } from '../src/components/radish/examples.ts';

const repo = new URL('../../', import.meta.url);
const html = readFileSync(new URL('../dist/radish/examples/index.html', import.meta.url), 'utf8');
const read = (file) => readFileSync(new URL(file, repo), 'utf8').replace(/\r\n/g, '\n');
const decode = (highlighted) => highlighted
    .replace(/<\/?span(?: class="tok-[^"]+")?>/g, '')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&amp;/g, '&');

const cards = new Map([...html.matchAll(/<article\b[^>]*\bid="([^"]+)"[^>]*\bdata-example-card[^>]*>([\s\S]*?)<\/article>/g)]
    .map(([card, id]) => [id, card]));
assert.equal(cards.size, examples.length);
for (const example of examples) {
    const card = cards.get(example.id);
    assert.ok(card, `missing example card: ${example.id}`);
    const source = read(example.sourceFile);
    assert.equal(example.source, source, example.sourceFile);
    const code = /<code\b[^>]*class="rdx-source"[^>]*>([\s\S]*?)<\/code>/.exec(card)?.[1];
    assert.notEqual(code, undefined, `missing displayed source: ${example.id}`);
    assert.equal(decode(code), source, `displayed source drift: ${example.id}`);
    assert.ok(card.includes(`data-example-source="${example.sourceFile}"`), example.id);
    assert.ok(card.includes(`data-example-capture="${example.captureFile}"`), example.id);
    assert.ok(read(example.captureFile).trim(), example.captureFile);
    for (const filename of [example.image, example.imageNight].filter(Boolean)) {
        const bytes = readFileSync(new URL(`website/public/radish/${filename}`, repo));
        assert.equal(bytes.subarray(0, 8).toString('hex'), '89504e470d0a1a0a', filename);
        assert.ok(card.includes(`/radish/${filename}`), filename);
    }
    const companion = example.captureFile !== example.sourceFile;
    assert.equal(card.includes('Companion code'), companion, example.id);
    assert.equal(card.includes('Screenshot from a separate capture program.'), companion, example.id);
}
console.log(`Radish examples: ${examples.length} displayed files match the repository; capture and companion labels checked`);
