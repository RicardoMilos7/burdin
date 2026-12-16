#!/usr/bin/env python3
"""Portable SIMD conformance, oracle, official pin, examples, ABI, and vector-code checks (#1343)."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SUFFIX = '.exe' if os.name == 'nt' else ''
CARROT = os.environ.get('CARROT')
if not CARROT:
    CARROT = next((str(p) for profile in ('ci', 'debug', 'release')
                   if (p := ROOT / 'target' / profile / ('carrot' + SUFFIX)).is_file()), 'carrot')
ENV = {**os.environ, 'CARROT_PACKAGES': str(ROOT / 'packages')}


def run(args, *, expect=0, env=None, cwd=ROOT, stdin=None):
    result = subprocess.run([str(x) for x in args], cwd=cwd, env=env or ENV, input=stdin,
                            capture_output=True, text=True, timeout=600)
    output = result.stdout + result.stderr
    if result.returncode != expect:
        raise AssertionError(f"{' '.join(map(str, args))}\nexit {result.returncode}, expected {expect}\n{output}")
    return output


def carrot(*args, **kwargs):
    return run([CARROT, *args], **kwargs)


def check():
    run([sys.executable, ROOT/'tests/simd/generate.py', '--check', '--carrot', CARROT])
    tests = sum(len(re.findall(r'^test "', p.read_text(encoding='utf-8'), re.M))
                for p in (ROOT/'tests/simd/src').glob('*.ct'))
    for mode in [[], ['--release'], ['--interpret'], ['--interpret', '--release']]:
        output = carrot('test', ROOT/'tests/simd', *mode)
        assert f'test result: {tests} passed, 0 failed' in output, output
        assert 'skipped' not in output.lower(), output
        print(f"SIMD {mode or ['debug']}: {tests} passed")
    carrot('fmt', '--check', ROOT/'packages/simd', ROOT/'tests/simd', ROOT/'benches/simd')
    lint = carrot('lint', ROOT/'packages/simd')
    assert 'lint: no warnings' in lint, lint
    carrot('test', ROOT/'benches/simd')
    carrot('bench', ROOT/'benches/simd', '--list')
    carrot('test', ROOT/'packages/simd', '--doc')
    examples = sorted((ROOT/'packages/simd/examples').glob('*.ct'))
    assert len(examples) == 10
    for source in examples:
        text = source.read_text(encoding='utf-8')
        assert text.startswith('// Scalar version'), source
        # Check that the scalar alternative itself compiles, as well as running the SIMD program.
        header = text.split('\n\n', 1)[0].splitlines()[1:]
        scalar = '\n'.join(line.removeprefix('// ') for line in header) + '\nfn main() {}\n'
        with tempfile.TemporaryDirectory(prefix='carrot-simd-scalar-') as name:
            path = Path(name)/'scalar.ct'
            path.write_text(scalar, encoding='utf-8')
            carrot('check', path)
        carrot('run', source)
    print('10 scalar alternatives compile; 10 SIMD example programs run')
    with tempfile.TemporaryDirectory(prefix='carrot-simd-check-') as name:
        temp = Path(name)
        package = temp/'implicit'
        (package/'src').mkdir(parents=True)
        (package/'carrot.toml').write_text('[package]\nname = "implicit_simd"\nedition = "2027"\n', encoding='utf-8')
        (package/'src/main.ct').write_text('use simd\nfn main() { assert_eq(simd.i32x4.splat(2).reduce_sum(), 8) }\n', encoding='utf-8')
        carrot('run', package)
        lock_path = package/'carrot.lock'
        lock = lock_path.read_text(encoding='utf-8')
        assert 'name = "simd"' in lock and 'source = "official"' in lock
        assert re.search(r'checksum = "sha256:[0-9a-f]{64}"', lock)
        carrot('check', package, '--locked')
        lock_path.write_text(re.sub(r'sha256:[0-9a-f]{64}', 'sha256:'+'0'*64, lock), encoding='utf-8')
        assert 'checksum' in carrot('check', package, '--locked', expect=1).lower()
        # The boundary rejects malformed direct calls too, without crashing any compiler phase.
        invalid = [
            '__simd_add([1, 2, 3], [1, 2, 3])', '__simd_add([0; 0], [0; 0])',
            '__simd_add([0; 128], [0; 128])', '__simd_add([true; 4], [false; 4])',
            '__simd_add([1 as i128; 4], [2 as i128; 4])', '__simd_sqrt([1; 4])',
            '__simd_add([1; 4], [1; 8])', '__simd_select([true; 2], [1; 4], [2; 4])',
            '__simd_cast([1; 4])', '__simd_add([1; 4])', '__simd_add(1, 2)',
        ]
        for i, expr in enumerate(invalid):
            path = temp/f'invalid{i}.ct'
            path.write_text(f'fn main() {{ let _bad = {expr} }}\n', encoding='utf-8')
            output = carrot('check', path, expect=1)
            assert re.search(r'E000[34]', output), output
        for i, expr in enumerate([
            'Simd<i32, 0>.splat(1)', 'Simd<i32, 3>.splat(1)', 'Simd<i32, 128>.splat(1)',
            'Simd<bool, 4>.splat(true)', 'Simd<i128, 4>.splat(1)', 'Simd<usize, 4>.splat(1)',
            'Mask<i32, 3>.default()', 'simd.i32x4.splat(1) + simd.i32x8.splat(1)',
        ]):
            path = temp/f'public_invalid{i}.ct'
            path.write_text('use simd\nuse simd.{Simd, Mask}\n'+f'fn main() {{ let _bad = {expr} }}\n', encoding='utf-8')
            assert 'E0003' in carrot('check', path, expect=1)
        # Expected panics must be genuine and must satisfy the message constraint, in both modes.
        for body, attr in [('let _x = 1', '#[should_panic]'),
                           ('panic("wrong")', '#[should_panic("wanted")]'),
                           ('assert(false)?', '#[should_panic]')]:
            path = temp/'panic_negative.ct'
            path.write_text(f'{attr}\ntest "negative expectation" {{ {body} }}\n', encoding='utf-8')
            for mode in [[], ['--interpret']]:
                output = carrot('test', path, *mode, expect=1)
                assert '0 passed, 1 failed' in output, output
        # A harmless compiler-driver stub lets the ordinary build pipeline emit cross-target artifacts
        # without requiring six C sysroots. Executable links are exercised by the native fixture runs.
        stub_source = temp/'link_stub.ct'
        stub_source.write_text('fn main() {}\n', encoding='utf-8')
        stub = temp/('clang-simd-stub'+SUFFIX)
        carrot('build', stub_source, '-o', stub)
        cross_env = {**ENV, 'CARROT_CC': str(stub)}
        for arch in ['x86_64', 'aarch64']:
            for system in ['unknown-linux-gnu', 'apple-darwin', 'pc-windows-msvc']:
                triple = f'{arch}-{system}'
                dest = temp/f'codegen-{triple}'
                carrot('build', ROOT/'tests/simd/codegen', '--target', triple,
                       '--release', '--emit', 'llvm-ir,asm,obj', '-o', dest, env=cross_env)
                ir = Path(str(dest)+'.ll').read_text(encoding='utf-8')
                asm = Path(str(dest)+'.s').read_text(encoding='utf-8')
                for pattern in [r'mul <4 x i32>', r'icmp slt <4 x i32>', r'select <4 x i1>',
                                r'llvm.vector.reduce.add.v4i32', r'llvm.sqrt.v4f32',
                                r'llvm.fma.v4f32', r'<64 x i8>', r'llvm.uadd.sat.v64i8', r'shufflevector']:
                    assert re.search(pattern, ir), (triple, pattern)
                pattern = r'\b(?:pmuludq|pmulld|paddusb|sqrtps)\b' if arch == 'x86_64' else r'\b(?:mul|fsqrt|uqadd)(?:\.[0-9a-z]+)?\s+v\d+(?:\.|,)'
                assert re.search(pattern, asm), (triple, 'missing vector machine instructions')
                print(f'{triple}: vector IR, reductions, math, shuffles, and vector instructions')
        api = temp/'api.json'
        carrot('doc', ROOT/'packages/simd', '--output-format', 'json', '--deny-warnings', '-o', api)
        surface = json.loads(api.read_text(encoding='utf-8'))
        for module in surface['modules']:
            for item in module['items']:
                if item.get('private'):
                    continue
                assert '```' in (item.get('docs') or ''), item['name']
                for method in item.get('methods', []):
                    if not method.get('private') and method.get('span'):
                        assert '```' in (method.get('docs') or ''), method['name']
    print('SIMD oracle, four execution modes, masks, panics, shape validation, ABI, official pin, examples, and six targets passed')


if __name__ == '__main__':
    check()
