import {readFile} from 'node:fs/promises';
import {spawnSync} from 'node:child_process';
import assert from 'node:assert/strict';
const wasm = await WebAssembly.compile(await readFile(process.argv[2]));
assert.deepEqual(WebAssembly.Module.imports(wasm), []);
const { memory, carrot_alloc, carrot_free, arithmetic, tofloat, fromfloat } = (await WebAssembly.instantiate(wasm)).exports;
const out = carrot_alloc(32);
const view = new DataView(memory.buffer);
const bits = new DataView(new ArrayBuffer(8));
const read = () => view.getBigUint64(out,true) | (view.getBigUint64(out+8,true) << 64n);
const u64 = (a) => BigInt.asUintN(64,a);
const u128 = (a) => BigInt.asUintN(128,a);
const i128 = (a) => BigInt.asIntN(128,a);
const MAX_I = (1n<<127n)-1n, MIN_I = -(1n<<127n);
let seed=0x5baed5be;
function r32() { seed=(Math.imul(seed,1664525)+1013904223)>>>0;return BigInt(seed); }
function r64() {return (r32()<<32n)|r32();}
function r128() {return (r64()<<64n)|r64();}
const cases=[0n,1n,MAX_I,MIN_I,-1n,2n,-2n,0xffffffffn,0x1ffffffffn, (1n<<128n)-1n,
 (1n<<128n)-(1n<<103n), (1n<<128n)-(1n<<103n)-1n];
for(let i=0;i<10000;i++)cases.push(r128());
const input=cases.map(x=>u64(x).toString(16)+' '+u64(x>>64n).toString(16)).join('\n');
const oracle=spawnSync(process.argv[3],[],{input,encoding:'utf8'});
assert.equal(oracle.status,0,oracle.stderr);
const native=oracle.stdout.trim().split('\n');
assert.equal(native.length,cases.length);
for(let k=0;k<cases.length;k++){
  const a=cases[k], b=cases[(k+3)%cases.length], sh=(k*41)%128;
  const ps=i128(a)*i128(b);
  const known=[u128(a<<BigInt(sh)),u128(a)>>BigInt(sh),u128(i128(a)>>BigInt(sh)),u128(a*b),u128(ps)];
  for(let op=0;op<known.length;op++){
    arithmetic(op,u64(a),u64(a>>64n),u64(b),u64(b>>64n),sh,out);
    assert.equal(read(), known[op],`arithmetic ${op} case ${k}`);
    if(op===4)assert.equal(view.getInt32(out+16,true),(ps>MAX_I||ps<MIN_I)?1:0,`checked mul case ${k}`);
  }
  const exact=native[k].split(' ').map(x=>BigInt('0x'+x));
  for(let op=0;op<4;op++){
    const f=tofloat(op,u64(a),u64(a>>64n));
    let raw;
    if(op<2){bits.setFloat64(0,f);raw=bits.getBigUint64(0);}else{bits.setFloat32(0,f);raw=BigInt(bits.getUint32(0));}
    assert.equal(raw,exact[op],`native floating conversion ${op} case ${k}`);
    if(!Number.isFinite(f)||f>=2**(op%2===0?128:127))continue;
    fromfloat(op,f,out);
    assert.equal(read(),u128(BigInt(Math.trunc(f))),`integer conversion ${op} case ${k}`);
  }
}
carrot_free(out);
console.log(`${cases.length} boundary/random i128 cases passed, including shifts, wrapping/checked multiplication and exact native float conversion`);
