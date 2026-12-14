# The `mmap` package: memory-mapped files

This file is the behavior of the `mmap` official package: read-only and read-write memory maps (issue #594). It is
an ordinary Carrot package in `packages/mmap`, reached with `use mmap` and no manifest entry (`packages.md`, PKG15).
It calls the operating system directly through `extern "C"` (`stdlib.md`, "C bridge"), behind compile-time `if
target.os == ...` branches (`const-eval.md`, CE4), so each target references only its own system's symbols.

```
struct Mmap : Index<u8>, Send, Sync, Drop {
    fn open(path: str): Result<Mmap, IoError>
    fn len(&self): usize
    fn is_empty(&self): bool
    fn as_slice(&self): [u8]
    fn to_list(&self): List<u8>
}

struct MmapMut : Index<u8>, IndexMut<u8>, Send, Sync, Drop {
    fn open(path: str): Result<MmapMut, IoError>
    fn anonymous(len: usize): Result<MmapMut, IoError>
    fn len(&self): usize
    fn is_empty(&self): bool
    fn as_slice(&self): [u8]
    fn to_list(&self): List<u8>
    fn write_at(&mut self, offset: usize, data: [u8])
    fn fill(&mut self, value: u8)
    fn flush(&self): Result<(), IoError>
}
```

Every failure is an `IoError` (`errors.md`, ERR10): `Read` or `Write` with the path, the portable kind, and the
operating system's code (`errno` on Linux and macOS, the Win32 code on Windows).

## Rules

- **MM1. Read-only maps.** `Mmap.open(path)` opens the file, maps all of it shared and read-only (`mmap` with
  `PROT_READ` and `MAP_SHARED`; `CreateFileMappingA` with `PAGE_READONLY` and `MapViewOfFile` with `FILE_MAP_READ`),
  and closes the file again: the map keeps the bytes reachable without a descriptor. Its length is the file's length
  when it was mapped. An empty file gives an empty map that maps nothing (neither system maps zero bytes).
- **MM2. Writable maps.** `MmapMut.open(path)` maps an existing file read-write and shared, so writes to the map
  change the file; `flush` writes the changed pages back and waits (`msync(MS_SYNC)`, `FlushViewOfFile`).
  `MmapMut.anonymous(len)` maps `len` zeroed bytes that no file backs and no other process sees. Bytes are written by
  indexing (`IndexMut<u8>`), `write_at`, and `fill`; an index or range past the end panics.
- **MM3. Views are tied to the map.** `as_slice(&self): [u8]` returns a view that borrows the map, exactly like
  `List.as_slice` (`memory-rules.md`, RT5, RF2). The checker therefore rejects returning a view of a local map
  (E0122), dropping the map while a view is live (E0111), and writing a `MmapMut` while a read view of it is live
  (E0111). `Drop` unmaps (`munmap`, `UnmapViewOfFile`), and no view can reach that point.
- **MM4. Sharing.** `Mmap` and `MmapMut` are `Send` and `Sync`: a map is an address range, not a handle bound to
  a thread, and `MmapMut` is written only through `&mut self`.
- **MM5. Truncation by another process (decision).** A shared map shows the file as it is now, and the
  operating system cannot keep pages that are no longer part of the file. When another process (or another handle of
  this one) shrinks a mapped file, a read or write of a mapped page that is now past the end of the file faults with
  `SIGBUS` on Linux and macOS. Nothing is read, so no stale or foreign byte ever reaches the program, but the fault
  cannot be turned into an `IoError`: it happens at an ordinary memory access, not at a call. The process ends:
  - on Linux, with the signal itself (`SIGBUS`; the runtime's stack-overflow handler covers only `SIGSEGV` there);
  - on macOS, with `panic: invalid memory access` on standard error and exit status 134, because the runtime's
    stack-overflow handler also takes `SIGBUS` there (macOS reports a guard-page access as `SIGBUS`) and reports any
    fault that is not a stack overflow that way.

  On Windows the truncation itself fails while a view of the file exists (`ERROR_USER_MAPPED_FILE`, reported by the
  truncating call), so a map never faults. The package installs no handler of its own: recovering would need a
  non-local exit from a signal handler, which Carrot does not have, and a handler would change the behavior of every
  other fault in the program. A program that maps files other processes may change protects them with a
  `filelock.FileLock` (`filelock.md`): `LockMode.Shared` around the map and `Exclusive` around the change. Another
  way is to map a private copy. `carrot_test_driver check_mmap` checks all three behaviors.

## Tests

| Rule | Tests |
| --- | --- |
| MM1 | `packages/mmap/src/tests.ct` (`mmap reads the file`, `mmap of an empty file is empty`, `mmap of a missing file is not found`), `carrot_test_driver check_mmap` (`map`: FNV-1a of `tests/mmap/sample.bin`) |
| MM2 | `packages/mmap/src/tests.ct` (`writable maps change the file`, `anonymous maps are zeroed and writable`, ...), `carrot_test_driver check_mmap` (`mapmut`) |
| MM3 | `tests/mmap/view_outlives_map.ct` (E0122), `tests/mmap/drop_while_viewed.ct` (E0111), `tests/mmap/write_while_viewed.ct` (E0111), the `compile_fail` doc tests of `Mmap` and `MmapMut` |
| MM5 | `carrot_test_driver check_mmap` (`truncate`: `SIGBUS` on Linux, `panic: invalid memory access` on macOS, a refused truncation on Windows) |

`target/carrot_test_driver check_mmap` runs them all; CI runs it on Linux, macOS, and Windows.
