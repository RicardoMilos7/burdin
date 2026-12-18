// Keep release coverage tied to the exact checks, not to the existence of source code.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
const status = read('../src/content/docs/radish/docs/status.md');
const built = read('../dist/radish/docs/status/index.html');
const ci = read('../../.github/workflows/ci.yml');
const native = read('../../tests/check_radish_native.sh');
const fixture = read('../../packages/radish/tests/native_host.c');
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
assert.match(native, /-DCARROT_CHECK_SDL_ABI[^\n]*packages\/radish\/tests\/native_host\.c/);
assert.match(native, /SDL_VIDEODRIVER=dummy "\$sdl\/host"/);
assert.match(native, /SDL_VIDEODRIVER=x11 RADISH_STARTUP_GPU=1 xvfb-run/);
assert.match(native, /Expected a direct Radish GPU surface/);
assert.match(examples, /run\("run", package, capture=True\)/);
assert.match(examples, /run\("build", source,/);
assert.match(fixture, /if \(!getenv\("CARROT_TEST_ACCESSKIT"\)\) return;/);
assert.doesNotMatch(ci + native, /\bCARROT_TEST_ACCESSKIT\b/, 'update coverage when CI starts running the pinned AccessKit assertions');
assert.match(mock, /CARROT_TEST_ACCESSKIT_PROVIDER/);
assert.match(status, /opt-in\*\*, not enabled in CI/);
assert.match(status, /GL is not required/);
assert.match(status, /SDL3 is still the default host/);
assert.match(built, /id="what-is-checked-today"/);
assert.match(built, /id="run-the-optional-native-checks"/);
console.log(`Radish status: ${checks.length} documented CI surfaces mapped to real steps; desktop and provider checks stay opt-in`);
