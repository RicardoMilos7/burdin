# subprocess

Rich subprocess management with stream redirection, native pipelines, task-friendly waits and reads, process-tree timeouts, Unix signals, Windows Ctrl+Break, and resizable pseudo-terminals (issue #596; `spec/subprocess.md`).

Version `0.1.0`. Use it with `use subprocess`; it is an official package, so `carrot.toml` needs no entry for it. The package's own guide is [`packages/subprocess/README.md`](../../packages/subprocess/README.md).

## Requirements

Nothing beyond the compiler. On Windows, `spawn_pty` uses ConPTY (Windows 10 version 1809 or newer).

## Worked example

Builds a command, redirects its output, and joins stages into a pipeline.

```carrot
use subprocess.Command

fn pipeline(first: Command, second: Command): subprocess.Pipeline {
    first.pipeline() | second.pipeline()
}
```

## Surface

Every public item and public method, in source order. Names are shown as `carrot doc` shows them: an item is `module.Name`, and the package root re-exports them (`use subprocess.{Command, Pipeline, Child, Pty, Stdio, ExitStatus, Output, PipeReader, PipeWriter}`).

| Item | Signature | Summary |
| --- | --- | --- |
| `child.ExitStatus` | `struct ExitStatus : Copy, Clone, Eq, Debug` | The exit status of a finished child process. |
| `child.ExitStatus.success` | `fn success(&self): bool` | True when the process exited with status code 0 and no terminating signal. |
| `child.Output` | `struct Output` | The status and captured standard output and error of a finished child. |
| `child.PipeReader` | `struct PipeReader` | A readable pipe end connected to a child's stdout or stderr. |
| `child.PipeReader.read` | `fn read(&mut self, out: &mut List<u8>, max: usize, timeout: Duration): Result<usize, IoError>` | Reads up to `max` bytes from the pipe, parking the task until bytes arrive, EOF, or `timeout`. |
| `child.PipeWriter` | `struct PipeWriter` | A writable pipe end connected to a child's stdin. |
| `child.PipeWriter.write` | `fn write(&mut self, data: [u8]): Result<(), IoError>` | Writes all bytes in `data` to the child's stdin pipe. |
| `child.Child` | `struct Child` | A running or finished child process. |
| `child.Child.id` | `fn id(&self): i32` | The operating-system process identifier. |
| `child.Child.stdin` | `fn stdin(&mut self): Option<PipeWriter>` | Takes the child's piped stdin writer, if configured. |
| `child.Child.stdout` | `fn stdout(&mut self): Option<PipeReader>` | Takes the child's piped stdout reader, if configured. |
| `child.Child.stderr` | `fn stderr(&mut self): Option<PipeReader>` | Takes the child's piped stderr reader, if configured. |
| `child.Child.try_wait` | `fn try_wait(&mut self): Result<Option<ExitStatus>, IoError>` | Returns the exit status without blocking if the child has already exited. |
| `child.Child.wait` | `fn wait(&mut self): Result<ExitStatus, IoError>` | Waits for the child to exit, parking the task between checks. |
| `child.Child.wait_timeout` | `fn wait_timeout(&mut self, timeout: Duration): Result<ExitStatus, IoError>` | Waits up to `timeout` for the child to exit, killing and reaping its process tree on expiry. |
| `child.Child.capture` | `fn capture(&mut self, timeout: Duration): Result<Output, IoError>` | Drains stdout and stderr together and waits up to `timeout`, killing the process tree on expiry. |
| `child.Child.signal` | `fn signal(&self, number: i32): Result<(), IoError>` | Sends a Unix signal to the child's process group. |
| `child.Child.interrupt` | `fn interrupt(&self): Result<(), IoError>` | Sends SIGINT on Unix or Ctrl+Break on Windows. |
| `child.Child.kill` | `fn kill(&self): Result<(), IoError>` | Terminates the child and its process tree. |
| `command.Stdio` | `enum Stdio : Clone` | How a child's standard stream is connected (`Inherit`, `Piped`, `Null`). |
| `command.Command` | `struct Command : Clone` | Builder for configuring and launching a child process or PTY. |
| `command.Command.new` | `fn new(program: str): Command` | Creates a command for `program` with inherited streams. |
| `command.Command.arg` | `fn arg(&mut self, value: str)` | Appends one argument. |
| `command.Command.env` | `fn env(&mut self, key: str, value: str)` | Sets an environment variable for the child. |
| `command.Command.env_remove` | `fn env_remove(&mut self, key: str)` | Removes an environment variable from the child's environment. |
| `command.Command.env_clear` | `fn env_clear(&mut self)` | Clears all inherited environment variables for the child. |
| `command.Command.cwd` | `fn cwd(&mut self, path: str)` | Sets the working directory for the child. |
| `command.Command.stdin` | `fn stdin(&mut self, stream: Stdio)` | Configures the child's standard input stream. |
| `command.Command.stdout` | `fn stdout(&mut self, stream: Stdio)` | Configures the child's standard output stream. |
| `command.Command.stderr` | `fn stderr(&mut self, stream: Stdio)` | Configures the child's standard error stream. |
| `command.Command.spawn` | `fn spawn(self): Result<Child, IoError>` | Starts the child process. |
| `command.Command.spawn_pty` | `fn spawn_pty(self, cols: u16, rows: u16): Result<Pty, IoError>` | Starts the command attached to a pseudo-terminal of size `cols` by `rows`. |
| `command.Command.pipeline` | `fn pipeline(self): Pipeline` | Wraps the command as the first stage of a pipeline. |
| `command.Pipeline` | `struct Pipeline` | A sequence of commands joined with `|` over native OS pipes. |
| `command.Pipeline.spawn` | `fn spawn(self): Result<List<Child>, IoError>` | Starts every stage in the pipeline and returns their `Child` handles in order. |
| `terminal.Pty` | `struct Pty` | A running process attached to a pseudo-terminal. |
| `terminal.Pty.read` | `fn read(&mut self, out: &mut List<u8>, max: usize, timeout: Duration): Result<usize, IoError>` | Reads up to `max` bytes from the terminal, parking the task until bytes arrive, EOF, or `timeout`. |
| `terminal.Pty.write` | `fn write(&mut self, data: [u8]): Result<(), IoError>` | Writes bytes to the terminal input. |
| `terminal.Pty.resize` | `fn resize(&mut self, cols: u16, rows: u16): Result<(), IoError>` | Resizes the pseudo-terminal to `cols` columns by `rows` rows. |
| `terminal.Pty.wait` | `fn wait(&mut self): Result<ExitStatus, IoError>` | Waits for the terminal process to exit. |
| `terminal.Pty.kill` | `fn kill(&mut self): Result<(), IoError>` | Terminates the terminal process. |
