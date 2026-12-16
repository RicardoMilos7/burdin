# Subprocesses

Issue [#596](https://github.com/RicardoMilos7/carrot/issues/596). The official
`subprocess` package uses the std command launcher and works on Linux, macOS,
and Windows.

**SP1. Commands.** A command starts an executable directly and takes arguments
individually. The builder controls the environment, working directory, and
each standard stream. Streams can inherit, use the null device, connect to a
pipe, or open a file. Input files are opened read-only. Output and error files
are created or truncated before launch. Relative redirection paths are
resolved in the parent directory.

**SP2. Pipes and waiting.** Pipe reads append bytes and report the count,
including zero at EOF. Process waits and pipe reads yield a task worker when
they would otherwise block. Capture closes piped stdin before collecting both
output streams. A timed-out process wait or capture terminates the child's
process tree and reaps the direct child. Exit statuses retain platform exit
codes and Unix termination signals.

**SP3. Pipelines.** The `|` operator joins pipelines in order. Each connection
is a native pipe from the left command's stdout to the right command's stdin.
The parent releases those ends as the children start. The last stdout is piped
by default. The caller owns the children in source order and can inspect each
status. If a launch fails, already-started children are cleaned up.

**SP4. Process control.** The Unix launcher creates a separate session for each
child and sends signals to its process group. Windows attaches each child to a
job at creation and can send Ctrl+Break to a group sharing the caller's console.
Descendants that explicitly leave a Unix process group are outside that group's
scope. On drop, an unfinished child is killed and reaped.

**SP5. Pseudo-terminals.** A PTY connects all three standard streams to a
terminal and reports one output byte stream. Linux and macOS use a controlling
terminal from `std.pty`. Windows uses ConPTY, available from Windows 10 version
1809. A PTY can be resized using character-cell dimensions. Its byte stream
includes terminal control sequences.

**SP6. Inheritance during launch.** Independent `subprocess.Command` and
`std.process.Command` launches inherit only their selected pipe ends. Unix
descriptors are marked close-on-exec before a Command or PTY launch can fork.
On Windows both command builders use an explicit handle list whenever they
inherit redirected streams.


## Verification

`tests/s3_subprocess/lifecycle` starts the same executable in fixture modes for
binary stdin and stdout, separate stderr capture, environment and working
directory, three pipeline stages, single-worker task progress, descendant
termination, pipe EOF across overlapping children, and a resizable interactive
terminal. The Windows fixture also checks that a redirected command leaves an
unrelated inheritable pipe handle in the parent. CI runs
`target/carrot_test_driver s3_subprocess` and
`target/carrot_test_driver --release s3_subprocess` as part of conformance on all
three platforms.
