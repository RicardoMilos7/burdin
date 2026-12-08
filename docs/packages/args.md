# args

Command-line argument parsing: options, flags, counts, positionals, nested subcommands, environment fallbacks, "did you mean" suggestions, `--help`, `derive Args` for a struct, and shell completion scripts and manual pages generated from the command. It is written in pure Burdin with no compiler support (issue #561; `spec/args.md`).

Version `0.1.0`. Use it with `use args`; it is an official package, so `burdin.toml` needs no entry for it. The package's own guide is [`packages/args/README.md`](../../packages/args/README.md).

## Requirements

Nothing beyond the compiler.

## Worked example

Describes a small search command, parses the process arguments, and prints what it found. `--help` and `--version` print and exit with status 0; a usage error prints to standard error and exits with status 2.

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

Save it as `main.bd` and run it with `burdin run main.bd`, or copy the body into a package that declares `use args`. Every example in the package's doc comments is also compiled and run by `burdin test --doc`.

## Surface

Every public item and public method, in source order. Names are shown as `burdin doc` shows them: an item is `module.Name`, and the package root re-exports the types and functions (`use args.{Command}`), so they are also reached from the root. Each row's summary is the first sentence of the item's doc comment; the full text and the examples are on the generated site.

| Item | Signature | Summary |
| --- | --- | --- |
| `arg.ArgKind` | `enum ArgKind : Copy, Clone, Eq, Debug` | What an argument is: a flag (present or not), a count (a flag that may repeat, `-vvv`), an option (`--name value`), or a positional value. |
| `arg.Arg` | `struct Arg : Clone, Debug` | One argument of a command, built by chaining. |
| `command.Command` | `struct Command` | A command: its name, what it does, its arguments, and its subcommands. |
| `command.Command.validate` | `fn validate(&self): Result<(), ArgsError>` | Checks the definition: no two arguments with one id, long name, or short name, no value after a repeated positional, and subcommands with distinct names. |
| `command.Command.try_parse` | `fn try_parse(&self, argv: &List<String>): Result<Matches, ArgsError>` | Parses `argv` (the arguments after the program name). |
| `command.Command.help` | `fn help(&self): String` | The help text `--help` prints. |
| `command.Command.usage` | `fn usage(&self): String` | The usage line: `Usage: tool [OPTIONS] <FILES>...`. |
| `command.Command.completions` | `fn completions(&self, shell: Shell): String` | The completion script for `shell`. |
| `command.Command.man_page` | `fn man_page(&self): String` | The manual page of the command, in roff. |
| `command.Command.man_pages` | `fn man_pages(&self): List<man.ManPage>` | The manual pages of the command and of each of its subcommands. |
| `command.split_args` | `fn split_args(text: str): List<String>` | The words of `text`, split at white space: a convenient `argv` for a test or an example. |
| `command.exit_with` | `fn exit_with(e: &ArgsError): !` | Prints what `e` says where it belongs and exits: `--help` and `--version` on standard output with status 0, a usage error on standard error with status 2. |
| `complete.Shell` | `enum Shell : Copy, Clone, Eq, Debug` | A shell a completion script can be written for. |
| `complete.Shell.parse` | `fn parse(name: str): Option<Shell>` | The shell named `name` (`bash`, `zsh`, `fish`, `powershell`, or `pwsh`). |
| `derives.Command` | `annotation Command on struct, enum, variant` | Command-level options on a `struct`, subcommand `enum`, or subcommand `enum` variant. |
| `derives.Arg` | `annotation Arg on field conflicts Positional, Subcommand` | Option or flag configuration on a struct field. |
| `derives.Count` | `annotation Count on field conflicts Positional, Subcommand` | Marks a field as a counting flag (`-vvv` is 3). |
| `derives.Positional` | `annotation Positional on field conflicts Arg, Count, Subcommand` | Marks a field as a positional argument (repeated when the type is a `List`). |
| `derives.Subcommand` | `annotation Subcommand on field conflicts Arg, Count, Positional` | Marks a field as holding the chosen subcommand (an enum with `derive Args`). |
| `derives.Args` | `interface Args` | Writes `Args` for a struct: its command is built from its fields (see the interface). |
| `errors.ErrorKind` | `enum ErrorKind : Copy, Clone, Eq, Debug` | What went wrong. |
| `errors.ArgsError` | `struct ArgsError : Clone, Debug` | An error of the argument parser. |
| `errors.ArgsError.new` | `fn new(kind: ErrorKind, message: str): ArgsError` | An error with no usage line, such as a failed conversion. |
| `errors.ArgsError.with_hint` | `fn with_hint(self, hint: str): ArgsError` | The error with a suggestion. |
| `errors.ArgsError.with_command` | `fn with_command(self, command: str, usage: str): ArgsError` | The error with the usage line and path of the command that failed. |
| `errors.ArgsError.is_info` | `fn is_info(&self): bool` | Whether this is `--help` or `--version`, which a program prints and exits with status 0 (ARG9). |
| `errors.ArgsError.exit_code` | `fn exit_code(&self): i32` | The process exit status for the error: 0 for `--help` and `--version`, 2 for a usage error. |
| `man.ManPage` | `struct ManPage : Clone, Debug` | One manual page: the file it is written to (`tool.1`, `tool-add.1`) and its roff text. |
| `matches.FromArg` | `interface FromArg` | A type a value's text converts to. |
| `matches.Source` | `enum Source : Copy, Clone, Eq, Debug` | Where an argument's value came from, the highest first (ARG8). |
| `matches.Entry` | `struct Entry : Clone, Debug` | What a parse found for one argument. |
| `matches.Entry.present` | `fn present(&self): bool` | Whether the argument has a value, or is on. |
| `matches.Matches` | `struct Matches` | The result of a parse: one entry for every argument the command declares, and the subcommand that was chosen with its own matches. |
| `matches.Matches.deserialize` | `fn deserialize<T: Deserialize>(&self): Result<T, ArgsError>` | Reads the matches into a `T`: a struct whose fields are the command's arguments, in the way `parse_into` does (ARG13). |
| `matches.Matches.entry` | `fn entry(&self, id: str): Option<Entry>` | The entry of `id`. |
| `matches.Matches.is_present` | `fn is_present(&self, id: str): bool` | Whether the argument is on the command line, in the environment, or has a default. |
| `matches.Matches.count` | `fn count(&self, id: str): u32` | How many times a flag or count was given (`-vvv` is 3); for an option, how many times it was given. |
| `matches.Matches.value` | `fn value(&self, id: str): Option<String>` | The first value of the argument as text, if it has one. |
| `matches.Matches.values` | `fn values(&self, id: str): List<String>` | Every value of the argument as text. |
| `matches.Matches.source` | `fn source(&self, id: str): Option<Source>` | Where the argument's value came from, or `None` when it has none. |
| `matches.Matches.subcommand` | `fn subcommand(&self): Option<(String, Matches)>` | The chosen subcommand's name and its matches, or `None` when the command line named none. |
