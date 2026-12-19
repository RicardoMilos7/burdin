// Keep release coverage tied to the exact checks, not to the existence of source code.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
const status = read('../src/content/docs/radish/docs/status.md');
const built = read('../dist/radish/docs/status/index.html');
const ci = read('../../.github/workflows/ci.yml');
const native = read('../../tests/check_radish_native.sh');
const mock = read('../../tests/check_radish_native_access.py');
const examples = read('../../tests/check_radish_examples.py');
const checks = [
    ['Check the headless UI package', 'target/ci/carrot test packages/radish', 3],
    ['Build and smoke-test the Radish examples', 'python tests/check_radish_examples.py', 3],
    ['Check Linux GPU oracle and native Radish surface', 'bash tests/check_radish_native.sh', 1],
    ['Check Unicode segmentation vectors', 'target/ci/carrot run tests/s3_unicode/vectors', 3],
    ['Check Unicode bidirectional vectors', 'target/ci/carrot run tests/s3_unicode/bidi', 3],
    ['Check Unicode collation vectors', 'target/ci/carrot run tests/s3_unicode/collation', 3],
    ['Check font fixtures', 'target/ci/carrot run tests/s3_fonts/vectors', 1],
];
const steps = ci.split(/^\s*- name: /m).slice(1);
function runsCommand(step, command) {
    const lines = step.split('\n');
    const index = lines.findIndex((line) => /^\s*run:/.test(line));
    if (index < 0) return false;
    const [, indent, body] = /^(\s*)run:[ \t]*(.*)$/.exec(lines[index]);
    if (body.trim() === command) return true;
    if (!/^[|>][-+]?$/.test(body.trim())) return false;
    for (const line of lines.slice(index + 1)) {
        if (!line.trim()) continue;
        if (line.search(/\S/) <= indent.length) break;
        if (line.trim() === command) return true;
    }
    return false;
}
assert.ok(runsCommand('example\n  run: |\n    python test.py', 'python test.py'));
assert.ok(!runsCommand('example\n  run: |\n    echo setup\n  env:\n    python test.py', 'python test.py'));

for (const [label, command, minimum] of checks) {
    assert.ok(status.includes(`**${label}**`), `status omits named CI step: ${label}`);
    const matching = steps.filter((step) => step.startsWith(label + '\n') && runsCommand(step, command));
    assert.ok(matching.length >= minimum, `status coverage no longer matches CI: ${label} (${matching.length}/${minimum})`);
}
assert.match(ci, /CARROT_FONTS_REQUIRE_NATIVE:\s*'1'/);
assert.match(native, /check_gpu(?:_backends)?\.py[^\n]*--require-software[^\n]*--require-backend Vulkan/);
assert.doesNotMatch(native, /--require-backend GL/);
assert.match(native, /CARROT_FONTS_REQUIRE_COLOR=1[^\n]*CARROT_UI_TEST_BACKEND=vulkan/);
assert.match(native, /cc [^\n]*packages\/radish\/tests\/desktop_keys\.c/);
assert.match(native, /CARROT_WINDOW_BACKEND=headless \\\n\s*CARROT_UI_TEST_DESKTOP=1/);
assert.match(native, /CARROT_WINDOW_BACKEND=x11 RADISH_STARTUP_GPU=1 xvfb-run/);
assert.match(native, /Expected a direct Radish GPU surface/);
assert.match(examples, /run\("run", package, capture=True\)/);
assert.match(examples, /run\("build", source,/);
assert.match(mock, /CARROT_TEST_ACCESSKIT_PROVIDER/);
assert.match(status, /opt-in\*\*, not enabled in CI/);
assert.match(status, /GL is not required/);
assert.match(built, /id="what-is-checked-today"/);
assert.match(built, /id="run-the-optional-native-checks"/);
console.log(`Radish status: ${checks.length} documented CI surfaces mapped to real steps; desktop and provider checks stay opt-in`);
