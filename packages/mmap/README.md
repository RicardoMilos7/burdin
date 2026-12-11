# `mmap`

Memory-mapped files (issue #594). It is an official package: use it with `use mmap`; no `burdin.toml` entry is
needed. The behavior is `spec/mmap.md`.

## Usage

```burdin
use mmap.{Mmap, MmapMut}

fn main() {
    fs.write("data.bin", "hello".as_bytes()).unwrap()

    // Read through a view that borrows the map, so it cannot outlive it.
    let map = Mmap.open("data.bin").unwrap()
    println("{} bytes, starts with {}", map.len(), map[0])

    // Writes through a writable map change the file.
    let mut writable = MmapMut.open("data.bin").unwrap()
    writable[0] = 106
    writable.flush().unwrap()
}
```

## Features

- `Mmap` (read-only) and `MmapMut` (read-write and shared with the file, or anonymous memory).
- `as_slice(): [u8]` and indexing read the bytes; indexing, `write_at`, and `fill` write them; `flush` writes them back.
- The borrow rules tie every view to its map: a view cannot outlive the map, and the map cannot be dropped or
  written while a view is live.

A mapped file that another process truncates makes a later access of the lost pages end the process (`SIGBUS` on
Linux, `panic: invalid memory access` on macOS); Windows refuses the truncation instead (`spec/mmap.md`, MM5). The `filelock` package can guard
a map against such changes.
