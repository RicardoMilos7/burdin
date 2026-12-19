// Run with npm run test:grammar after npm install. The extension runtime does not load these test dependencies.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const textmate = require('vscode-textmate');
const oniguruma = require('vscode-oniguruma');

(async () => {
  const wasm = fs.readFileSync(require.resolve('vscode-oniguruma/release/onig.wasm'));
  await oniguruma.loadWASM(wasm.buffer.slice(wasm.byteOffset, wasm.byteOffset + wasm.byteLength));
  const grammarPath = path.join(__dirname, '../syntaxes/carrot.tmLanguage.json');
  const registry = new textmate.Registry({
    onigLib: Promise.resolve({
      createOnigScanner: patterns => new oniguruma.OnigScanner(patterns),
      createOnigString: text => new oniguruma.OnigString(text),
    }),
    loadGrammar: async () => textmate.parseRawGrammar(fs.readFileSync(grammarPath, 'utf8'), grammarPath),
  });
  const grammar = await registry.loadGrammar('source.carrot');
  const cases = [
    ['c { fn abs(x: i32): i32 }', 0, true],
    ['priv c { fn abs(x: i32): i32 }', 5, true],
    ['c fn add_one(x: i32): i32 { x + 1 }', 0, true],
    ['priv c blocking fn read(): i32', 5, true],
    ['type Callback = c fn(i32): i32', 16, true],
    ['let callback = value as c fn(i32): i32', 24, true],
    ['let c = 1', 4, false],
    ['fn ordinary(c: i32) {}', 12, false],
    ['struct c {}', 7, false],
    ['fn c() {}', 3, false],
    ['thing.c', 6, false],
    ['c(1)', 0, false],
    ['// c fn is contextual', 3, false],
    ['let text = "c fn is text"', 12, false],
  ];
  for (const [line, column, expected] of cases) {
    const { tokens } = grammar.tokenizeLine(line, textmate.INITIAL);
    const token = tokens.find(token => token.startIndex <= column && column < token.endIndex);
    assert(token, `missing token: ${line}`);
    assert.equal(token.scopes.some(scope => scope.startsWith('keyword.')), expected,
      `${JSON.stringify(line)} at ${column}: ${token.scopes.join(' ')}`);
  }
  console.log(`C interop TextMate highlighting: ${cases.length} assertions passed`);
  registry.dispose();
})().catch(error => { console.error(error); process.exitCode = 1; });
