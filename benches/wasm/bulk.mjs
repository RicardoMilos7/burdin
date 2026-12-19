import {readFile} from 'node:fs/promises';
import assert from 'node:assert/strict';
const n=1024*1024,iters=384,out={};
const mods = await Promise.all(['baseline','bulk'].map(async name=>{
  const mod=await WebAssembly.compile(await readFile(new URL(`${name}.wasm`,import.meta.url)));
  assert.deepEqual(WebAssembly.Module.imports(mod),[]);
  const e=(await WebAssembly.instantiate(mod)).exports;
  const a=e.carrot_alloc(n+32),b=e.carrot_alloc(n+32);
  new Uint8Array(e.memory.buffer,b,n).fill(0x5b);
  return {e,a,b,name};
}));
const med=a=>a.toSorted((a,b)=>a-b)[Math.floor(a.length/2)];
for(const [op,name] of ['memcpy','memmove overlap','memset'].entries()) {
  const samples = Object.fromEntries(mods.map(m=>[m.name,[]]));
  for(let turn=0;turn<9;turn++) {
    for(const i of [turn%2,1-turn%2]) {
      const {e,a,b,name}=mods[i], [dst,src]=op===1?[a+4,a]:[a,b];
      const t=performance.now(); e.run(op,dst,src,n,iters); const elapsed=performance.now()-t;
      if(turn>1) samples[name].push(elapsed);
    }
  }
  const b=med(samples.baseline),p=med(samples.bulk);
  out[name]=[b,p,b/p].map(x=>x.toFixed(2));
}
console.log(`Node ${process.version} ${process.arch}, median of seven alternating samples, ${n} bytes × ${iters} per sample`);
console.log(JSON.stringify(out));
