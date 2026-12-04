# args

Command-line argument parsing for Burdin programs: options, flags, counts, positionals, subcommands, environment
fallbacks, "did you mean" suggestions, `--help`, shell completion scripts, and manual pages, written in pure Burdin
with no compiler support (issue #561, #1216; the behavior is `spec/args.md`, rules ARG1-ARG16). Use it with `use args`;
no `burdin.toml` entry is needed.

```burdin
use args.{Args, Command, Arg, Count, Positional}

#[Command(name: "grep", version: "0.1.0", about: "Searches files for a pattern")]
struct Grep: Args, Deserialize {
    #[Arg(short: 'i', help: "Ignore case")]
    ignore_case: bool
    #[Arg(short: 'v', help: "More output"), Count]
    verbose: u8
    #[Arg(short: 'C', value_name: "N", default: "0", env: "GREP_CONTEXT", help: "Lines of context")]
    context: u32
    #[Positional(help: "What to look for")]
    pattern: String
    #[Positional(help: "Where to look")]
    files: List<String>
}

fn main() {
    let g = Grep.parse_env()
    println("pattern {}, context {}, verbosity {}", g.pattern, g.context, g.verbose)
    for file in g.files {
        println("file {file}")
    }
}
```

`parse_env` reads the process arguments. `--help` and `--version` print to standard output and the program exits with
status 0; a usage error prints to standard error and exits with status 2:

```
$ grep --contex 2 foo
error: unknown option '--contex'
  did you mean '--context'?

Usage: grep [OPTIONS] <PATTERN> [FILES]...

For more information, try 'grep --help'.
```

## Structs, enums, and annotations

`derive Args` generates `command()`, `parse_env()`, `parse_args(argv)`, and `try_parse(argv)` from a struct's fields
and annotations (or a subcommand enum's variants). The struct also derives `Deserialize`, which is how the values reach
it (the package reads `Matches` through the serialization framework).

```burdin
use args.{Args, Command, Arg, Count, Positional, Subcommand}

enum Color: Deserialize {
    Auto,
    Always,
    Never,
}

#[Command(name: "tool", version: "1.2.0", about: "Does a thing")]
struct Cli: Args, Deserialize {
    #[Arg(short: 'v', help: "More output"), Count]
    verbose: u8
    #[Arg(help: "Do not change anything")]
    dry_run: bool
    #[Arg(short: 'j', env: "CLI_JOBS")]
    jobs: Option<u32>
    #[Arg(short: 't', long: "tag")]
    tags: List<String>
    #[Arg(default: "auto", help: "When to color")]
    color: Color
    #[Positional(help: "Input files")]
    files: List<String>
}

fn main() {
    let cli = Cli.parse_env()
    println("{} {}", cli.color == Color.Auto, cli.dry_run)
}
```

| Field / annotation | Becomes |
| --- | --- |
| `bool` or `Option<bool>` | a flag (`--dry-run`) |
| `#[Count]` | a counter (`-vvv` is 3) |
| `Option<X>` | an optional option |
| `List<X>` | a repeated option (`--tags a --tags b`) |
| `u8` and the other scalars, `String` | a required option (optional when `default` or `optional: true` is set) |
| a unit enum (`Color`) | an option whose choices are its variants in kebab case (`--color always`) |
| `#[Positional]` | a positional argument (repeated when the type is `List<X>`) |
| `#[Subcommand]` | a subcommand enum (`Option<Sub>` or required `Sub`) |

A missing required option is a usage error (`error: missing required argument --name`), and a bad value names the
argument (`error: invalid value 'many' for --jobs: invalid integer`).

## What it parses

- `--name value`, `--name=value`, `-j 4`, `-j=4`, `-j4`, clustered flags (`-vvx`, and `-vj4`), counts (`-vvv`), `--` to end
  the options, repeated options, and a value that starts with `-` for an option that needs one.
- A value comes from the command line, else from the environment variable (`env: "NAME"`), else from `default`.
- Unit enum fields and `choices: "a,b"` restrict values, match them case-insensitively, and suggest the nearest one for
  a typo.
- Subcommands nest to any depth. A command has either positional arguments or subcommands, not both.
- `-h`/`--help` and `-V`/`--version` (when `version` is set) are added to every command.
- A misspelt option, subcommand, or choice gets a "did you mean" suggestion.

## Non-exiting parsing

`T.try_parse(argv)` takes the arguments after the program name and never exits:

```burdin
use args.{Arg, Args, Command, ErrorKind, split_args}

#[Command(name: "tool", version: "1.0")]
struct Cli: Args, Deserialize {
    #[Arg(short: 'j', default: "4")]
    jobs: u32
}

match Cli.try_parse(split_args("-j8")) {
    Result.Ok(cli) => println("jobs {}", cli.jobs),
    Result.Err(e) => {
        if e.kind == ErrorKind.Help || e.kind == ErrorKind.Version {
            println("{}", e.message)
        } else {
            eprintln("{}", e)
        }
    }
}
```

An `ArgsError` carries a `kind`, the `message`, a `hint` (the suggestion), and the `usage` line; printing it gives the
text `parse_env` writes to standard error. `exit_with(e)` prints it where it belongs and exits.

## Subcommands

An enum deriving `Args` and `Deserialize` defines subcommands, one per variant (named in kebab case, or overridden with
`#[Command(name: ...)]`). Unit variants take no arguments; tuple variants carry a struct deriving `Args, Deserialize`:

```burdin
use args.{Args, Command, Positional, Subcommand}

struct AddArgs: Args, Deserialize {
    #[Positional(required: true)]
    paths: List<String>
}

enum Sub: Args, Deserialize {
    #[Command(about: "Add files")]
    Add(AddArgs),
    #[Command(name: "list-all", about: "List everything")]
    ListAll,
}

struct Cli: Args, Deserialize {
    #[Subcommand]
    cmd: Option<Sub>
}
```

## Completions and manual pages

`T.command()` returns the `Command` model for help, shell completions, and manual pages:

```burdin
use args.{Args, Command, Shell}

#[Command(name: "tool", about: "Does things")]
struct Cli: Args, Deserialize {
    verbose: bool
}

let cmd = Cli.command()
print("{}", cmd.help())
print("{}", cmd.completions(Shell.Bash))   // also Zsh, Fish, PowerShell
print("{}", cmd.man_page())                // roff, for man(1)
let pages = cmd.man_pages()                // the command's and each subcommand's page: tool.1, tool-add.1
```

The scripts and pages are generated from the same `Command` as the help text, with subcommands at any depth, so they
cannot drift from it. They follow the shapes of `burdin completions` and `burdin man`, which are Rust code in the
compiler's driver and cannot be shared with a Burdin package (`spec/args.md`, ARG15).

## Compile-time checks

Definition errors are caught while compiling: unknown annotation fields (`E0214`), conflicting annotations (`E0237`,
such as `#[Arg, Positional]`), duplicate long or short names, a default outside the choices, positionals beside
subcommands, a repeated positional that is not last, and duplicate subcommand names (`E0226`).

## Limits

- It is a parser, not a framework: no interactive prompts, no colors, and no config files.
- `Command` and `Matches` have no `Clone` or `Debug` (they hold subcommands, which are recursive types; see
  `spec/args.md`, "Limits").
- The generated shell scripts are checked in `bash` by running them, and in `zsh`, `fish`, and PowerShell by parsing
  them where those shells are installed.
