// Carrot browser target loader. Use the same module in a browser, a worker, or Node.
const MODULE_SUFFIX = typeof CARROT_CUSTOM_OUTPUT_NAME === "undefined" ? ".wasm" : "";
const DEFAULT_SOURCE = new URL(import.meta.url.replace(/\.mjs(?:[?#].*)?$/, MODULE_SUFFIX));
const NODE = typeof process !== "undefined" && Boolean(process.versions?.node);

const BAD_ARGUMENT = -1;
const MISSING_FUNCTION = -2;
const JS_FAILURE = -3;
const PENDING = -4;
const INVALID_HANDLE = -5;
const TOO_LARGE = -6;
const BUFFER_TOO_SMALL = -7;
const BUSY = -8;
const MAX_CALLS = 64;
const MAX_OBJECTS = 1024;
const MAX_BYTES = 1 << 20;
const MAX_NAME = 256;
const I32_MAX = 0x7fff_ffff;

const encoder = new TextEncoder();
const utf8 = new TextDecoder("utf-8", {fatal: true, ignoreBOM: true});

// Exact decimal scaling is only needed for explicit precision and binary32 formatting.
// Represent the finite magnitude as an integer times a power of two, then round ties to even.
const floatBits = new DataView(new ArrayBuffer(8));
const powersOfFive = [1n];
function powerOfFive(places) {
    for (let i = powersOfFive.length; i <= places; i++) powersOfFive.push(powersOfFive[i - 1] * 5n);
    return powersOfFive[places];
}

function decimalInteger(value, places) {
    floatBits.setFloat64(0, value);
    const bits = floatBits.getBigUint64(0);
    const rawExponent = Number((bits >> 52n) & 0x7ffn);
    const exponent = (rawExponent || 1) - 1023 - 52 + places;
    let numerator = (bits & ((1n << 52n) - 1n)) | (rawExponent ? (1n << 52n) : 0n);
    let denominator = 1n;
    if (places >= 0) numerator *= powerOfFive(places);
    else denominator *= powerOfFive(-places);
    if (exponent >= 0) numerator <<= BigInt(exponent);
    else denominator <<= BigInt(-exponent);
    const quotient = numerator / denominator;
    const remainder = numerator % denominator;
    const twice = remainder * 2n;
    return twice > denominator || (twice === denominator && (quotient & 1n)) ? quotient + 1n : quotient;
}

function floatText(value, precision, single) {
    if (single) value = Math.fround(value);
    if (Number.isNaN(value)) return "nan";
    const sign = value < 0 || Object.is(value, -0) ? "-" : "";
    const positive = Math.abs(value);
    if (!Number.isFinite(positive)) return sign + "inf";
    if (precision >= 0) {
        const digits = decimalInteger(positive, precision).toString().padStart(precision + 1, "0");
        if (!precision) return sign + digits;
        return sign + digits.slice(0, -precision) + "." + digits.slice(-precision);
    }
    const shortest = positive.toExponential();
    if (!single || positive === 0) return sign + shortest;
    const exponent = Number(shortest.split("e", 2)[1]);
    for (let precision = 0; precision <= 8; precision++) {
        let exp = exponent;
        let digits = decimalInteger(positive, precision - exp).toString();
        if (digits.length > precision + 1) {
            digits = digits.slice(0, -1);
            exp++;
        }
        const text = digits[0] + (precision ? "." + digits.slice(1) : "") + "e" + exp;
        if (Math.fround(Number(text)) === positive) return sign + text;
    }
    return sign + shortest;
}

// Correctly rounded IEEE fused multiply-add, for engines without a hardware
// FMA API. Multiply the exact significands, add before rounding, then round
// once to the target width. The largest intermediates are bounded by the
// binary64 exponent range.
function fmaPart(value) {
    floatBits.setFloat64(0, value);
    const bits = floatBits.getBigUint64(0);
    const e = Number((bits >> 52n) & 0x7ffn);
    const m = (bits & 0xfffffffffffffn) | (e === 0 ? 0n : 0x10000000000000n);
    return [m, (e === 0 ? 1 : e) - 1075, (bits >> 63n) !== 0n];
}

function fusedMultiplyAdd(a, b, c, single) {
    if (single) {
        a = Math.fround(a);
        b = Math.fround(b);
        c = Math.fround(c);
    }
    if (Number.isNaN(a) || Number.isNaN(b) || Number.isNaN(c)) return NaN;
    if (!Number.isFinite(a) || !Number.isFinite(b)) {
        const product = a * b;
        return product + c;
    }
    // The exact product of finite operands is finite even when its rounded
    // separately computed product would overflow to infinity.
    if (!Number.isFinite(c)) return c;

    const [am, ae, an] = fmaPart(a);
    const [bm, be, bn] = fmaPart(b);
    const [cm, ce, cn] = fmaPart(c);
    const negativeProduct = an !== bn;
    const product = am * bm;
    if (product === 0n && cm === 0n) return negativeProduct && cn ? -0 : 0;

    const exponent = Math.min(ae + be, ce);
    const productScaled = product << BigInt(ae + be - exponent);
    const addendScaled = cm << BigInt(ce - exponent);
    const sum = (negativeProduct ? -productScaled : productScaled) + (cn ? -addendScaled : addendScaled);
    if (sum === 0n) return 0; // Exact cancellation, round-to-nearest.

    const negative = sum < 0n;
    const magnitude = negative ? -sum : sum;
    const digits = magnitude.toString(2).length;
    const precision = single ? 24 : 53;
    const minSubnormal = single ? -149 : -1074;
    const maxExponent = single ? 127 : 1023;
    const unitExponent = Math.max(minSubnormal, exponent + digits - precision);
    const width = unitExponent - exponent;
    let rounded;
    if (width > 0) {
        const shift = BigInt(width);
        const middle = 1n << (shift - 1n);
        rounded = magnitude >> shift;
        const remainder = magnitude - (rounded << shift);
        if (remainder > middle || (remainder === middle && (rounded & 1n) !== 0n)) rounded++;
    } else {
        rounded = magnitude << BigInt(-width);
    }
    if (rounded === 0n) return negative ? -0 : 0;
    if (unitExponent + rounded.toString(2).length - 1 > maxExponent) {
        return negative ? -Infinity : Infinity;
    }
    const exact = Number(rounded) * 2 ** unitExponent;
    return negative ? -exact : exact;
}

function roundEven(value) {
    const magnitude = Math.abs(value);
    const floor = Math.floor(magnitude);
    // For infinity and NaN this path returns the unchanged nonfinite input.
    if (magnitude - floor !== 0.5) return Math.sign(value) * Math.round(magnitude);
    return Math.sign(value) * (floor + (floor % 2));
}

function browserMath(op, a, b, c) {
    switch (op) {
        case 0: return Math.cbrt(a);
        case 1: return Math.pow(a, b | 0);
        case 2:
            // C libm defines these unit bases even when JavaScript's pow produces NaN.
            if (a === 1 || (a === -1 && Math.abs(b) === Infinity)) return 1;
            return Math.pow(a, b);
        case 3: return Math.exp(a);
        case 4: return 2 ** a;
        case 5: return Math.log(a);
        case 6: return Math.log2(a);
        case 7: return Math.log10(a);
        case 8: return Math.sign(a) * Math.round(Math.abs(a));
        case 9: return roundEven(a);
        case 10: return Math.sin(a);
        case 11: return Math.cos(a);
        case 12: return Math.tan(a);
        case 13: return Math.asin(a);
        case 14: return Math.acos(a);
        case 15: return Math.atan(a);
        case 16: return Math.atan2(a, b);
        case 17: return Math.sinh(a);
        case 18: return Math.cosh(a);
        case 19: return Math.tanh(a);
        case 20: return Math.hypot(a, b);
        case 21: case 22: return fusedMultiplyAdd(a, b, c, op === 22);
        case 23: return a % b;
        default: return NaN;
    }
}

class GuestExit {
    constructor(code) { this.code = code | 0; }
}

function callbacks(functions) {
    if (functions == null) return new Map();
    const pairs = functions instanceof Map
        ? functions.entries() : Object.entries(Object.getOwnPropertyDescriptors(functions))
            .map(([name, descriptor]) => [name, descriptor.value]);
    const registry = new Map();
    for (const [name, fn] of pairs) {
        if (typeof name !== "string" || !name || name.length > MAX_NAME || name.includes("\0")
            || encoder.encode(name).length > MAX_NAME || typeof fn !== "function") {
            throw new TypeError("Carrot host functions must have valid names and callable own values");
        }
        registry.set(name, fn);
    }
    return registry;
}

async function compile(source) {
    if (source instanceof WebAssembly.Module) return source;
    if (source instanceof ArrayBuffer || ArrayBuffer.isView(source)) return WebAssembly.compile(source);
    if (!(source instanceof Response)) {
        const url = new URL(source, import.meta.url);
        if (NODE && url.protocol === "file:") {
            const {readFile} = await import("node:fs/promises");
            return WebAssembly.compile(await readFile(url));
        }
        source = await fetch(url);
    }
    if (!source.ok) throw new Error(`Could not load Carrot Wasm (HTTP ${source.status})`);
    if (source.headers.get("content-type")?.split(";", 1)[0].trim() === "application/wasm"
        && typeof WebAssembly.compileStreaming === "function") {
        return WebAssembly.compileStreaming(source);
    }
    return WebAssembly.compile(await source.arrayBuffer());
}

function consoleSink(log) {
    // A runtime write need not end on a UTF-8 character or line boundary.
    const decoder = new TextDecoder();
    let pending = "";
    function line(text) { log(text.endsWith("\r") ? text.slice(0, -1) : text); }
    return {
        write(bytes) {
            pending += decoder.decode(bytes, {stream: true});
            const lines = pending.split("\n");
            pending = lines.pop();
            for (const value of lines) line(value);
            if (pending.length > 65536) {
                log(pending);
                pending = "";
            }
        },
        flush() {
            pending += decoder.decode();
            if (pending) line(pending);
            pending = "";
        },
    };
}

function output(sink, log) {
    if (sink === undefined) return consoleSink(log);
    if (typeof sink !== "function") throw new TypeError("Carrot stdout/stderr must be byte sinks");
    return {write: sink, flush() {}};
}

/** Adapt a UTF-8 string handler into the explicit Uint8Array host ABI. */
export function utf8Function(handler) {
    return (request, objects) => {
        const reply = handler(utf8.decode(request), objects);
        const encode = value => {
            if (typeof value !== "string") throw new TypeError("Expected a UTF-8 host function to return a string");
            return encoder.encode(value);
        };
        return reply != null && typeof reply.then === "function" ? Promise.resolve(reply).then(encode) : encode(reply);
    };
}

/** Adapt a little-endian binary64 handler into the explicit Uint8Array host ABI. */
export function f64Function(handler) {
    return (request, objects) => {
        if (request.byteLength !== 8) throw new RangeError("Expected one binary64 Carrot argument");
        const number = new DataView(request.buffer, request.byteOffset, 8).getFloat64(0, true);
        const reply = handler(number, objects);
        const encode = value => {
            if (typeof value !== "number") throw new TypeError("Expected a numeric host function to return a Number");
            const bytes = new Uint8Array(8);
            new DataView(bytes.buffer).setFloat64(0, value, true);
            return bytes;
        };
        return reply != null && typeof reply.then === "function" ? Promise.resolve(reply).then(encode) : encode(reply);
    };
}

/**
 * Load an explicitly selected module. By default, load the .wasm beside this .mjs.
 * Host functions are opt-in, receive copied byte buffers, and have no implicit DOM or network authority.
 */
export async function instantiate(source = DEFAULT_SOURCE, options = {}) {
    const registry = callbacks(options.functions);
    const stdout = output(options.stdout, console.log.bind(console));
    const stderr = output(options.stderr, console.error.bind(console));
    const tasks = new Map();
    const objectTable = new Map();
    let nextTask = 1;
    let nextObject = 1;
    let instance;
    let disposed = false;
    let inGuest = false;
    let started = false;

    const objects = Object.freeze({
        retain(value) {
            if (disposed || objectTable.size >= MAX_OBJECTS || nextObject > I32_MAX) {
                throw new RangeError("Carrot browser object table is full or closed");
            }
            const id = nextObject++;
            objectTable.set(id, value);
            return id;
        },
        get(id) {
            if (!objectTable.has(id)) throw new RangeError("Unknown Carrot browser object handle");
            return objectTable.get(id);
        },
        release(id) { return objectTable.delete(id); },
    });

    function span(ptr, len) {
        if (!instance || disposed || !Number.isInteger(ptr) || !Number.isInteger(len) || len < 0) return null;
        const buffer = instance.exports.memory.buffer;
        const at = ptr >>> 0;
        // Subtraction, not an overflowing 32-bit sum. Construct a fresh view after memory.grow.
        if (at > buffer.byteLength || len > buffer.byteLength - at) return null;
        return new Uint8Array(buffer, at, len);
    }

    function settle(id, entry, value, failed = false) {
        if (tasks.get(id) !== entry) return; // A canceled task may complete later; never revive it.
        if (failed || !(value instanceof Uint8Array)) entry.status = JS_FAILURE;
        else if (value.byteLength > MAX_BYTES) entry.status = TOO_LARGE;
        else {
            // Copy at settlement; host-owned memory may change after the handler returns.
            entry.result = new Uint8Array(value);
            entry.status = 1;
        }
        entry.wake();
    }

    function call(namePtr, nameLen, reqPtr, reqLen) {
        if (!instance || disposed || nameLen <= 0 || reqLen < 0 || nameLen > MAX_NAME) return BAD_ARGUMENT;
        if (reqLen > MAX_BYTES) return TOO_LARGE;
        const name = span(namePtr, nameLen);
        const request = span(reqPtr, reqLen);
        if (name === null || request === null) return BAD_ARGUMENT;
        let fn;
        try { fn = registry.get(utf8.decode(name)); } catch { return BAD_ARGUMENT; }
        if (!fn) return MISSING_FUNCTION;
        if (tasks.size >= MAX_CALLS || nextTask > I32_MAX) return BUSY;
        const id = nextTask++;
        const entry = {status: 0, result: null, wake: null, completion: null};
        entry.completion = new Promise(resolve => { entry.wake = resolve; });
        tasks.set(id, entry);
        try {
            const value = fn(request.slice(), objects);
            if (value != null && typeof value.then === "function") {
                Promise.resolve(value).then(
                    reply => { try { settle(id, entry, reply); } catch { settle(id, entry, null, true); } },
                    () => settle(id, entry, null, true),
                );
            } else settle(id, entry, value);
        } catch { settle(id, entry, null, true); }
        return id;
    }

    function result(id) {
        const entry = tasks.get(id);
        if (!entry) return INVALID_HANDLE;
        return entry.status === 1 ? entry.result : (entry.status === 0 ? PENDING : entry.status);
    }

    const host = Object.freeze({
        write(fd, ptr, len) {
            if (fd !== 1 && fd !== 2) return BAD_ARGUMENT;
            const bytes = span(ptr, len);
            if (bytes === null) return BAD_ARGUMENT;
            const sink = fd === 1 ? stdout : stderr;
            // Keep each transient host copy small even for a very large guest write.
            for (let offset = 0; offset < len; offset += 65536) {
                sink.write(bytes.slice(offset, offset + 65536));
            }
            return len;
        },
        clock(kind) { return kind === 0 ? Date.now() : performance.now(); },
        math: browserMath,
        entropy(ptr, len) {
            const bytes = span(ptr, len);
            if (bytes === null || typeof globalThis.crypto?.getRandomValues !== "function") return BAD_ARGUMENT;
            try {
                for (let offset = 0; offset < len; offset += 65536) {
                    globalThis.crypto.getRandomValues(bytes.subarray(offset, offset + 65536));
                }
                return 0;
            } catch { return BAD_ARGUMENT; }
        },
        format_float(value, precision, single, ptr, capacity) {
            if (precision < -1 || precision > 100 || capacity < 0) return BAD_ARGUMENT;
            const text = floatText(value, precision, single !== 0);
            if (capacity < text.length) return BAD_ARGUMENT;
            const out = span(ptr, text.length);
            if (out === null) return BAD_ARGUMENT;
            for (let i = 0; i < text.length; i++) out[i] = text.charCodeAt(i);
            return text.length;
        },
        exit(code) { throw new GuestExit(code); },
        call,
        poll(id) { return tasks.get(id)?.status ?? INVALID_HANDLE; },
        result_len(id) {
            const bytes = result(id);
            return typeof bytes === "number" ? bytes : bytes.length;
        },
        result_read(id, dest, capacity) {
            const bytes = result(id);
            if (typeof bytes === "number") return bytes;
            if (capacity < 0) return BAD_ARGUMENT;
            if (capacity < bytes.length) return BUFFER_TOO_SMALL;
            const out = span(dest, bytes.length);
            if (out === null) return BAD_ARGUMENT;
            out.set(bytes);
            return bytes.length;
        },
        drop(id) {
            const entry = tasks.get(id);
            if (!entry) return INVALID_HANDLE;
            tasks.delete(id);
            entry.wake();
            return 0;
        },
    });
    const module = await compile(source);
    for (const imported of WebAssembly.Module.imports(module)) {
        if (imported.module !== "carrot_host" || imported.kind !== "function" || !Object.hasOwn(host, imported.name)) {
            throw new TypeError(`Unsupported Carrot Wasm import: ${imported.module}.${imported.name}`);
        }
    }
    instance = await WebAssembly.instantiate(module, {carrot_host: host});
    if (!(instance.exports.memory instanceof WebAssembly.Memory) || typeof instance.exports.carrot_start !== "function") {
        throw new TypeError("Carrot Wasm must export memory and carrot_start");
    }

    function invoke(name, ...args) {
        if (disposed) throw new Error("Carrot Wasm session is closed");
        if (inGuest) throw new Error("Reentrant Carrot Wasm calls are not supported");
        const fn = instance.exports[name];
        if (typeof fn !== "function") throw new TypeError(`Unknown Carrot Wasm export: ${name}`);
        inGuest = true;
        try { return fn(...args); } finally { inGuest = false; }
    }

    function withBytes(bytes, callback) {
        if (!(bytes instanceof Uint8Array)) throw new TypeError("Expected Uint8Array");
        if (bytes.byteLength > MAX_BYTES) throw new RangeError("Carrot request is larger than 1 MiB");
        const ptr = invoke("carrot_alloc", Math.max(1, bytes.byteLength)) >>> 0;
        if (ptr === 0) throw new RangeError("Carrot Wasm allocation failed");
        try {
            const out = span(ptr, bytes.byteLength);
            if (out === null) throw new RangeError("Carrot Wasm allocation returned an invalid span");
            out.set(bytes);
            const reply = callback(ptr, bytes.byteLength);
            if (reply != null && typeof reply.then === "function") {
                throw new TypeError("Carrot withBytes callbacks must finish synchronously");
            }
            return reply;
        } finally { invoke("carrot_free", ptr); }
    }

    function run(args = [], programName = "carrot") {
        if (started) throw new Error("Carrot Wasm entry point may only run once");
        if (!Array.isArray(args) || args.length > 16384) throw new RangeError("Too many Carrot Wasm arguments");
        const tableBytes = (args.length + 2) * 4;
        const strings = [];
        let total = tableBytes;
        for (const value of [programName, ...args]) {
            if (typeof value !== "string" || value.includes("\0")) {
                throw new TypeError("Carrot Wasm argv requires strings without NUL");
            }
            if (value.length >= MAX_BYTES - total) throw new RangeError("Carrot Wasm argv is larger than 1 MiB");
            const bytes = encoder.encode(value);
            total += bytes.length + 1;
            if (total > MAX_BYTES) throw new RangeError("Carrot Wasm argv is larger than 1 MiB");
            strings.push(bytes);
        }
        const argv = new Uint8Array(total); // Reserved final table slot and each string terminator are zero.
        let offset = tableBytes;
        for (const value of strings) {
            argv.set(value, offset);
            offset += value.length + 1;
        }
        return withBytes(argv, (ptr, len) => {
            const view = span(ptr, len);
            const pointers = new DataView(view.buffer, view.byteOffset, tableBytes);
            let at = tableBytes;
            for (let i = 0; i < strings.length; i++) {
                pointers.setUint32(i * 4, ptr + at, true);
                at += strings[i].length + 1;
            }
            started = true;
            try { return invoke("carrot_start", strings.length, ptr) | 0; }
            catch (error) {
                if (error instanceof GuestExit) return error.code;
                throw error;
            } finally { stdout.flush(); stderr.flush(); }
        });
    }

    return Object.freeze({
        run,
        callExport(name, ...args) {
            // Do not bypass once-only initialization or expose mutable table internals.
            if (["carrot_start", "carrot_alloc", "carrot_free"].includes(name)) {
                throw new TypeError("Carrot runtime ABI exports are reserved");
            }
            return invoke(name, ...args);
        },
        withBytes,
        readBytes(ptr, len) {
            const bytes = span(ptr, len);
            if (bytes === null || len > MAX_BYTES) throw new RangeError("Invalid Carrot Wasm result span");
            return bytes.slice();
        },
        async waitTask(id) {
            // Promise settlement never enters guest code; the embedder resumes it explicitly.
            const entry = tasks.get(id);
            if (!entry) return INVALID_HANDLE;
            await entry.completion;
            return host.poll(id);
        },
        objects,
        dispose() {
            if (inGuest) throw new Error("Cannot close a running Carrot Wasm session");
            if (disposed) return;
            disposed = true;
            for (const entry of tasks.values()) entry.wake();
            tasks.clear();
            objectTable.clear();
            registry.clear();
            stdout.flush();
            stderr.flush();
        },
    });
}

/** Run the same loader in Node, keeping stdout and stderr byte-exact. */
export async function runCli(file, args = []) {
    if (!NODE) throw new Error("runCli requires Node");
    const {pathToFileURL, fileURLToPath} = await import("node:url");
    const {basename} = await import("node:path");
    const url = file ? pathToFileURL(file) : DEFAULT_SOURCE;
    const session = await instantiate(url, {
        stdout: bytes => process.stdout.write(bytes),
        stderr: bytes => process.stderr.write(bytes),
    });
    try { return session.run(args, basename(fileURLToPath(url))); }
    finally { session.dispose(); }
}

// Importing the sidecar does not run the app. Older Node versions lack import.meta.main.
if (NODE && process.argv[1]) {
    const direct = import.meta.main ?? (await import("node:url")).pathToFileURL(process.argv[1]).href === import.meta.url;
    if (direct) {
        try { process.exitCode = await runCli(process.argv[2], process.argv.slice(3)); }
        catch (error) { console.error(error instanceof Error ? error.message : String(error)); process.exitCode = 1; }
    }
}
