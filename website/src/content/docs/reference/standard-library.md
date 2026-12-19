---
title: Standard library
description: The modules and types the standard library provides, grouped by what they are for, with links to the full signatures.
---

The standard library is written in Carrot and ships with the compiler. Most of it is available without an import: the
core types (`String`, `List`, `Map`, `Option`, `Result`) and the output functions are part of every program. Names that
live in a module are reached through it, as in `fs.read_to_string` or `time.now()`.

`fs.read` reads a whole file as bytes. Inside a task, its open, reads, and close run together on the I/O helper pool,
so the task parks once for the operation. The file size is a hint; reading continues to EOF if the file grows.

The full names and signatures are in the
[standard library specification](https://github.com/RicardoMilos7/carrot/blob/main/spec/stdlib.md). This page is the map:
what each area is for, and the type to start with.

The generated reference for every item, with search, is available offline: `carrot std` serves it on `127.0.0.1` and
prints the address (`carrot std --open` also opens a browser).

## Printing and input

- **Output.** `println`, `print`, `eprintln`, `eprint`, and `format`. Each takes a literal with `{...}` placeholders. See
  [strings and formatting](/guide/strings-and-formatting/).
- **Streams.** `stdout()`, `stderr()`, and `stdin()` return handles that implement the reader and writer interfaces.
- **Readers and writers.** `Read`, `Write`, and `BufRead`, with `BufReader`, `BufWriter`, and `copy`.

## Values

- **Portable SIMD.** The official `simd` package provides `Simd<T, N>`, masks,
  wrapping and saturating arithmetic, ordered float reductions, lane math and
  rearrangement. See [portable SIMD](/guide/simd/).

- **Numbers and parsing.** Integer and float functions, checked and wrapping arithmetic, and `parse` on each numeric type.
  Parsing returns a `Result`.
- **Characters.** Classification and conversion of `char` values.
- **Operators.** Operator interfaces that a user type can implement; see
  [generics and interfaces](/guide/generics-and-interfaces/).
- **Conversions.** `From`, `Into`, `TryFrom`, and the rules for `as` between numeric types.
- **Hashing and ordering.** `Ordering`, `cmp`, `Reverse<T>`, and the `Hash` interface.

## Text and bytes

- **`String` and `str`.** Building, editing, searching, splitting, and trimming text. A `str` is a view, and a `String`
  owns its text. `String + str` builds a new `String`, and a `String` compares with a `str` in either order.
- **Encodings and byte buffers.** UTF-8 checks, checked slicing, and byte buffers for binary data, and the
  byte-to-text encodings below.

### Encodings

Every encoding is in `std`, with nothing to import: hexadecimal; base64 with the standard or URL-safe alphabet, with
or without padding, lenient or canonical decoding, and MIME line wrapping; base32 (RFC 4648, "base32hex", and
Crockford's); base58 with the Bitcoin alphabet; and percent-encoding with a chosen set of bytes to escape
(`ASCII_CONTROLS`, `URL_FRAGMENT`, `URL_QUERY`, `URL_PATH`, `URL_USERINFO`, `URL_COMPONENT`, `URL_FORM`,
`URL_UNRESERVED`, `NON_ALPHANUMERIC`, or an `AsciiSet` of your own), plus the form encoding with `+` for space.
`hex_encode`, `base64_encode`, `url_encode`, and their decoders are the short names for the common cases.

```carrot
fn main() {
    let data = "any carnal pleasure".as_bytes()
    println(hex_encode(data))
    println(BASE64.encode(data))
    println(BASE64_URL_NO_PAD.encode(data))
    println(BASE32.encode(data))
    println(base58_encode(data))
    println(percent_encode("a b/c?d", URL_COMPONENT))
    println(form_encode("name=J. Doe & co"))

    let back = BASE64.decode("YW55IGNhcm5hbCBwbGVhc3VyZQ==").unwrap()
    assert_eq(back, data.to_list())
    match BASE64.decode("YW55=") {
        Result.Ok(_) => {},
        Result.Err(e) => println("error: {e}"),
    }

    // Reuse one buffer.
    let mut line = String.new()
    for chunk in ["ab", "cd"] {
        line.clear()
        hex_encode_to(chunk.as_bytes(), &mut line)
        println(line)
    }
}
```

Each encoder also has a `_to` form that appends to a `String` you pass, and each decoder one that appends to a
`List<u8>`. Hexadecimal, base64, and base32 have constant-time forms (`hex_encode_ct`, `BASE64.decode_ct`, ...) for
secrets: they read every byte the same way and report a bad one without saying where. A failed decode is a
`DecodeError` with the byte offset of the problem: an invalid character, a length or padding that cannot be whole
bytes, invalid UTF-8, or non-zero unused bits that a canonical decoder (`BASE64.with_canonical(true)`) rejects.

## Collections

- **`List<T>`** and **slices** `[T]`. Growable lists, sorting with a comparator, and read-only or mutable views. A list
  compares with `==` when its elements do, and is `Iterable`, so lazy adapters (`map`, `filter`, `fold`, `rev`, ...)
  chain directly on it without `.iter()`. Byte slices `[u8]` also provide `memchr`-backed `find_byte`, `contains_byte`,
  and `find_bytes` (with `find_byte` and `contains_byte` mirrored on `str` and `String`).
- **`Map<K, V>`** and **`Set<T>`**. Hash-based collections with entry operations and views. A map has no order.
- **`Deque<T>`** and **`PriorityHeap<T>`**. A double-ended queue and a priority queue. The priority queue is a binary
  heap (O(log n) `push` and `pop`); equal priorities come out in push order, and `iter()` walks from the highest
  priority to the lowest.
- **`Once<T>`** and **`Lazy<T, F>`**. Values computed once, on first use.
- **Collecting.** Building a `List`, `Map`, or `Set` from an iterator, and extending a collection from one.

## Iteration

`Iterable<T>`, `Iterator<T>`, and `DoubleEndedIterator<T>`, `iter()` and `into_iter()`, lazy adapters (`map`,
`filter`, `filter_map`, `flat_map`, `flatten`, `take`, `skip`, `zip`, `chain`, `enumerate`, `scan`, `fuse`, `by_ref`,
`chunks`, `chunk_by`, `unique`, `dedup`, `interleave`, `intersperse`, `merge`, `combinations`, `permutations`,
`powerset`, `with_position`, ...), consumers (`fold`, `rfold`, `reduce`, `tree_reduce`, `sorted`, `minmax`,
`k_smallest`, `k_largest`, `unzip`, `partition_map`, `into_group_map`, `counts`, `join`, `format`, `fold_while`, ...),
and helper types (`Either`, `EitherOrBoth`, `MinMaxResult`, `Position`, `FoldWhile`, `FormatDisplay`, `GroupingMap`).
`Range<T>` and `RangeInclusive<T>` are iterables too. `collect` takes an explicit target, as in `collect<List<i32>>()`.
See [closures and iterators](/guide/closures-and-iterators/).

## Errors and results

- **`Option<T>` and `Result<T, E>`.** Combinators such as `map`, `and_then`, `unwrap_or`, and `unwrap_or_default`, and the
  `?` operator. `Option<Option<T>>` has `flatten`.
- **`AnyError`, `Error`, and `context`.** `AnyError` is the dynamic error type. `Result<T>` means `Result<T, AnyError>`,
  `Error` is the interface that marks an error type, and `context` adds a message to a chain of errors.
  See [errors](/guide/errors/).

## Memory

- **`Heap<T>`.** A single owned value on the heap.
- **Allocators.** Fallible allocation, `Arena`, and allocator parameters for containers.
- **Memory helpers.** Helpers and assertions for memory, and an optimizer barrier for benchmarks. The `mem` module adds no
  `size_of` or `align_of`.

## Time, randomness, and the environment

- **Time.** Instants, durations, wall-clock time, and `sleep`.
- **Random numbers.** `Random.seeded(seed)` for a repeatable sequence, `Random.from_entropy()` for a fresh one, and
  `shuffle` for lists.
- **Paths, directories, and files.** Path manipulation, directory listing (`read_dir`, `read_dir_iter` to read
  names one at a time, or `read_dir_entries` for `DirEntry` values that carry each entry's kind without a
  `metadata` call; both iterators refill in batches under one `offload` and offer `next_batch(max)`), walking
  (`walk`, `walk_glob`, and `walk_with`, which runs your visitor — returning `WalkAction.Continue`, `.Skip` to
  prune a directory, or `.Stop` — inside the single offload, with no per-entry path allocation), metadata, and
  file handles that read and write text and bytes.
- **Environment and processes.** `env.get`, `env.set`, and the working directory, `process.exit`, and child processes.

### Glob patterns and recursive walks

Use `std.glob.Glob.new` to compile a pattern for whole paths. Patterns use `/` as the separator and
`\` to quote a literal character. `*` and `?` stay within one component, `**/` can span any number
of directories, `[a-z]` is a range, and `{ct,md}` selects an alternative. The default is
case-insensitive on Windows and case-sensitive on Linux and macOS. Set `case:` to
`GlobCase.Sensitive` or `GlobCase.Insensitive` to choose explicitly.

Use `std.fs.walk_entries` for relative paths with entry kinds, depths, and per-path errors.
The default walk sorts the paths and lists symbolic links without descending into them. Set
`max_depth` to limit traversal, `links` to skip or follow links, and `jobs` to read directories
on concurrent tasks. Following directory links can leave the root. Cycles are reported as
errors on the link path.

Enable `gitignore` to load each directory's `.gitignore`. A later rule or a matching rule in a
nearer directory takes precedence. An excluded directory is pruned. To re-include something
inside it, first include its excluded ancestors. `WalkOverride.Include` and
`WalkOverride.Exclude` take root-relative globs and take precedence over ignore files.

```carrot
use std.fs.{WalkOptions, walk_entries}
use std.glob.Glob

fn main() {
    let mut options = WalkOptions.new()
    options.gitignore = true
    options.jobs = 4
    options.pattern = Option.Some(Glob.new("**/*.{{ct,md}}").unwrap())
    for item in walk_entries(".", &options).into_iter() {
        match item.result {
            Result.Ok(_) => println(item.path),
            Result.Err(cause) => eprintln("{item.path}: {cause}"),
        }
    }
}
```

## Networking

TCP sockets and their addresses. Inside a task, socket operations wait without blocking a thread. See
[concurrency](/guide/concurrency/).

`std.net` also has pure value types for IPv4 and IPv6 addresses and CIDR prefixes: `Ipv4Addr`, `Ipv6Addr`, `IpAddr`,
`Ipv4Prefix`, `Ipv6Prefix`, and `IpPrefix`. They parse and format addresses (canonical RFC 5952 IPv6), construct
prefixes strictly or with explicit normalization, and test containment and overlap without any OS or DNS access.
`Ipv4Prefix.new(addr, len)` and `Ipv4Prefix.parse("addr/len")` reject nonzero host bits; `new_normalized` and
`parse_normalized` clear them. `IpPrefix` checks across IPv4 and IPv6 return false. See the
[standard library specification](https://github.com/RicardoMilos7/carrot/blob/main/spec/stdlib.md).

```carrot
use std.net.{IpAddr, IpPrefix, Ipv4Addr, Ipv4Prefix, Ipv6Prefix}

fn main() {
    let host = Ipv4Addr.parse("192.0.2.1").unwrap()
    let prefix = Ipv4Prefix.parse_normalized("192.0.2.1/24").unwrap()
    assert(prefix.contains(host))
    assert_eq(prefix.to_text().as_str(), "192.0.2.0/24")

    let v6 = Ipv6Prefix.parse("2001:0db8:0000:0000::/32").unwrap()
    let mixed = IpPrefix.parse("2001:db8::/32").unwrap()
    println("{}", v6)
    println("{}", mixed.contains(IpAddr.parse("2001:db8:1::1").unwrap()))
    println("{}", mixed.overlaps(IpPrefix.parse("192.0.2.128/25").unwrap()))
}
```

## Tasks, channels, and shared state

- **Tasks and threads.** Use `task.spawn` and `task.scope` to run work on the task pool, and `task.workers` to
  read the worker count. `task.spawn_with_stack` and `Scope.spawn_with_stack` set the stack reservation for one task.
  `task.yield_if_needed` gives a queued task a turn when one is ready. For blocking work, use `thread.spawn`,
  `thread.scope`, `thread.pool` (`ThreadPool` with `submit`, `scope`, `map`, `for_each`), `thread.ThreadLocal<T>`, and
  `thread.available_parallelism`. Both `JoinHandle` and `Thread` support `join`, `try_join`, and `join_timeout`.
  See [concurrency](/guide/concurrency/).
- **Channels.** `Channel<T>` with `send`, `recv`, timed receives, and `select` over several channels.
- **Deadlines and cancellation.** `task.with_timeout`, `task.with_deadline`, `task.CancellationToken`,
  and `task.scope_with_token`. `time.Delay` and `time.Interval` schedule monotonic timers.
- **Concurrency utilities.** `concurrency.TaskGroup`, `WorkerPool`, `Semaphore`, `Barrier`, `OnceCell`,
  `Broadcast`, `Watch`, `TokenBucket`, and `RetryPolicy`. See [concurrency](/guide/concurrency/).
- **Parallel iteration.** `par_iter()`, `par_iter_mut()`, `par_into_iter()`, `par_range()`, and `par_producer()` start
  pipelines on the task pool. Use `on_threads(workers)` for blocking work. Pipelines support `flat_map`, fallible
  consumers, and `collect_into()` for `Map` and `Set`. Lists also have stable `par_sort`, `par_sort_by`, and
  `par_sort_by_key` methods. See [parallel iteration](/guide/concurrency/#parallel-iteration).
- **Shared state.** `Send` and `Sync`, atomics, `Mutex<T>`, `RwLock<T>`, and `Shared<T>`.

## Serialization

The serialization framework (`std.serialize`): `Serialize` and `Deserialize`, derives for structs and enums, and the
format-side serializers. The `json` and `toml` official packages build on it. See
[packages and modules](/guide/packages-and-modules/). For unknown-shape JSON, `json.Document` and `json.Value` provide
a bounded owned tree with exact number text and read-only RFC 6901 pointers; see [working with JSON](/guide/json/).

Derived `Serialize` and `Deserialize` impls read annotations from `std.serialize`:

- **Containers (`struct`, `enum`).** `#[rename]`, `#[rename_serialize]`, `#[rename_deserialize]`, `#[rename_all]`
  (`lowercase`, `UPPERCASE`, `PascalCase`, `camelCase`, `snake_case`, `SCREAMING_SNAKE_CASE`, `kebab-case`,
  `SCREAMING-KEBAB-CASE`), `#[rename_all_fields]`, `#[deny_unknown_fields]`, `#[default]`, `#[tag]`, `#[content]`,
  `#[untagged]`, `#[transparent]`, `#[from]`, `#[try_from]`, `#[into]`, `#[expecting]`, `#[bound]`,
  `#[bound_serialize]`, `#[bound_deserialize]`, `#[variant_identifier]`, `#[field_identifier]`.
- **Fields.** `#[rename]`, `#[rename_serialize]`, `#[rename_deserialize]`, `#[alias]` (repeatable), `#[default]`,
  `#[skip]`, `#[skip_serializing]`, `#[skip_deserializing]`, `#[skip_serializing_if]`, `#[flatten]`,
  `#[serialize_with]`, `#[deserialize_with]`, `#[with]`, `#[getter]`, `#[bound]`.
- **Variants.** `#[rename]`, `#[rename_serialize]`, `#[rename_deserialize]`, `#[rename_all]`, `#[alias]`, `#[skip]`,
  `#[skip_serializing]`, `#[skip_deserializing]`, `#[other]`, `#[untagged]`, `#[serialize_with]`,
  `#[deserialize_with]`, `#[with]`.

## The C bridge

`extern "C"` declarations, `CPtr<T>` for raw pointers at the boundary, and `CString` and `CStr` for C strings. Every call
to a C function is `unsafe`. See [coming from C and C++](/coming-from/c-and-cpp/).

## Terminal helpers

For command-line programs that do not need the full [tui](/guide/tui/) library, the `console` official package provides
ANSI styles (`Style`, `Color`), `NO_COLOR`/`CLICOLOR_FORCE` color selection, terminal width and tty checks, Unicode
width and truncation (`width`, `truncate`), progress bars and spinners that redraw from a task (`ProgressBar`,
`Spinner`, `MultiProgress`), interactive prompts (`confirm`, `input`, `input_with_default`, `password`, `select`,
`multi_select`), and box-drawing tables (`Table`). The [console specification](https://github.com/RicardoMilos7/carrot/blob/main/spec/console.md)
and [`docs/packages/console.md`](https://github.com/RicardoMilos7/carrot/blob/main/docs/packages/console.md) list every
item.

```carrot
use console.{Alignment, Color, ProgressBar, Style, Table}

fn main() {
    let mut table = Table.new()
    table.header(List<String>.from(["Name".to_string(), "Size".to_string()]))
    table.row(List<String>.from(["wide界".to_string(), "12".to_string()]))
    table.align(1, Alignment.Right)
    Style.new().bold().fg(Color.Cyan).println(table.render())

    let bar = ProgressBar.new(4, "jobs")
    bar.set_width(12)
    bar.inc(2)
    println("{}", bar.render())
}
```

Progress redraws go to standard error, so data on standard output stays usable in pipelines. Prompt input reads
standard input; `password` turns terminal echo off and restores it before returning.

## Official packages

Some libraries ship with the compiler. A `use` line loads one, with no entry in `carrot.toml`: `use json`. The official
packages are `json`, `bincode`, `toml`, `csv`, `yaml`, `xml`, `ini`, `dotenv`, `charset`, `config`, `datetime`, `log`, `metrics`, `msgpack`, `cbor`, `protobuf`, `http`, `proxy`, `tls`, `websocket`, `url`, `mime`, `checksum`, `console`, `jwt`, `oauth`, `semver`, `dns`, `regex`, `parser`, `crypto`, `x509`, `args`, `math`, `bignum`, `rand`, `uuid`, `watch`, `collections`, `compress`, `archive`, `tempfile`, `mmap`, `filelock`, `html`, `markdown`, `template`, `images`, `graphics`, `audio`, `tui`, `window`, `subprocess`, platform bindings (`linux`, `macos`, `windows`), and the database packages `db`, `sqlite`, `postgres`, `mysql`, `mssql`, `redis`, and `mongodb`. Their specifications are in the repository:
[packages](https://github.com/RicardoMilos7/carrot/blob/main/spec/packages.md),
[http](https://github.com/RicardoMilos7/carrot/blob/main/spec/http-client.md),
[crypto](https://github.com/RicardoMilos7/carrot/blob/main/spec/crypto.md),
[x509](https://github.com/RicardoMilos7/carrot/blob/main/spec/x509.md),
[args](https://github.com/RicardoMilos7/carrot/blob/main/spec/args.md),
[math](https://github.com/RicardoMilos7/carrot/blob/main/spec/math.md),
[bignum](https://github.com/RicardoMilos7/carrot/blob/main/spec/bignum.md),
[compress](https://github.com/RicardoMilos7/carrot/blob/main/spec/compress.md),
[archive](https://github.com/RicardoMilos7/carrot/blob/main/spec/archive.md),
[tempfile](https://github.com/RicardoMilos7/carrot/blob/main/spec/tempfile.md),
[mmap](https://github.com/RicardoMilos7/carrot/blob/main/spec/mmap.md),
[filelock](https://github.com/RicardoMilos7/carrot/blob/main/spec/filelock.md),
[html](https://github.com/RicardoMilos7/carrot/blob/main/spec/html.md),
[markdown](https://github.com/RicardoMilos7/carrot/blob/main/spec/markdown.md),
[template](https://github.com/RicardoMilos7/carrot/blob/main/spec/template.md),
[url](https://github.com/RicardoMilos7/carrot/blob/main/spec/url.md),
[mime](https://github.com/RicardoMilos7/carrot/blob/main/spec/mime.md),
[checksum](https://github.com/RicardoMilos7/carrot/blob/main/spec/checksum.md),
[console](https://github.com/RicardoMilos7/carrot/blob/main/spec/console.md),
[semver](https://github.com/RicardoMilos7/carrot/blob/main/spec/semver.md),
[dns](https://github.com/RicardoMilos7/carrot/blob/main/spec/dns.md),
[jwt](https://github.com/RicardoMilos7/carrot/blob/main/spec/jwt.md),
[oauth](https://github.com/RicardoMilos7/carrot/blob/main/spec/oauth.md),
[proxy](https://github.com/RicardoMilos7/carrot/blob/main/spec/proxy.md),
[graphics](https://github.com/RicardoMilos7/carrot/blob/main/spec/graphics.md),
[metrics](https://github.com/RicardoMilos7/carrot/blob/main/spec/metrics.md),
[window](https://github.com/RicardoMilos7/carrot/blob/main/spec/window.md),
[databases](https://github.com/RicardoMilos7/carrot/blob/main/spec/databases.md), and
[tls](https://github.com/RicardoMilos7/carrot/blob/main/spec/tls.md).

Use [dns](/guide/dns/) for DNS messages, `/etc/resolv.conf`, caching, UDP/TCP, DNS over TLS and HTTPS, and Happy Eyeballs ordering.

Use [metrics](/guide/metrics/) for counters, gauges, histograms, Prometheus exposition, OTLP export, and process metrics.

Use [subprocess](/guide/subprocess/) for native pipelines, task-friendly child I/O, process deadlines, and PTYs.

Use [graphics](/guide/graphics/) to draw anti-aliased paths, strokes, gradients, and SVG documents into images.

Use [audio](/guide/audio/) to mix signed PCM16, read and write WAVE bytes, and seek or loop a clip in memory.

For exact fractions and arbitrary-precision integer and decimal calculations, see the [bignum guide](/guide/bignum/).

Use [tui](/guide/tui/) for interactive terminal applications. The [package specification](https://github.com/RicardoMilos7/carrot/blob/main/spec/tui.md) describes the layout, rendering and event rules.

### CSV from files and pipes

`csv.from_str` and `csv.Reader` start from the whole text. For a large file or a pipe, use `csv.StreamReader` over any
`Read`: it keeps one chunk of the source and the record being collected, so memory follows the largest record, not the
input. The rules are `Reader`'s (quoting, `\n`, `\r\n`, and lone `\r` line endings, blank lines, a byte order mark,
header names, typed and raw records, and the line and column of an error); the chunk size never changes the records.

A field, a record, and the number of fields each have a limit, checked before the reader holds one more byte
(`set_limits`; the defaults are 1 MiB, 4 MiB, and 10,000). A read returns `Result<Option<T>, csv.StreamError>`: `None` is
the end of the input, `StreamError.Data` is text that is not valid CSV, not UTF-8, or does not fit the type,
`StreamError.Limit` is a limit exceeded, and `StreamError.Io` is the source failing. After a syntax, UTF-8, or limit
error the input ends.

```carrot
use csv
use csv.{StreamError, StreamReader}

struct Sale: Deserialize {
    item: String
    qty: u32
}

fn main() {
    let source = Cursor.from_text("item,qty\nInk,12\n\"Pen, blue\",3\n")
    let mut reader = StreamReader.new(source)
    reader.set_limits(1024, 4096, 16)
    let mut total: u32 = 0
    loop {
        match reader.read<Sale>() {
            Result.Ok(Option.Some(sale)) => {
                println("{}: {}", sale.item, sale.qty)
                total = total + sale.qty
            }
            Result.Ok(Option.None) => break,
            Result.Err(StreamError.Io(e)) => {
                println("cannot read: {}", e)
                break
            }
            Result.Err(e) => {
                println("bad input: {}", e)
                break
            }
        }
    }
    println("total {}", total)
}
```

The package README has the full rules: [csv](https://github.com/RicardoMilos7/carrot/blob/main/packages/csv/README.md).

### Parsing text and binary data

Use [`parser`](https://github.com/RicardoMilos7/carrot/blob/main/spec/parser.md) to
combine small parsers. `Input.text` and `Input.bytes` copy their input. Pass
`true` for a complete buffer. Spans count bytes, so the two characters in
`é!` occupy three bytes.

```carrot
use parser.{Input, Outcome}

fn main() {
    let mut input = Input.text("é!", true)
    match input.literal("é!") {
        Outcome.Match(_, span) => println("{}..{}", span.start, span.end),
        Outcome.Failed(err) => println("mismatch at {}", err.span.start),
        Outcome.Incomplete(_) => println("need more input"),
    }
}
```

For a stream, start with `false`. On `Incomplete`, append another chunk with
`append_text` or `append_bytes` and retry. Call `finish()` before the last retry.
The buffer retains all chunks. Use `end()` to reject trailing input.

Combine parsers with `sequence`, `choice`, `repeat`, `separated` and `optional`.
Use `map` to transform a result or `recognize` to keep its span. When alternatives
fail at the same farthest byte, `err.expected` lists the distinct expectations.
Use `recover` to resume at a delimiter after a failure. For expression grammars,
implement `PrattGrammar` and give each infix operator left and right binding powers.

C interoperability includes typed function pointers, by-value C records, unions, packed layouts,
foreign-thread callbacks, and `std.dylib.Library`. See [the C bridge guide](../../guide/c-bridge/).
