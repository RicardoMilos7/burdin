---
title: Subprocesses and terminals
description: Start commands, connect native pipes, set deadlines, and run terminal applications inside a PTY.
---

Import `subprocess` to configure commands, pipeline stages, and terminal sessions.
Each argument is passed directly to the executable. The builder also controls the
child's environment, working directory, and three standard streams.

```carrot
use subprocess.{Command, Stdio}
use std.time.Duration

fn main(): Result<()> {
    let mut cmd = Command.new(if target.os == Os.Windows { "cmd" } else { "sh" })
    cmd.arg(if target.os == Os.Windows { "/c" } else { "-c" })
    cmd.arg("echo hello")
    cmd.stdin(Stdio.Null)
    cmd.stdout(Stdio.Pipe)
    cmd.stderr(Stdio.Pipe)
    let mut child = cmd.spawn()?
    let output = child.capture(Duration.from_secs(5))?
    assert(output.status.success())
    print(String.from_utf8_lossy(output.stdout.as_slice()))
    Result.Ok(())
}
```

Streams inherit by default. Use `Stdio.File(path)` to read stdin from a file or
write stdout or stderr to a file. Output files are created or truncated at
launch. Relative redirection paths are resolved before applying the child's
working directory.

`capture` drains both output pipes together. For incremental access, take the
streams with `child.stdin()`, `child.stdout()`, or `child.stderr()`. Dropping
the stdin writer sends EOF. Reads and waits park the task between checks, so
other work can run on its worker. Pipe writes can block while the child consumes
input.

## Pipelines

Join stages using `|`. The last stage defaults to piped stdout. Each stage's
standard error stays independent, and the returned children are in command
order. Independent commands started through `subprocess.Command` or
`std.process.Command` receive only their own pipe ends, so they cannot keep
another child's pipe open.

```carrot
use subprocess.Command

fn pipeline(first: Command, second: Command, third: Command): subprocess.Pipeline {
    first.pipeline() | second.pipeline() | third.pipeline()
}
```

Read piped output before waiting on a stage that may fill a pipe. Each child
reports its own status. `wait_timeout` and `capture` kill and reap the child on
deadline expiry. On Unix they signal its process group, and on Windows they
terminate its job. A descendant that leaves a Unix process group can survive
that group's termination. Use `child.signal(number)` for Unix signals and
`child.interrupt()` for SIGINT on Unix or Ctrl+Break on Windows. The Windows
caller and child must share a console for Ctrl+Break.

## Pseudo-terminals

Call `spawn_pty(cols, rows)` to connect a command to a terminal. The PTY
combines standard output and standard error into a byte stream that can carry
terminal escape sequences. Use `read` and `write` for terminal I/O and
`resize` to change the character-cell dimensions. On Windows this uses ConPTY,
which is available from Windows 10 version 1809.
