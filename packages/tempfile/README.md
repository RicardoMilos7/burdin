# `tempfile`

Secure temporary files and directories (issue #594). It is an official package: use it with `use tempfile`; no
`carrot.toml` entry is needed. The behavior is `spec/tempfile.md`.

## Usage

```carrot
use tempfile.{TempDir, TempFile}

fn main() {
    // Write a new version of a file beside it, then swap it in with one atomic rename.
    let mut next = TempFile.new_in(".").unwrap()
    next.write("theme = \"dark\"\n".as_bytes()).unwrap()
    next.sync_all().unwrap()
    next.persist("settings.toml").unwrap()

    // A scratch directory, removed with everything in it when `scratch` is dropped.
    let scratch = TempDir.new().unwrap()
    fs.write(scratch.join("notes.txt").as_str(), "draft".as_bytes()).unwrap()
}
```

## Features

- `TempFile` and `TempDir` with unique random names, exclusive creation, mode `0600`/`0700` on Linux and macOS, and
  removal on drop; `keep` and `close`.
- `TempFile` is a `Read`, `Write`, and `Seek`, with `sync_all` and `set_len`.
- `TempFile.persist` renames over the target in one step; `persist_noclobber` refuses an existing target atomically.
- `persist_noclobber_closed` syncs and closes before publishing at an unused name, without reopening the result.
- `TempOptions` sets the prefix, suffix, and name length; `temp_dir()` is the default directory.
