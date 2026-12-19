// The same example runs in a real browser or in Node using the generated ESM loader.
export async function verify({instantiate, utf8Function, f64Function}, source, document = null) {
    const assert = (condition, message) => { if (!condition) throw new Error(message); };
    const number = value => {
        const bytes = new Uint8Array(8);
        new DataView(bytes.buffer).setFloat64(0, value, true);
        return bytes;
    };
    const objectId = bytes => {
        assert(bytes.byteLength === 4, "expected a four-byte object ID");
        return new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getInt32(0, true);
    };
    let releaseGreeting;
    const stdout = [];
    const output = new TextDecoder();
    const app = await instantiate(source, {
        stdout: bytes => stdout.push(output.decode(bytes, {stream: true})),
        functions: {
            "app.greet": utf8Function(text => new Promise(resolve => {
                releaseGreeting = () => {
                    if (document) {
                        document.body.dataset.carrotInterop = "promise-resolved";
                    }
                    resolve("hi " + text + "!");
                };
            })),
            "app.scale": f64Function(value => value * 2.5),
            "app.reject": utf8Function(async () => { throw new Error("host detail stays in JavaScript"); }),
            "app.reverse": bytes => bytes.reverse(),
            "app.make_object": (_bytes, objects) => {
                const object = document ? document.createElement("div") : {};
                object.score = 9.5;
                const encoded = new Uint8Array(4);
                new DataView(encoded.buffer).setInt32(0, objects.retain(object), true);
                return encoded;
            },
            "app.read_object": (bytes, objects) => number(objects.get(objectId(bytes)).score),
            "app.release_object": (bytes, objects) => {
                assert(objects.release(objectId(bytes)), "could not release retained object");
                return new Uint8Array(0);
            },
        },
    });
    try {
        assert(app.run() === 0, "could not start example");
        assert(stdout.join("").includes("browser API ready"), "guest stdout did not reach the host");
        assert(app.callExport("add", 40, 2) === 42, "guest numeric export failed");
        assert(app.callExport("check_bytes") === 1, "binary round trip failed");
        assert(app.callExport("check_object") === 1, "host object lifetime failed");

        const text = app.callExport("begin_text");
        assert(text > 0 && app.callExport("finish_text") === 0, "Promise did not return pending");
        releaseGreeting();
        assert(await app.waitTask(text) === 1, "Promise did not become ready");
        assert(app.callExport("finish_text") === 1, "Unicode and NUL text round trip failed");
        assert(await app.waitTask(text) === -5, "resolved request was not consumed");
        if (document) {
            assert(document.body.dataset.carrotInterop === "promise-resolved", "DOM update missing");
        }

        const f64 = app.callExport("begin_number", 2.3);
        assert(await app.waitTask(f64) === 1 && app.callExport("finish_number") === 5.75, "f64 round trip failed");

        const rejected = app.callExport("begin_rejection");
        assert(await app.waitTask(rejected) === -3, "pending rejection was not reported");
        assert(app.callExport("finish_rejection") === 1, "guest typed rejection did not match");

        const dropped = app.callExport("check_dropped_request");
        assert(await app.waitTask(dropped) === -5, "dropping Pending did not cancel its ticket");
        releaseGreeting();
        assert(await app.waitTask(dropped) === -5, "late Promise resolution resurrected a canceled ticket");
    } finally {
        app.dispose();
    }
    return "browser API interoperability passed";
}
