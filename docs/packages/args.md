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
| `arg.Arg.flag` | `fn flag(id: str): Arg` | A flag: `--verbose`, present or not. |
| `arg.Arg.option` | `fn option(id: str): Arg` | An option that takes a value: `--jobs 4`, `--jobs=4`, `-j 4`. |
| `arg.Arg.positional` | `fn positional(id: str): Arg` | A positional argument, filled in order. |
| `arg.Arg.short` | `fn short(own self, c: char): Arg` | The short spelling, `-v`. |
| `arg.Arg.long` | `fn long(own self, name: str): Arg` | The long spelling, `--name`, instead of the id's. |
| `arg.Arg.value_name` | `fn value_name(own self, name: str): Arg` | What the value is called in help and usage. |
| `arg.Arg.help` | `fn help(own self, text: str): Arg` | The help line. |
| `arg.Arg.default` | `fn default(own self, value: str): Arg` | The value used when the argument is absent from the command line and the environment. |
| `arg.Arg.env` | `fn env(own self, name: str): Arg` | The environment variable that gives the value when the command line does not (ARG8). |
| `arg.Arg.choices` | `fn choices<const N: usize>(own self, values: [str; N]): Arg` | The values the argument accepts. |
| `arg.Arg.choices_of` | `fn choices_of<E>(own self): Arg` | The choices of an enum: the kebab-case names of its unit variants (`DryRun` is `dry-run`). |
| `arg.Arg.count` | `fn count(own self): Arg` | A flag that counts how many times it is given: `-vvv` is 3. |
| `arg.Arg.repeated` | `fn repeated(own self): Arg` | An option that may be given more than once (`--tag a --tag b`), or a positional that collects every remaining value. |
| `arg.Arg.required` | `fn required(own self): Arg` | The argument must be present (on the command line, in the environment, or through a default). |
| `arg.Arg.optional` | `fn optional(own self): Arg` | The argument may be absent. |
| `arg.Arg.hidden` | `fn hidden(own self): Arg` | The argument is left out of help, completions, and the manual page. |
| `arg.Arg.into_positional` | `fn into_positional(own self): Arg` | The same argument as a positional one: it loses its long and short names. |
| `arg.Arg.into_option` | `fn into_option(own self): Arg` | The same argument as an option that takes a value. |
| `arg.Arg.into_flag` | `fn into_flag(own self): Arg` | The same argument as a flag. |
| `arg.Arg.takes_value` | `fn takes_value(self): bool` | Whether the argument takes a value (an option or a positional). |
| `arg.Arg.display_value` | `fn display_value(self): String` | The value's name for help: the value name, or the id in capitals. |
| `arg.Arg.display` | `fn display(self): String` | How the argument is named in messages: `--jobs`, or `<FILES>` for a positional. |
| `command.Command` | `struct Command` | A command: its name, what it does, its arguments, and its subcommands. |
| `command.Command.new` | `fn new(name: str): Command` | A command with no arguments. |
| `command.Command.for_type` | `fn for_type(type_name: str): Command` | The command for the type `derive Args` was applied to: its name is the type's name in kebab-case. |
| `command.Command.name` | `fn name(own self, name: str): Command` | Changes the command's name (the program name, or the subcommand's word). |
| `command.Command.version` | `fn version(own self, version: str): Command` | The version `--version` prints. |
| `command.Command.about` | `fn about(own self, text: str): Command` | The description at the top of help. |
| `command.Command.after_help` | `fn after_help(own self, text: str): Command` | Text printed after the options in help. |
| `command.Command.arg` | `fn arg(own self, own arg: Arg): Command` | Adds an argument. |
| `command.Command.subcommand` | `fn subcommand(own self, own sub: Command): Command` | Adds a subcommand. |
| `command.Command.subcommand_required` | `fn subcommand_required(own self): Command` | A subcommand must be given. |
| `command.Command.variant` | `fn variant(own self, name: str): Command` | The name of the enum variant this command stands for when it is read into an enum field. |
| `command.Command.hidden` | `fn hidden(own self): Command` | The command is left out of help, completions, and the manual page. |
| `command.Command.configure` | `fn configure(own self, id: str, edit: Fn(Arg): Arg): Command` | Changes the argument `id` with `edit`. |
| `command.Command.configure_subcommand` | `fn configure_subcommand(own self, name: str, edit: Fn(Command): Command): Command` | Changes the subcommand named `name` with `edit`. |
| `command.Command.subcommand_field` | `fn subcommand_field(own self, field: str): Command` | Declares that the enum field `field` of the struct `parse_into` reads holds the subcommand: the subcommand that is chosen decides the variant (ARG14). |
| `command.Command.field` | `fn field(own self, name: str, type_name: str): Command` | Adds the argument a struct field stands for (`derive Args`, ARG13): `bool` is a flag, `Option<T>` an optional option, `List<T>` a repeated option, and any other type a required option with one value. |
| `command.Command.validate` | `fn validate(self): Result<(), ArgsError>` | Checks the definition: no two arguments with one id, long name, or short name, no value after a repeated positional, and subcommands with distinct names. |
| `command.Command.parse_env` | `fn parse_env(self): Matches` | Parses the arguments of this process. |
| `command.Command.parse_args` | `fn parse_args(self, argv: List<String>): Matches` | Like `parse_env` with the arguments given (the program name is not part of them). |
| `command.Command.try_parse` | `fn try_parse(self, argv: List<String>): Result<Matches, ArgsError>` | Parses `argv` (the arguments after the program name). |
| `command.Command.try_parse_into` | `fn try_parse_into<T: Deserialize>(self, argv: List<String>): Result<T, ArgsError>` | Parses `argv` and reads the result into a `T` (a struct with `derive Args` and `Deserialize`, ARG13). |
| `command.Command.parse_into` | `fn parse_into<T: Deserialize>(self): T` | Parses the arguments of this process into a `T`, exiting as `parse_env` does. |
| `command.Command.parse_args_into` | `fn parse_args_into<T: Deserialize>(self, argv: List<String>): T` | Like `parse_into` with the arguments given. |
| `command.Command.help` | `fn help(self): String` | The help text `--help` prints. |
| `command.Command.usage` | `fn usage(self): String` | The usage line: `Usage: tool [OPTIONS] <FILES>...`. |
| `command.Command.completions` | `fn completions(self, shell: Shell): String` | The completion script for `shell`. |
| `command.Command.man_page` | `fn man_page(self): String` | The manual page of the command, in roff. |
| `command.Command.man_pages` | `fn man_pages(self): List<man.ManPage>` | The manual pages of the command and of each of its subcommands. |
| `command.split_args` | `fn split_args(text: str): List<String>` | The words of `text`, split at white space: a convenient `argv` for a test or an example. |
| `command.exit_with` | `fn exit_with(e: ArgsError): !` | Prints what `e` says where it belongs and exits: `--help` and `--version` on standard output with status 0, a usage error on standard error with status 2. |
| `complete.Shell` | `enum Shell : Copy, Clone, Eq, Debug` | A shell a completion script can be written for. |
| `complete.Shell.parse` | `fn parse(name: str): Option<Shell>` | The shell named `name` (`bash`, `zsh`, `fish`, `powershell`, or `pwsh`). |
| `derives.Args` | `interface Args` | A type that describes its command line. |
| `derives.Args` | `derive Args` | Writes `Args` for a struct: its command is built from its fields (see the interface). |
| `errors.ErrorKind` | `enum ErrorKind : Copy, Clone, Eq, Debug` | What went wrong. |
| `errors.ArgsError` | `struct ArgsError : Clone, Debug` | An error of the argument parser. |
| `errors.ArgsError.new` | `fn new(kind: ErrorKind, message: str): ArgsError` | An error with no usage line, such as a failed conversion. |
| `errors.ArgsError.with_hint` | `fn with_hint(own self, hint: str): ArgsError` | The error with a suggestion. |
| `errors.ArgsError.with_command` | `fn with_command(own self, command: str, usage: str): ArgsError` | The error with the usage line and path of the command that failed. |
| `errors.ArgsError.is_info` | `fn is_info(self): bool` | Whether this is `--help` or `--version`, which a program prints and exits with status 0 (ARG9). |
| `errors.ArgsError.exit_code` | `fn exit_code(self): i32` | The process exit status for the error: 0 for `--help` and `--version`, 2 for a usage error. |
| `man.ManPage` | `struct ManPage : Clone, Debug` | One manual page: the file it is written to (`tool.1`, `tool-add.1`) and its roff text. |
| `matches.FromArg` | `interface FromArg` | A type a value's text converts to. |
| `matches.Source` | `enum Source : Copy, Clone, Eq, Debug` | Where an argument's value came from, the highest first (ARG8). |
| `matches.Entry` | `struct Entry : Clone, Debug` | What a parse found for one argument. |
| `matches.Entry.present` | `fn present(self): bool` | Whether the argument has a value, or is on. |
| `matches.Matches` | `struct Matches` | The result of a parse: one entry for every argument the command declares, and the subcommand that was chosen with its own matches. |
| `matches.Matches.deserialize` | `fn deserialize<T: Deserialize>(self): Result<T, ArgsError>` | Reads the matches into a `T`: a struct whose fields are the command's arguments, in the way `parse_into` does (ARG13). |
| `matches.Matches.entry` | `fn entry(self, id: str): Option<Entry>` | The entry of `id`. |
| `matches.Matches.is_present` | `fn is_present(self, id: str): bool` | Whether the argument is on the command line, in the environment, or has a default. |
| `matches.Matches.count` | `fn count(self, id: str): u32` | How many times a flag or count was given (`-vvv` is 3); for an option, how many times it was given. |
| `matches.Matches.value` | `fn value(self, id: str): Option<String>` | The first value of the argument as text, if it has one. |
| `matches.Matches.values` | `fn values(self, id: str): List<String>` | Every value of the argument as text. |
| `matches.Matches.source` | `fn source(self, id: str): Option<Source>` | Where the argument's value came from, or `None` when it has none. |
| `matches.Matches.get` | `fn get<T: FromArg>(self, id: str): Result<T, ArgsError>` | The value of the argument as a `T`. |
| `matches.Matches.get_opt` | `fn get_opt<T: FromArg>(self, id: str): Result<Option<T>, ArgsError>` | Like `get`, but an argument with no value is `None`, not an error. |
| `matches.Matches.get_all` | `fn get_all<T: FromArg>(self, id: str): Result<List<T>, ArgsError>` | Every value of the argument as a `T`. |
| `matches.Matches.subcommand` | `fn subcommand(self): Option<(String, Matches)>` | The chosen subcommand's name and its matches, or `None` when the command line named none. |
