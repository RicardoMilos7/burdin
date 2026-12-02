# args

Command-line argument parsing for Burdin programs: options, flags, counts, positionals, subcommands, environment
fallbacks, "did you mean" suggestions, `--help`, shell completion scripts, and manual pages, written in pure Burdin
with no compiler support (issue #561; the behavior is `spec/args.md`, rules ARG1-ARG16). Use it with `use args`; no
`burdin.toml` entry is needed.

```burdin
use args
use args.{Arg, Command}

fn main() {
    let m = Command.new("grep")
        .version("0.1.0")
        .about("Searches files for a pattern")
        .arg(Arg.flag("ignore_case").short('i').help("Ignore case"))
        .arg(Arg.flag("verbose").short('v').count().help("More output"))
        .arg(Arg.option("context").short('C').value_name("N").default("0").env("GREP_CONTEXT").help("Lines of context"))
        .arg(Arg.positional("pattern").required().help("What to look for"))
        .arg(Arg.positional("files").repeated().help("Where to look"))
        .parse_env()

    let context = m.get<u32>("context").unwrap()
    println("pattern {}, context {context}, verbosity {}", m.value("pattern").unwrap(), m.count("verbose"))
    for file in m.values("files") {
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

## A struct is a command

`derive Args` writes `command()` from the fields of a struct, and `parse_into` reads the struct. The struct also
derives `Deserialize`, which is how the values reach it (the package reads `Matches` through the serialization
framework).

```burdin
use args
use args.{Args, Command}

enum Color: Deserialize {
    Auto,
    Always,
    Never,
}

struct Cli: Deserialize, Args {
    verbose: u8
    dry_run: bool
    jobs: Option<u32>
    tags: List<String>
    color: Color
    name: String
}

fn main() {
    let cli = Cli.command()
        .about("Does a thing")
        .configure("verbose", |a| a.into_flag().short('v').count())
        .configure("jobs", |a| a.short('j').env("CLI_JOBS"))
        .configure("tags", |a| a.short('t').long("tag"))
        .configure("color", |a| a.choices_of<Color>().default("auto"))
        .parse_into<Cli>()
    println("{} {}", cli.name, cli.dry_run)
}
```

| Field type | Becomes |
| --- | --- |
| `bool` | a flag (`--dry-run`) |
| `Option<X>` | an optional option |
| `List<X>` | a repeated option (`--tags a --tags b`) |
| `u8` and the other scalars, `String` | a required option |
| a user enum | an option whose value is a variant name (`--color always`) |

A missing required option is a usage error (`error: missing required argument --name`), and a bad value names the
argument (`error: invalid value 'many' for --jobs: invalid integer`). Subcommands are enums; see "Subcommands" below.

## What it parses

- `--name value`, `--name=value`, `-j 4`, `-j=4`, `-j4`, clustered flags (`-vvx`, and `-vj4`), counts (`-vvv`), `--` to end
  the options, repeated options, and a value that starts with `-` for an option that needs one.
- A value comes from the command line, else from the environment variable (`.env("NAME")`), else from the default.
- `.choices(["a", "b"])` restricts the values, matches them case-insensitively, and suggests the nearest one for a typo.
- Subcommands nest to any depth. A command has either positional arguments or subcommands, not both.
- `-h`/`--help` and `-V`/`--version` (when a version is set) are added to every command.
- A misspelt option, subcommand, or choice gets a "did you mean" suggestion.

## Reading the result

`try_parse(argv)` takes the arguments after the program name and never exits; `Matches` answers questions about the
result:

| Method | Gives |
| --- | --- |
| `m.get<T>(id)` | `Result<T, ArgsError>`: the value converted with `FromArg` (integers, floats, `bool`, `char`, `String`) |
| `m.get_opt<T>(id)` | `Result<Option<T>, ArgsError>`: `Option.None` when there is no value |
| `m.get_all<T>(id)` | `Result<List<T>, ArgsError>`: every value of a repeated argument |
| `m.value(id)`, `m.values(id)` | the raw text |
| `m.is_present(id)`, `m.count(id)` | whether it was given, and how many times (`-vvv` is 3) |
| `m.source(id)` | `Source.Cli`, `Source.Env`, or `Source.Default` |
| `m.subcommand()` | `Option<(String, Matches)>`: the subcommand's name and its own matches |

```burdin
use args.{Arg, Command, ErrorKind, split_args}

let cmd = Command.new("tool").version("1.0").arg(Arg.option("jobs").short('j').default("4"))
match cmd.try_parse(split_args("-j8")) {
    Result.Ok(m) => println("jobs {}", m.get<u32>("jobs").unwrap()),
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

```burdin
use args.{Arg, Command}

let git = Command.new("git")
    .subcommand(Command.new("add").arg(Arg.positional("paths").repeated().required()))
    .subcommand(Command.new("commit").arg(Arg.option("message").short('m').required()))
// git.try_parse(...) -> m.subcommand() is Some(("commit", sub_matches))
```

With `derive Args`, a field of an enum type holds the subcommand: register it with `subcommand_field("cmd")` and add
one `subcommand` per variant (a variant's name is the subcommand's name in PascalCase, or `.variant("Name")`). A
variant that carries a struct with `derive Args` uses that struct's `command()`:

```burdin
enum Action: Deserialize {
    Add(AddArgs),
    ListAll,
}

struct Cli: Deserialize, Args {
    cmd: Option<Action>
}

fn command(): Command {
    Cli.command()
        .subcommand_field("cmd")
        .subcommand(AddArgs.command().name("add"))
        .subcommand(Command.new("list-all"))
}
```

## Completions and manual pages

```burdin
use args.Shell

print("{}", cmd.completions(Shell.Bash))   // also Zsh, Fish, PowerShell
print("{}", cmd.man_page())                // roff, for man(1)
let pages = cmd.man_pages()                // the command's and each subcommand's page: tool.1, tool-add.1
```

The scripts and pages are generated from the same `Command` as the help text, with subcommands at any depth, so they
cannot drift from it. They follow the shapes of `burdin completions` and `burdin man`, which are Rust code in the
compiler's driver and cannot be shared with a Burdin package (`spec/args.md`, ARG15).

## Checking a definition

`cmd.validate()` reports two arguments with one id, long name, or short name, a repeated positional that is not last, a
default that is not one of the choices, positionals beside subcommands, and duplicate subcommand names. Parsing does
not call it (a definition error would then surface at run time); call it from a `test` of your command. `configure`
with a name the command does not declare panics with `args: command 'tool' has no argument named 'nope'`, so a
misspelt id in a derived command cannot go unnoticed.

## Limits

- It is a parser, not a framework: no interactive prompts, no colors, and no config files.
- `Command` and `Matches` have no `Clone` or `Debug` (they hold subcommands, which are recursive types; see
  `spec/args.md`, "Limits").
- The generated shell scripts are checked in `bash` by running them, and in `zsh`, `fish`, and PowerShell by parsing
  them where those shells are installed.
