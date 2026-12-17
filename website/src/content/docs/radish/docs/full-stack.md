---
title: Connect a desktop app to a service
description: Run Harvest Sync, a typed Radish client with background HTTP requests and a persistent SQLite backend.
---

Harvest Sync is a Radish task board that talks to a separate Carrot service.
Adding or checking off a task sends JSON over HTTP. The server validates the
request and saves the task in SQLite. The app only updates the confirmed task
list after the server replies.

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

## Where the responsibilities live

| File | Responsibility |
| --- | --- |
| `frontend.ct` | Owns drafts, loading state and the last confirmed rows. View callbacks emit typed messages. |
| `api.ct` | Shares data types between client and server, serializes requests, sets request limits and decodes replies. |
| `backend.ct` | Handles GET, POST and PUT, validates input and uses parameterized SQL for all writes. |
| `smoke.ct` | Runs the same view headlessly against a real loopback server and a disposable SQLite database. |

The model returns `Effect<Msg>.perform` from `update_effect`. Radish starts
the work without a custom window loop. The task owns the request data,
not a reference to the model. The only task results the UI
processes are `Msg.Loaded` and `Msg.Failed`. It keeps its last confirmed rows
and unsaved draft if a request fails. It doesn't automatically replay writes:
if a reply was lost after a commit, refresh first to see what the server saved.

## Verify the whole stack without a window

```shell
carrot test packages/radish/examples/harvest-sync
carrot run packages/radish/examples/harvest-sync -- --self-test
```

The first command verifies the offline view behavior. The second drives the
application's own input handlers, checks the HTTP response and the rendered
view, rejects invalid requests, and verifies that the same rows survive a
server restart. It needs loopback TCP, but not a display or an external server.
Pass a final PNG path to save a real framebuffer from that test. The
[Harvest Sync screenshot](../../#dui-screens-title) on the Radish site comes
from this path, after the test has created and updated tasks over HTTP.

This is a local integration example, not a ready-to-deploy service. For a remote
app, keep the same message boundary but add authenticated HTTPS, server-side
authorization on every operation, migration and backup procedures, and a
deliberate retry or idempotency policy. Radish doesn't supply an embedded
browser, automatic desktop updates, or a backend hosting service.
