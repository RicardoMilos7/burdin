import * as loader from "./typed.mjs";
import { verify as verifyInterop } from "./api_verify.mjs";

export async function verify() {
    return await verifyInterop(loader, new URL("./typed.wasm", import.meta.url),
                               typeof document === "undefined" ? null : document);
}
