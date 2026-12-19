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
