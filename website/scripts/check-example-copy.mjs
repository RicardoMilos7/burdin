// Exercise the production handler without writing to the host clipboard.
import assert from 'node:assert/strict';
import { mock } from 'node:test';
import { installExampleCopy } from '../src/scripts/example-copy.ts';

const original = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
const code = { textContent: 'fn main() { println("🥕"); }\n' };
const status = { textContent: '' };
let focused, selected, click, write;
const pre = {
    querySelector: (q) => q === 'code' ? code : null,
    focus: () => { focused = pre; },
};
const copy = { textContent: 'Copy', addEventListener(event, fn) { assert.equal(event, 'click'); click = fn; } };
const document = {
    createRange: () => ({ selectNodeContents(node) { this.node = node; } }),
    getSelection: () => ({ removeAllRanges() { selected = null; }, addRange(range) { selected = range.node; } }),
};
const panel = {
    ownerDocument: document, hidden: false,
    querySelector: (q) => ({ '[data-example-copy]': copy, '[data-copy-status]': status, pre })[q],
};
const clear = installExampleCopy(panel);
mock.timers.enable({ apis: ['setTimeout'] });
try {
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: (s) => write(s) } });
    write = async (text) => assert.equal(text, code.textContent);
    await click();
    assert.equal(copy.textContent, 'Copied');
    assert.match(status.textContent, /copied to clipboard/);
    assert.equal(focused, undefined);
    mock.timers.tick(1400);
    assert.equal(copy.textContent, 'Copy');

    write = () => Promise.reject(new Error('denied'));
    await click();
    assert.match(status.textContent, /Code selected.*Ctrl\+C or Command\+C/);
    assert.equal(focused, pre);
    assert.equal(selected, code);
    assert.equal(copy.textContent, 'Copy manually');
    mock.timers.tick(1400);
    assert.equal(copy.textContent, 'Copy');

    // A delayed rejection must not move focus after retry or close.
    let reject;
    write = () => new Promise((_, no) => { reject = no; });
    const slow = click();
    write = async () => {};
    await click();
    focused = null;
    reject(new Error('old result'));
    await slow;
    assert.equal(focused, null);
    assert.equal(copy.textContent, 'Copied');
    assert.equal(status.textContent, 'Code copied to clipboard.');
    write = () => new Promise((_, no) => { reject = no; });
    const closing = click();
    clear();
    reject(new Error('panel was closed then reopened'));
    await closing;
    assert.equal(focused, null);
    assert.equal(copy.textContent, 'Copy');
    assert.equal(status.textContent, '');

    // Insecure contexts may have no Clipboard API at all.
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: undefined });
    await click();
    assert.equal(focused, pre);
    assert.equal(selected, code);
    assert.match(status.textContent, /Clipboard unavailable.*Code selected/);
    mock.timers.tick(1400);
    assert.equal(copy.textContent, 'Copy');

    // A missing Selection object still leaves a keyboard-focusable source area.
    document.getSelection = () => null;
    await click();
    assert.equal(focused, pre);
    assert.match(status.textContent, /Select the code and use your usual copy command/);
    mock.timers.tick(1400);
    assert.equal(copy.textContent, 'Copy');
    clear();
    assert.equal(installExampleCopy({ querySelector: () => null }), undefined);
} finally {
    mock.timers.reset();
    if (original) Object.defineProperty(navigator, 'clipboard', original);
    else delete navigator.clipboard;
}
console.log('Radish example copy: success, manual copy, retry and close verified');
