---
title: Connect a desktop app to a service
description: Run Harvest Sync, a typed Radish client with background HTTP requests and a persistent SQLite backend.
---

Harvest Sync is a Radish task board that talks to a separate Carrot service.
Adding or checking off a task sends JSON over HTTP. The server validates the
request and saves the task in SQLite. The app only updates the confirmed task
list after the server replies.

It shows the recommended boundary for a networked Radish app: the view emits
typed messages, `update_effect` returns work with owned request data, and a
worker turns the HTTP outcome back into a message.

## Run it locally

Use a Carrot source checkout containing Radish, the system's SQLite and OpenSSL
libraries, and SDL3 for the desktop window. From the repository root, start the
service in one terminal and the desktop client in another:

```shell
carrot run packages/radish/examples/harvest-sync -- --server harvest.sqlite
carrot run packages/radish/examples/harvest-sync
```

The service only listens on `127.0.0.1:8127`. The database is the file named in
the first command; the example directory doesn't hold your data. Stop and
restart the service with the same path to reopen it. The list shows the 100
most recent tasks.

## How a change travels

1. A click or text edit emits a typed `Msg`.
2. `update_effect` sets a busy status and returns `Effect<Msg>.perform(...)`
   carrying an owned copy of the request data.
3. A worker builds the HTTP request, calls the service, and maps success to
   `Msg.Loaded` and failure to `Msg.Failed`.
4. The UI thread handles the reply, updates or preserves the confirmed rows,
   and clears the busy state.

The task owns the request data, not a reference to the model. The only task
results the UI processes are `Msg.Loaded` and `Msg.Failed`. It keeps its last
confirmed rows and unsaved draft if a request fails.

```carrot fragment
return Effect<Msg>.perform(|| match send(address.as_str(), command) {
    Result.Ok(items) => Msg.Loaded(items),
    Result.Err(_) => Msg.Failed(String.from("Sync failed. Refresh before retrying.")),
})
```

> **Failures do not replay writes.** The app doesn't automatically retry a
> failed or lost write. If a reply was lost after a commit, refresh first to
> see what the server saved, then let the user retry.

## Where the responsibilities live

| File | Responsibility |
| --- | --- |
| `frontend.ct` | Owns drafts, loading state and the last confirmed rows. View callbacks emit typed messages. |
| `api.ct` | Shares data types between client and server, serializes requests, sets request limits and decodes replies. |
| `backend.ct` | Handles GET, POST and PUT, validates input and uses parameterized SQL for all writes. |
| `smoke.ct` | Runs the same view headlessly against a real loopback server and a disposable SQLite database. |

The API layer uses a typed `Command` (`Load`, `Add(String)`, `Set(i64, bool)`)
and maps it to `Request.get`, `Request.post`, and `Request.put` against
`/api/items`. Timeouts, redirects, retries and response body limits are set
explicitly on the client.

## Verify the whole stack without a window

```shell
carrot test packages/radish/examples/harvest-sync
carrot run packages/radish/examples/harvest-sync -- --self-test
```

| Command | What it verifies |
| --- | --- |
| `carrot test ...` | Offline view behavior with a model-only test. |
| `... --self-test` | Drives the app's input handlers, checks the HTTP response and rendered view, rejects invalid requests, and verifies that rows survive a server restart. |

The self-test needs loopback TCP, but not a display or an external server.
Pass a final PNG path to save a real framebuffer from that test. The
[Harvest Sync screenshot](../../#dui-screens-title) on the Radish site comes
from this path, after the test has created and updated tasks over HTTP.

> **This is a local integration example, not a ready-to-deploy service.** For
> a remote app, keep the same message boundary but add authenticated HTTPS,
> server-side authorization on every operation, migration and backup
> procedures, and a deliberate retry or idempotency policy.

Radish doesn't supply an embedded browser, automatic desktop updates, or a
backend hosting service.
