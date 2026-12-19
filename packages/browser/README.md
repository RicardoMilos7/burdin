# Browser interop

`browser` calls explicitly registered JavaScript functions from a Carrot program
built for `wasm32-unknown-unknown`. Use the generated ES module in the same
directory as the `.wasm`. JavaScript capabilities are passed explicitly; the
guest cannot implicitly resolve names on `window` or Node's globals.

```carrot
use browser

extern "js" fn add(left: i32, right: i32): i32 {
    left + right
}

fn main() {
    let mut request = browser.request_text("app.greet", "Carrot 🥕").unwrap()
    // This example registers a synchronous handler, so its result is ready now.
    println(request.poll_text().unwrap().unwrap().as_str())
}
```

```javascript
import { instantiate, utf8Function } from "./app.mjs";

const app = await instantiate("./app.wasm", {
  functions: { "app.greet": utf8Function(name => "Hello, " + name) },
});
app.run();
console.log(app.callExport("add", 40, 2)); // 42
app.dispose();
```

Use a URL relative to the **page**, or pass `new URL("./app.wasm", import.meta.url)`
to resolve relative to the importing module. For a Node program, read the
module into bytes and pass those to `instantiate`.

## Values and lifetime

- `request_bytes` transfers up to 1 MiB of opaque, owned bytes in each direction.
  JavaScript receives a copy as `Uint8Array`. `request_text` validates UTF-8
  before returning a `String`, and `request_f64` encodes one little-endian
  IEEE-754 value. Use the matching loader adapter or your own documented codec.
- `request_bytes`, `request_text`, `request_f64` and `request_object` return a
  `Pending`. A `poll_*` method returns `Ok(None)` when the host still has work,
  `Ok(Some(value))` on success, or a `JsError`. A terminal result can be consumed
  once. A failed allocation may be retried. Dropping `Pending` releases it.
- Do not spin while waiting for a Promise. Return to JavaScript after
  `pending.detach()`, which yields a copyable, instance-local `Ticket`.
  Preserve that ticket in guest state. In JavaScript,
  `await app.waitTask(ticketId)` waits without re-entering the guest, then
  `app.callExport(...)` resumes the guest explicitly. A detached ticket does
  not release on drop; consume or cancel it. A rejected Promise reports
  `JsError.Rejected`, without sending the host's exception text into Carrot.
- The host can retain DOM or other objects through its per-instance object
  table. Return the positive ID as four little-endian bytes and use
  `poll_object` followed by `request_object` in Carrot. Only callbacks owning
  that table can resolve or release the object. A Carrot handle is not a
  pointer and has no implicit operations on the DOM.
- `extern "js" fn` exports a safe, concrete scalar function. Parameters are
  `i32`, `u32`, `i64`, `u64`, `f32`, or `f64`, and the return may also
  be unit. The WebAssembly JavaScript ABI represents i64 and u64 as BigInt
  (apply `BigInt.asUintN(64, value)` when treating a result as unsigned).
  Use the byte protocol for text and structured values; the export syntax
  does not directly pass strings, objects, or Carrot references.
- Outside the browser target, `available()` is false and requests fail
  with `JsError.Unavailable`; the browser export syntax is rejected.

The [complete example](examples/web) exercises explicit exports, byte and text
round trips, typed numbers, a genuinely pending Promise, and object ownership.
Its verifier runs from either a browser page or Node against the emitted loader.
