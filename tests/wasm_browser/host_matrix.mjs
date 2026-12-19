// The same loader assertions run in Node, a browser page, and a browser Worker.
const text = new TextEncoder();
const readText = new TextDecoder();
function same(a, b, label) {
    const shape = value => value instanceof Uint8Array ? [...value] : value;
    if (JSON.stringify(shape(a)) !== JSON.stringify(shape(b))) {
        throw new Error(`${label}: expected ${JSON.stringify(shape(b))}, got ${JSON.stringify(shape(a))}`);
    }
}
async function rejects(fn, expected) {
    try { await fn(); } catch (error) {
        if (String(error).includes(expected)) return;
        throw error;
    }
    throw new Error(`expected error including ${expected}`);
}
function objectBytes(id) {
    const data = new Uint8Array(4);
    new DataView(data.buffer).setUint32(0, id, true);
    return data;
}

export async function testLoader(sdk, source, page = null) {
    const {instantiate, utf8Function, f64Function} = sdk;
    const stdout = [];
    const stderr = [];
    let lastInput;
    let deferred;
    let app;
    const registry = {
        echo(bytes) { lastInput = bytes; return bytes; },
        upper: utf8Function(s => s.toUpperCase()),
        increment: f64Function(n => n + 1.25),
        later: utf8Function(s => new Promise(resolve => { deferred = () => resolve(s + " ✓"); })),
        broken: () => { throw new Error("host private details stay on host"); },
        rejected: () => Promise.reject(new Error("host promise failure")),
        invalid: () => ({not: "bytes"}),
        oversized: () => new Uint8Array((1 << 20) + 1),
        reenter: () => app.callExport("sum", 20, 22),
        retain: (bytes, objects) => objectBytes(objects.retain({text: readText.decode(bytes)})),
        fetchPage: async () => {
            if (page === null) return new Uint8Array();
            const result = await fetch(page);
            if (!result.ok) throw new Error(`test fetch failed: ${result.status}`);
            return new Uint8Array(await result.arrayBuffer());
        },
    };
    if (typeof document !== "undefined") {
        registry.dom = utf8Function(value => {
            document.querySelector("#host-value").textContent = value;
            return document.querySelector("#host-value").textContent;
        });
    }
    app = await instantiate(source, {functions: registry, stdout: chunk => stdout.push(...chunk), stderr: chunk => stderr.push(...chunk)});
    function begin(name, bytes) {
        const nameBytes = typeof name === "string" ? text.encode(name) : name;
        return app.withBytes(nameBytes, (n, size) =>
            app.withBytes(bytes, (p, len) => app.callExport("raw_call", n, size, p, len)));
    }
    function finish(id) {
        const len = app.callExport("task_len", id);
        if (len < 0) throw new Error(`task length status: ${len}`);
        const bytes = app.withBytes(new Uint8Array(len), (p, cap) => {
            same(app.callExport("task_read", id, p, cap), cap, "guest read reply");
            return app.readBytes(p, cap);
        });
        same(app.callExport("task_drop", id), 0, "guest releases reply");
        return bytes;
    }

    same(app.callExport("sum", 20, 22), 42, "plain exported function");
    same(app.callExport("raw_write", 1, -8, 16), -1, "checked guest span");
    same(app.callExport("raw_write", 0, 0, 0), -1, "unknown output fd");
    same(app.callExport("raw_call", 0, 256, 0, (1 << 20) + 1), -6, "bounded request");
    same(begin(Uint8Array.of(0xff), new Uint8Array()), -1, "invalid UTF-8 name");
    same(begin("constructor", new Uint8Array()), -2, "no prototype access");
    same(begin("unknown", new Uint8Array()), -2, "explicit host allowlist");

    const ready = begin("echo", Uint8Array.of(9, 0, 0xff));
    lastInput.fill(77);
    same(app.callExport("task_poll", ready), 1, "sync call ready");
    same(app.callExport("task_read", ready, 0, 2), -7, "short result buffer");
    same(app.callExport("task_read", ready, -8, 3), -1, "invalid result buffer");
    same(finish(ready), Uint8Array.of(9, 0, 0xff), "copy host reply");
    same(app.callExport("task_poll", ready), -5, "retired ticket");
    same(app.callExport("task_drop", ready), -5, "cannot double release a ticket");

    same(readText.decode(finish(begin("upper", text.encode("mañana 🌱")))), "MAÑANA 🌱", "UTF-8 marshalling");
    const double = new Uint8Array(8);
    new DataView(double.buffer).setFloat64(0, 40.75, true);
    same(new DataView(finish(begin("increment", double)).buffer).getFloat64(0, true), 42, "numeric marshalling");
    if (registry.dom) same(readText.decode(finish(begin("dom", text.encode("dom worked")))), "dom worked", "DOM mutation");

    same(app.callExport("task_poll", begin("broken", new Uint8Array())), -3, "thrown host error");
    same(app.callExport("task_poll", begin("invalid", new Uint8Array())), -3, "bad host result");
    same(app.callExport("task_poll", begin("oversized", new Uint8Array())), -6, "bounded host reply");
    same(app.callExport("task_poll", begin("reenter", new Uint8Array())), -3, "no guest reentry");
    same(await app.waitTask(begin("rejected", new Uint8Array())), -3, "Promise rejection");
    const delayed = begin("later", text.encode("deferred"));
    same(app.callExport("task_poll", delayed), 0, "not ready before Promise completion");
    same(app.callExport("task_len", delayed), -4, "cannot read pending result");
    setTimeout(deferred, 2);
    same(await app.waitTask(delayed), 1, "observe Promise completion after guest unwinds");
    same(readText.decode(finish(delayed)), "deferred ✓", "read deferred response");
    const canceled = begin("later", text.encode("cancel"));
    const waiting = app.waitTask(canceled);
    same(app.callExport("task_drop", canceled), 0, "cancel pending request");
    deferred();
    same(await waiting, -5, "late completion does not revive canceled request");

    const object = new DataView(finish(begin("retain", text.encode("preserved"))).buffer).getUint32(0, true);
    const second = await instantiate(source);
    await rejects(() => second.objects.get(object), "Unknown Carrot browser object handle");
    same(app.objects.get(object).text, "preserved", "opaque object stores identity");
    same(app.objects.release(object), true, "opaque object release");
    await rejects(() => app.objects.get(object), "Unknown Carrot browser object handle");
    second.dispose();

    if (page !== null) {
        const loading = begin("fetchPage", new Uint8Array());
        same(await app.waitTask(loading), 1, "real browser fetch Promise");
        same(readText.decode(finish(loading)), "Carrot fetch fixture.\n", "fetch bytes");
    }
    let pressure = 0;
    const waitingTasks = [];
    while (pressure >= 0) {
        pressure = begin("later", new Uint8Array());
        if (pressure >= 0) waitingTasks.push(pressure);
        if (waitingTasks.length > 64) throw new Error("host pending calls are unbounded");
    }
    same(pressure, -8, "bounded pending calls");
    for (const id of waitingTasks) app.callExport("task_drop", id);

    if (app.callExport("grow") < 0) throw new Error("memory.grow failed");
    same(finish(begin("echo", Uint8Array.of(0x5a))), Uint8Array.of(0x5a), "views refreshed after growth");
    if (app.callExport("clock_ms", 0) < 1e12 || app.callExport("clock_ms", 1) < 0) throw new Error("clock units");
    const math = (op, a, b = 0, c = 0) => app.callExport("math_probe", op, a, b, c);
    same(math(0, -8), -2, "cbrt");
    same(math(1, 2, -3), 0.125, "integer power");
    same(math(2, 1, NaN), 1, "libm 1^NaN");
    same(math(2, -1, Infinity), 1, "libm (-1)^infinity");
    same(math(3, 0), 1, "exp");
    same(math(4, -2), 0.25, "exp2");
    same(math(5, 1), 0, "log");
    same(math(6, 8), 3, "log2");
    same(math(7, 100), 2, "log10");
    same(math(8, -2.5), -3, "round with ties away from zero");
    same(math(9, -2.5), -2, "round with ties toward even");
    if (!Object.is(math(8, -0.3), -0) || !Object.is(math(9, -0.5), -0)) throw new Error("signed zero lost");
    if (!Object.is(math(16, -0, 1), -0)) throw new Error("atan2 signed zero lost");
    same(math(20, 3, 4), 5, "hypot");
    same(math(21, 1 + 2 ** -27, 1 - 2 ** -27, -1), -(2 ** -54), "fused binary64 cancellation");
    same(math(22, 1 + 2 ** -13, 1 - 2 ** -13, -1), -(2 ** -26), "fused binary32 cancellation");
    same(math(21, Number.MAX_VALUE, 2, -Number.MAX_VALUE), Number.MAX_VALUE, "fused result avoids intermediate overflow");
    if (!Object.is(math(21, -0, 1, -0), -0)) throw new Error("fused signed zero lost");
    same(math(23, -5.5, 2), -1.5, "float remainder");
    if (!Object.is(math(23, -2, 1), -0) || !Number.isNaN(math(23, Infinity, 1))) {
        throw new Error("float remainder lost signed zero or NaN");
    }
    same(app.callExport("entropy_fill"), 0, "entropy up to 128 KiB via secure chunks");
    const scratch = app.callExport("large_scratch");
    if (!app.readBytes(scratch, 131072).some(byte => byte !== 0)) throw new Error("entropy produced only zero bytes");
    for (const [value, digits, single, expected] of [
        [0.125, 2, 0, "0.12"], [0.375, 2, 0, "0.38"], [1e21, 2, 0, "1000000000000000000000.00"],
        [-0, 1, 0, "-0.0"], [1 / 3, -1, 1, "3.3333334e-1"], [1e-300, -1, 0, "1e-300"],
    ]) {
        const len = app.callExport("float_text", value, digits, single);
        same(readText.decode(app.readBytes(scratch, len)), expected, "native decimal float semantics");
    }

    same(app.run(["arg 雪"], "demo"), 17, "argv and exact exit status");
    same(stdout, [...text.encode("Carrot 🌱\narg 雪\n")], "split stdout writes");
    same(stderr, [0, 0xff, 10], "binary stderr");
    await rejects(() => app.run(), "may only run once");
    await rejects(() => app.callExport("carrot_start"), "reserved");
    app.dispose();
    await rejects(() => app.callExport("sum", 1, 0), "closed");
    return "loader ABI passed";
}
