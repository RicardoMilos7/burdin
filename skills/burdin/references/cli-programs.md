# Command-Line Programs

API: [`io`, `env`, `process`, `fs`, and the `args` package in the std docs](https://ricardomilos7.github.io/burdin/api/).
The `args` package's full rules (ARG1-ARG16) are `spec/args.md` in the Burdin
repository.

## Parsing Arguments with `args`

`use args` loads the official package; it never goes in `burdin.toml`. A
struct deriving `Args, Deserialize` describes the command, and each field
becomes an argument according to its type and annotation:

| Field | Becomes |
| --- | --- |
| `bool` with `#[Arg(...)]` | a flag: `--quiet`, `-q` |
| `u8` with `#[Arg(...), Count]` | a counter: `-vvv` is 3 |
| `Option<String>` (or `Option<u32>`, ...) | an optional option with a value: `--output FILE` |
| `List<String>` with `#[Arg(...)]` | a repeatable option: `-e a --exclude b` |
| `String`, `u32`, ... | a required option, unless `default: "..."` or `optional: true` |
| a unit enum deriving `Deserialize` | an option whose choices are its variants in kebab case |
| `#[Positional(...)]` field | a positional argument (`List<String>` takes the rest) |
| `#[Subcommand]` field of an enum type | subcommands (see `spec/args.md`) |

`#[Arg(...)]` takes `short: 'c'`, `long: "name"` (default: the field name with
`_` as `-`), `value_name`, `help`, `default`, `env: "VAR"` (a fallback),
`choices: "a,b"`, `required`, `optional`, and `hidden: true`.
`#[Command(name, version, about, after_help)]` goes on the struct; `-h/--help`
and `-V/--version` (when `version` is set) are added automatically.

There is no alias field. For a second spelling of an option, add a hidden
field and merge the two:

```burdin
use args.{Arg, Args, Command, Count, ErrorKind, Positional, split_args}

#[Command(name: "lines", version: "0.1.0", about: "Counts lines")]
struct Cli: Args, Deserialize {
    #[Arg(short: 'o', value_name: "FILE", help: "Write the report here")]
    output: Option<String>
    #[Arg(short: 'e', long: "exclude", help: "Skip a path (repeatable)")]
    excludes: List<String>
    #[Arg(short: 'q', help: "Print only the total")]
    quiet: bool
    #[Arg(short: 'v', help: "More output"), Count]
    verbose: u8
    #[Arg(long: "out", hidden: true)]
    out_alias: Option<String>
    #[Positional(help: "Files to read")]
    paths: List<String>
}

fn main() {
    match Cli.try_parse(&split_args("-q -e a --exclude b --out x.txt -vv one two")) {
        Result.Ok(cli) => {
            let output = cli.output orelse (cli.out_alias orelse String.from("-"))
            println("quiet={cli.quiet} verbose={cli.verbose} output={output}")
            println("excludes={cli.excludes:?} paths={cli.paths:?}")
        }
        Result.Err(e) => {
            if e.kind == ErrorKind.Help || e.kind == ErrorKind.Version {
                println("{}", e.message)
            } else {
                eprintln("{e}")
            }
        }
    }
}
```

- **`Cli.parse_env()`** reads the real process arguments. It is what `main`
  normally calls: `--help` and `--version` print and exit with status 0, and a
  usage error prints to standard error and exits with status 2.
- **`Cli.try_parse(&argv)`** takes a `&List<String>` of the arguments *after*
  the program name and never exits; it returns `Result<Cli, ArgsError>`. Use it
  in tests and when the program decides how to report errors. `split_args("...")`
  splits a string like a shell, for tests. `e.kind` tells help and version
  requests (`ErrorKind.Help`, `ErrorKind.Version`) from real errors, and
  `exit_with(e)` prints and exits the way `parse_env` would.
- `Cli.command().help()` returns the help text; `.completions(Shell.Bash)` and
  `.man_page()` generate a completion script and a manual page.

## Standard Input, Standard Output, and TTYs

```burdin
fn main(): Result<()> {
    let input = io.stdin().read_to_string()?
    let color = io.stdout().is_terminal() && env.get("NO_COLOR").is_none()
    let n = input.lines().count()
    println("lines={n} color={color}")
    if n == 0 {
        eprintln("error: empty input")
        process.exit(1)
    }
    Result.Ok(())
}
```

- `io.stdin().read_to_string()` takes **no argument** and returns
  `Result<String, IoError>`. `io.read_to_string(path)` reads a **file**.
- To stream line by line, keep the handle in a `let mut` binding:
  `while let Option.Some(line) = stdin.read_line()? { ... }` (`read_line`
  returns `Result<Option<String>, IoError>`, `None` at end of input).
- `io.stdin()`, `io.stdout()`, and `io.stderr()` each have `is_terminal()`.
  Check it before printing colors or progress.
- `print`/`println` write to standard output, `eprint`/`eprintln` to standard
  error.

## Environment, Arguments, and Exit Codes

- `env.get("NAME")` returns `Option<String>` (`None` when unset):
  `let home = env.get("HOME") orelse String.from(".")`.
- `env.args()` returns `List<String>`, **including the program name** first.
  Prefer the `args` package for parsing.
- `env.set(name, value)`, `env.remove(name)`, `env.current_dir()`,
  `env.set_current_dir(path)` each return a `Result`.
- `process.exit(code)` ends the program at once with that status (it returns
  `!`, so it fits any branch). It ends the process immediately: what
  `println` wrote is flushed, but locals are not dropped, so finish writing
  files (or flush a `BufWriter`) first. Returning `Result.Err` from `main(): Result<()>` exits with a failure
  status after printing the error.

## Files and Directories

| To | Write |
| --- | --- |
| Read a whole text file | `io.read_to_string(path)` |
| Write a text file | `io.write_file(path, text)` |
| Read or write bytes | `fs.read(path)` (a `List<u8>`), `fs.write(path, bytes)` (a `[u8]`, such as `text.as_bytes()`), `fs.append(path, bytes)` |
| Test for a path | `fs.exists(path)` |
| Make or remove directories | `fs.create_dir_all(path)`, `fs.remove_dir_all(path)`, `fs.remove_file(path)` |
| List a directory | `fs.read_dir(path)` (names), `fs.read_dir_entries(path)` (with file types), `fs.walk(root)` (recursive paths) |
| Metadata | `fs.metadata(path)` |

All of them return `Result<_, IoError>`, so `?` works in a function returning
`Result<T>` (or `Result<T, IoError>`). Relative paths resolve against the
current directory, which is the package root under `burdin run .` but a fresh
temporary directory under `burdin test` (see
[testing](./toolchain-and-testing.md#testing-and-fixtures)).

## Running Other Programs

```burdin
fn main(): Result<()> {
    let mut cmd = process.Command.new("echo")
    cmd.arg("hi")
    let out = cmd.output()?
    println("child said {out.stdout.trim()} (ok: {out.status.success()})")
    Result.Ok(())
}
```

`Command` also has `args(list)`, `env(key, value)`, `cwd(dir)`, `stdin`/
`stdout`/`stderr(Stdio...)`, `status()` (inherit the streams, wait for the exit
status), and `spawn()` (a `Child` to wait on). `process.run("cmd")` runs a
command line through the shell and returns its exit code.

## Embedding Files at Compile Time

`embed("path")` reads a file while compiling and makes its contents part of the
program: a `str` for UTF-8 text, or `[u8]` / `[u8; N]` for bytes:

```burdin fragment
const HELP: str = embed("help.txt")
const LOGO: [u8; 4] = embed("logo.bin")

fn payload(): [u8] {
    embed("payload.bin")
}
```

- The path is a string literal **relative to the source file's directory**,
  and it may not be absolute or contain `..` (`E0241`). A missing or unreadable
  file is `E0240`.
- So `src/main.bd` cannot embed `../burdin.toml`. To get the package version or
  other manifest data into the program, generate a module from a build script
  (`build.bd`, next to `burdin.toml`); see
  [build scripts](./toolchain-and-testing.md#build-scripts-buildbd).
