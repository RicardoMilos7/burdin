export async function echo(bytes) {
  return Uint8Array.from(bytes);
}
export function badResult() {
  return "not bytes";
}
export function tooBig() {
  return new Uint8Array(1048577);
}
