export async function echo(bytes) {
  return Uint8Array.from(bytes);
}
export function badResult() {
  return "not bytes";
}
export function tooBig() {
  return new Uint8Array(1048577);
}
export async function rejects() {
  throw new Error("failed");
}
export function throws() {
  throw new Error("failed");
}
export function exits() {
  process.exit(0);
}
export function spin() {
  for (;;) {}
}
export async function handles() {
  setInterval(() => {}, 60000);
  return new Uint8Array();
}
export function subview(bytes) {
  const dst = new Uint8Array(bytes.length + 2);
  dst.set(bytes, 1);
  return dst.subarray(1, -1);
}
export async function combine(config, scores, active) {
  return {
    message: `${config.greeting}, ${config.name}`,
    total: scores.reduce((a, b) => a + b, 0),
    active,
    original: config,
    scores,
  };
}
export function ready() { return true; }
export function missingValue() {}
export function infinite() { return { v: Infinity }; }
export function circular() { const value = {}; value.self = value; return value; }
export function exotic() { return new Date(); }
export function unsafe() { return 9007199254740992; }
export function bigText() { return 'a'.repeat(1048577); }
export function optionalValue() { return null; }
export function plainRecord() { return { ['__proto__']: 'is data' }; }
