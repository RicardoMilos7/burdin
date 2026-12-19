# The `tempfile` package: temporary files and directories

This file is the behavior of the `tempfile` official package: secure temporary files and directories, and persisting
a file by an atomic rename (issue #594). It is an ordinary Carrot package in `packages/tempfile`, reached with `use
tempfile` and no manifest entry (`packages.md`, PKG15). It calls the operating system directly through `extern "C"`
(`stdlib.md`, "C bridge"), behind compile-time `if target.os == ...` branches (`const-eval.md`, CE4), so each target
references only its own system's symbols.

```
fn temp_dir(): String

struct TempOptions : Clone, Debug {
    fn new(): TempOptions                      // prefix ".tmp", no suffix, 12 random characters
    fn prefix(&mut self, text: str)
    fn suffix(&mut self, text: str)
    fn random_len(&mut self, n: usize)
    fn file(&self): Result<TempFile, IoError>
    fn file_in(&self, dir: str): Result<TempFile, IoError>
    fn dir(&self): Result<TempDir, IoError>
    fn dir_in(&self, dir: str): Result<TempDir, IoError>
}

struct TempFile : Read, Write, Seek, Drop {
    fn new(): Result<TempFile, IoError>
    fn new_in(dir: str): Result<TempFile, IoError>
    fn path(&self): str
    fn sync_all(&self): Result<(), IoError>
    fn set_len(&mut self, size: u64): Result<(), IoError>
    fn persist(&mut self, to: str): Result<(), IoError>
    fn persist_closed(self, to: str): Result<(), IoError>
    fn persist_noclobber(&mut self, to: str): Result<(), IoError>
    fn keep(self): String
    fn close(self): Result<(), IoError>
}

struct TempDir : Drop {
    fn new(): Result<TempDir, IoError>
    fn new_in(dir: str): Result<TempDir, IoError>
    fn path(&self): str
    fn join(&self, name: str): String
    fn keep(self): String
    fn close(self): Result<(), IoError>
}
```

Every failure is an `IoError` (`errors.md`, ERR10): `Read` or `Write` with the path, the portable kind, and the
operating system's code (`errno` on Linux and macOS, the Win32 code on Windows). Options that cannot make a safe name
are `IoError.InvalidInput`.

## Rules

- **TMP1. Names.** A temporary name is `prefix`, then `random_len` characters drawn from `a-z0-9` with the
  operating system's entropy (`Random.from_entropy`), then `suffix`, joined to the directory with `Path.join`. A
  prefix or suffix holding `/`, `\`, or a NUL byte, and a `random_len` below 6, are `IoError.InvalidInput`: a name
  never leaves its directory. A name that exists already is retried with new random characters, up to 64 times; then
  the last `AlreadyExists` error is reported. Every other error is reported at once. `temp_dir()` is `TMPDIR` on
  Linux and macOS, else `/tmp`; on Windows `TMP`, then `TEMP`, then `USERPROFILE`, else `C:\Windows\Temp`, the order
  `GetTempPath` uses. An empty variable counts as unset.
- **TMP2. Files are created exclusively and privately.** A temporary file is created by one `open` with
  `O_CREAT | O_EXCL`, so it is never a file (or a symbolic link) that was there before, and opened for reading and
  writing. On Linux and macOS its mode is `0600` (owner read and write; the umask can only remove bits) and the
  descriptor is close-on-exec. On Windows the C runtime creates it with `_S_IREAD | _S_IWRITE` in binary mode, and
  the per-user temporary directory's access list keeps other users out.
- **TMP3. Directories are private.** A temporary directory is created by one `mkdir` with mode `0700` on Linux and
  macOS (`_wmkdir` on Windows), which fails when the name exists, so the directory is always new and empty.
- **TMP4. Removal on drop.** Dropping a `TempFile` closes it and removes it; dropping a `TempDir` removes it and
  everything in it. A failure there is discarded, as `Drop` cannot report it: `close` does the same work and reports
  it. `keep` closes the file (or forgets the directory) and leaves it on disk, returning its path. On Windows a file
  cannot be removed while it is mapped (`mmap.md`), so drop a map of a temporary file before the file.
- **TMP5. Persisting by atomic rename.** `persist(to)` gives the file the name `to` by one rename that replaces a
  file already there (`rename`, `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING`): a reader of `to` sees the old file or
  the whole new one, never a mix. `persist_noclobber(to)` fails with `AlreadyExists` when `to` exists, in the same
  atomic step (`renameat2` with `RENAME_NOREPLACE` on Linux, `renamex_np` with `RENAME_EXCL` on macOS, `MoveFileExW`
  without replacement on Windows), so two processes persisting to one name cannot both succeed. On success the
  `TempFile` names `to`, stays open at the same position, and is no longer removed on drop. A failed rename leaves the
  source and destination names unchanged. A rename does not cross file systems: create the file with `new_in` beside
  its final place. A rename makes no data durable by itself; `sync_all` before `persist` does. On Windows the CRT
  descriptor is closed before the move and reopened under the name the file has afterward. A failed reopen after
  a successful move is an error, but the destination already contains the complete file. Test the result and check
  the path before retrying a write. If the move itself failed, its error takes priority over a failed reopen.
  `persist_closed(to)` instead consumes the file, rejects empty/NUL destinations, synchronizes its contents, closes
  the descriptor and then attempts one replacing rename. It does not reopen the destination or report an error
  after the rename has succeeded. If sync, close, or rename fails, the previous destination is unchanged and the
  normal drop cleanup for the temporary pathname applies. Syncing contents alone does not make the destination
  directory entry durable after power loss. `persist_noclobber_closed(to)` has the same consuming sync/close
  contract, but atomically refuses a destination that already exists. `TempDir.persist_noclobber(to)` moves the
  whole directory to a new name (without replacing even an empty directory); callers close their payload files
  before publication. It does not sync contents or directories.
- **TMP6. I/O.** `TempFile` is a `Read`, `Write`, and `Seek` over the unbuffered descriptor (`rw.ct`), like
  `fs.File`; `sync_all` and `set_len` behave as `File`'s do.

### UTF-8 settings paths on Windows

Create the settings directory with `fs.create_dir_all`, read with
`fs.read` or `fs.File.open`, and create the temporary file in that same
directory. These operations, all persist variants, and single-file cleanup
use checked UTF-8 to UTF-16 conversion and the Win32 wide-path APIs. A name
with an embedded NUL fails rather than acting on its prefix. Descriptor I/O
remains binary, and synchronization still happens before the atomic move.
The code does not depend on the user's active ANSI code page or fall back to a
different directory. The text calls `read_to_string` and `write_file` take the
same paths. This does not change directory enumeration.

## Tests

| Rule | Tests |
| --- | --- |
| TMP1 | `packages/tempfile/src/tests.ct` (`temp names are unique and follow the options`, `bad options are invalid input`, `temp_dir is a directory`) |
| TMP2, TMP3 | `carrot_test_driver check_tempfile` (`keep`: modes `0600` and `0700`), `packages/tempfile/src/tests.ct` (`a temp file in a missing directory is not found`) |
| TMP4 | `packages/tempfile/src/tests.ct` (`... is removed on drop`, `keep leaves the file and close removes it`, `temp dir keep and close`), `carrot_test_driver check_tempfile` (`drop`) |
| TMP5 | `packages/tempfile/src/tests.ct` (`persist renames atomically ...`, `persist_noclobber refuses an existing name`), `carrot_test_driver check_tempfile` (`persist` of `tests/tempfile/sample.txt`) |
| TMP6 | `packages/tempfile/src/tests.ct` (`a temp file round-trips its bytes ...`, `set_len truncates and extends`) |

`target/carrot_test_driver check_tempfile` runs them all; CI runs it on Linux, macOS, and Windows.

Run `carrot test packages/tempfile --lib "Windows settings transaction"` on
Windows to exercise nested directories and filenames containing BMP and
supplementary characters, existing-destination replacement, no-clobber,
invalid-path rejection and cleanup. A Windows cross-build does not run
this filesystem check.
