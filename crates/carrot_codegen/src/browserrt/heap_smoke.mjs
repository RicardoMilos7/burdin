import {readFile} from 'node:fs/promises';
import assert from 'node:assert/strict';
const wasm = await WebAssembly.compile(await readFile(process.argv[2]));
assert.deepEqual(WebAssembly.Module.imports(wasm), []);
const { memory, carrot_alloc: alloc, carrot_free: free, realloc, memcpy, memmove, memset } = (await WebAssembly.instantiate(wasm)).exports;
const view = (p, n) => new Uint8Array(memory.buffer, p, n);
const p = alloc(240); const q = alloc(80000); const r = alloc(300);
assert(p > 0 && q > 0 && r > 0);
for (const x of [p, q, r]) assert.equal(x % 16, 0);
view(p, 240).fill(91); view(q, 80000).fill(12);
const q2 = realloc(q, 130000);
assert(q2 && view(q2,80000).every(x=>x===12));
assert(view(p,240).every(x=>x===91));
assert.equal(realloc(q2, 0x7ffffff0), 0);
assert(view(q2,80000).every(x=>x===12));
free(p); free(r); free(q2);
assert.equal(alloc(190000), p);
free(p);
const s = alloc(32); view(s, 32).set([...Array(32).keys()]);
assert.equal(memmove(s + 2, s, 14), s + 2);
assert.deepEqual([...view(s,16)], [0,1,...Array(14).keys()]);
assert.equal(memmove(s, s + 2, 14), s);
assert.deepEqual([...view(s,14)], [...Array(14).keys()]);
assert.equal(memcpy(s + 17, s + 1, 13), s + 17);
assert.deepEqual([...view(s+17,13)], [...Array(13).keys()].map(x=>x+1));
assert.equal(memset(s + 1, 0x1af, 13), s + 1);
assert(view(s+1, 13).every(x=>x===0xaf));
assert.equal(view(s, 1)[0], 0);
assert.equal(view(s+14, 1)[0], 12);
assert.equal(memcpy(0, 0, 0), 0);
assert.equal(memmove(0, 0, 0), 0);
assert.equal(memset(0, 0, 0), 0);
free(s);
let seed=12345678, active=[];
function rand(m) {seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed%m;}
for(let k=0;k<20000;k++){
  if(active.length && rand(3)===0) {
    const i=rand(active.length);
    const [ptr,size,tag]=active[i];
    assert(view(ptr,size).every(x=>x===tag));
    free(ptr); active.splice(i,1);
  } else if(active.length && rand(3)===0) {
    const i=rand(active.length);
    const [ptr,size,tag]=active[i];
    const n=1+rand(9000), p=realloc(ptr,n);
    if(p){assert(view(p,Math.min(n,size)).every(x=>x===tag)); view(p,n).fill(tag); active[i]=[p,n,tag];}
    else assert(view(ptr,size).every(x=>x===tag));
  } else {
    const n=1+rand(9000), ptr=alloc(n), tag=rand(255);
    if(ptr){view(ptr,n).fill(tag);active.push([ptr,n,tag]);}
  }
}
for(const [ptr,n,tag] of active){ assert(view(ptr,n).every(x=>x===tag));free(ptr); }
assert.equal(alloc(10000000),p);
console.log('browser heap: growth, overlap, reuse, 20,000 deterministic realloc cycles, and failed-growth preservation passed');
