// Keep source selection and execution policy shared with the regression tests.
export function documentationSource(source, { info = '', radish = false } = {}) {
    const flags = info.trim().split(/\s+/);
    if (flags.includes('fragment')) return undefined;
    const hasMain = /\bfn\s+main\s*\(/.test(source);
    const hasTests = /^\s*test\s+"/m.test(source);
    return {
        source: hasMain ? source : `${source}\nfn main() {}\n`,
        command: flags.includes('no-run') ? 'check' : hasTests ? 'test' : radish ? 'run' : 'check',
    };
}

export function embeddedSources(examples, counterSource) {
    const ids = new Set();
    const sources = examples.map(({ id, source, sourceFile }) => {
        if (!id || ids.has(id)) throw new Error(`Missing or duplicate example ID: ${id}`);
        ids.add(id);
        if (!source?.trim()) throw new Error(`Missing source for Radish example: ${id}`);
        // These programs open a native window, so compile but never launch them here.
        return { name: sourceFile ?? `src/components/radish/examples.ts#${id}`, source, command: 'check' };
    });
    if (!counterSource.trim()) throw new Error('Missing Architecture source');
    sources.push({ name: 'src/pages/radish/architecture.astro#counterSource', source: counterSource, command: 'run' });
    return sources;
}
