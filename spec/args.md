# Command-line arguments

The `args` package (stage 3, issue #561; `packages/args`). It is an ordinary official package (`spec/packages.md`,
PKG15-PKG18), written in pure Burdin with no compiler support: a builder (`Command`, `Arg`) that parses a command line,
generates help, shell completions, and manual pages, and a user derive (`derive Args`, `spec/reflection.md`, RFL8/RFL9)
that writes the command of a struct from its fields. The rule IDs are ARG1-ARG16. The package documentation,
`packages/args/README.md`, repeats the decisions for users.

Usage errors are values (`ArgsError`), not compiler diagnostics, so they have no code in the registry
(`tests/README.md`). The exact texts are pinned by the golden fixtures under `tests/args/` and written in ARG10, ARG11,
and ARG12 below. The message wording is this package's own; where it matches another tool's it is by choice, not by
contract.

## ARG1. The package and its entry points

`use args` loads the package; an official package needs no `burdin.toml` entry. The public names are `Command`, `Arg`,
`ArgKind`, `Matches`, `Entry`, `Source`, `FromArg`, `ArgsError`, `ErrorKind`, `Shell`, `ManPage`, `Args` (the
interface and its derive), `split_args`, and `exit_with`.

A program describes its command with the builder, then calls one of:

| Call | Result |
| --- | --- |
| `cmd.parse_env()` | `Matches` for the process arguments; exits on `--help`, `--version`, and usage errors (ARG9) |
| `cmd.parse_args(argv)` | the same with the arguments given |
| `cmd.try_parse(argv)` | `Result<Matches, ArgsError>`; never exits |
| `cmd.parse_into<T>()`, `cmd.parse_args_into<T>(argv)` | a `T` (ARG13); exits as `parse_env` does |
| `cmd.try_parse_into<T>(argv)` | `Result<T, ArgsError>`; never exits |

`argv` is a `List<String>` of the arguments after the program name. `split_args(text)` splits a string at white space,
for tests and examples. Nothing in the package reads the environment except `parse_env`, `parse_into` (the process
arguments), and the `env` fallback of an argument (ARG8); nothing prints except `parse_env`, `parse_args`,
`parse_into`, `parse_args_into`, and `exit_with`.

`cmd.help()` is the text of `--help`, `cmd.usage()` is the `Usage: ...` line, `cmd.completions(shell)` is a completion
script (ARG15), `cmd.man_page()` and `cmd.man_pages()` are manual pages (ARG16), and `cmd.validate()` checks the
definition (ARG4).

## ARG2. Arguments

An `Arg` is created by a constructor, then refined by chained methods that each take and return the `Arg`:

| Constructor | Kind | Takes |
| --- | --- | --- |
| `Arg.flag(id)` | `ArgKind.Flag` | no value; true when present |
| `Arg.option(id)` | `ArgKind.Option` | one value after `--id`, `--id=value`, `-i value`, or `-ivalue` |
| `Arg.positional(id)` | `ArgKind.Positional` | a bare word |

`.count()` turns a flag into a counter (`ArgKind.Count`: `-vvv` is 3, and it may repeat); `.short(c)`, `.long(name)`,
`.value_name(name)`, `.help(text)`, `.default(text)`, `.env(name)`, `.choices([...])`, `.choices_of<E>()`,
`.repeated()`, `.required()`, `.optional()`, and `.hidden()` set the other properties. `.into_flag()`,
`.into_option()`, and `.into_positional()` change the kind (this is how `configure` turns a derived field into a
counter, ARG13). `count` and `into_flag` also clear `required`, because a flag that is absent is false, not missing.

An option is required with `.required()`; a positional is optional unless `.required()`. A repeated argument collects
every occurrence (`--tag a --tag b`, or every positional word from its place on); an option that is not repeated and
is given twice is `RepeatedOption` (ARG10), and so is a flag given twice (a counter may repeat).

## ARG3. Names

An id is the name the program asks `Matches` for. `Arg.option("dry_run")` and `Arg.flag("dry-run")` both get the long
name `--dry-run`: an underscore in an id is written as `-` in the long name, and `.long(name)` overrides it. A
positional has no long name; its value name is the id in upper case (`FILES`), and `.value_name(name)` overrides it.
An option's value name defaults to the id in upper case. `.short(c)` gives a one-character name used as `-c`.

An id, a long name, and a short name must each be unique within a command (ARG4). The names `help`/`h` and
`version`/`V` belong to the automatic arguments (ARG9) unless the command declares them itself.

## ARG4. Commands and the check of a definition

A `Command` has a name, an optional version and about text and after-help text, arguments, and subcommands. `.arg`
adds an argument, and an `.arg` with an id the command already has replaces it. `.subcommand(cmd)` adds a subcommand;
subcommands nest to any depth, and `.hidden()` leaves one out of help and completions without disabling it.
`.subcommand_required()` makes a command without a subcommand a usage error (`MissingSubcommand`).

`.configure(id, edit)` replaces the argument `id` with `edit(arg)`, the way to refine an argument a derive made.
`.configure_subcommand(name, edit)` does the same for a subcommand. A `configure` of a name the command does not have is
a programming error and **panics** with `args: command 'tool' has no argument named 'nope'` (and
`args: command 'tool' has no subcommand named 'nope'`), so a misspelt id cannot go unnoticed.

`cmd.validate()` returns `Result<(), ArgsError>` with kind `Definition`, and checks the command and every subcommand,
reporting the first of:

- two arguments with one id (`command 'a': two arguments have the id 'x'`);
- two arguments with one long name (`command 'a': arguments 'x' and 'y' both use '--go'`) or one short name
  (`... both use '-v'`);
- a positional after a repeated positional (`command 'a': positional 'x' collects every remaining value, so 'y' after
  it is never filled`);
- a default that is not one of the choices (`command 'a': the default 'd' of 'x' is not one of its choices`);
- positional arguments beside subcommands (`command 'a': a command with subcommands cannot also take positional
  arguments`);
- two subcommands with one name (`command 'a': two subcommands are named 'b'`).

A nested command is named by its path (`command 'git remote'`). Parsing does not call `validate`; a program calls it
in a `test` of its command.

## ARG5. Option forms

The parser reads the words left to right.

- `--name value` and `--name=value` give a long option its value; a flag or counter given `--name=value` is
  `UnexpectedValue`.
- `-j 4`, `-j4`, and `-j=4` give a short option its value. The rest of the word after the option's character is its
  value, so `-j4` is `4`; a leading `=` is dropped.
- Flags cluster: `-vvx` is `-v -v -x`, and a cluster ends at the first option that takes a value, which takes the rest
  of the word (`-vj4` is `-v -j 4`, and `-vj 4` takes the next word).
- An option that takes a value takes the **next word whatever it looks like**, so `--name -x` gives the value `-x`;
  with no next word it is `MissingOptionValue`.
- `--` ends the options: every later word is a positional, even one that starts with `-`, and even a subcommand name.
- A lone `-` is a positional word.
- A word like `-5` or `-1.5` (a dash and a digit) is a positional when no option of the command has that digit as a
  short name.
- An unknown long option is `UnknownOption` (`unknown option '--zzzzzz'`, ARG10), and so is an unknown character in a
  cluster (`unknown option '-z'`).
- An empty word is a positional word (or an option's value).

Options and subcommands may be written in any order among the positionals of their command; an option of a command
must come after the subcommand name that selects the command (`git -v add` reads `-v` as the root's, and
`git add -v` as `add`'s).

## ARG6. Positionals and subcommands

Positional words fill the positional arguments in declaration order. A repeated positional takes every word from its
place on and must be last (`validate`, ARG4). A word that no positional takes is `UnexpectedArgument`. A required
positional that got no word is `MissingRequired`.

A command with subcommands has no positionals (ARG4). Its first non-option word, before any `--`, must be the name of
a subcommand, and the rest of the line, including every later option, is parsed by that subcommand; a word that is not
a subcommand name is `UnknownSubcommand` (with a suggestion, ARG11). A command with subcommands that gets none is
fine unless `.subcommand_required()` is set. The matches of the subcommand are reached with `m.subcommand()`.

## ARG7. Values and `Matches`

`Matches` holds one entry per argument, the subcommand's matches, and the usage line. Its questions:

| Call | Gives |
| --- | --- |
| `m.is_present(id)` | whether the argument was given (on the command line or by the environment), or has a default |
| `m.count(id)` | how many times it was given: `-vvv` is 3, a repeated option's occurrences, 1 for a flag that is present |
| `m.value(id)` | `Option<String>`: the first value |
| `m.values(id)` | `List<String>`: every value |
| `m.source(id)` | `Option<Source>`: `Source.Cli`, `Source.Env`, or `Source.Default` (ARG8) |
| `m.get<T: FromArg>(id)` | `Result<T, ArgsError>`: the first value converted to `T` |
| `m.get_opt<T: FromArg>(id)` | `Result<Option<T>, ArgsError>`: `Option.None` when there is no value |
| `m.get_all<T: FromArg>(id)` | `Result<List<T>, ArgsError>`: every value converted |
| `m.subcommand()` | `Option<(String, Matches)>`: the subcommand's name and its matches |

An id the command does not declare is `UnknownArgument` from `get`, and `get` of an argument with no value is
`NoValue`. A value that does not convert is `InvalidValue`: `invalid value 'many' for --jobs: invalid integer`, naming
the argument as the user wrote it (`--jobs`, or `<FILES>` for a positional).

`FromArg` is `fn from_arg(text: str): Result<Self, String>`, implemented for the integers (`i8`..`i64`, `isize`,
`u8`..`u64`, `usize`), `f32`, `f64`, `bool`, `char`, and `String`. The integers and floats parse as the standard library's `parse` does and
report its reason (`invalid integer`). `bool` accepts `true`, `yes`, `on`, `1` and `false`, `no`, `off`, `0` (any case); `char` needs
exactly one character. A program implements `FromArg` for its own types.

## ARG8. Where a value comes from

For each argument that was not given on the command line, in this order:

1. its environment variable (`.env("NAME")`), when it is set. For an option that is the value; for a flag or counter it
   is "on" (one occurrence) unless the value is empty or `0`, `false`, `no`, or `off` (any case). An empty value for
   an option is a value.
2. its default (`.default(text)`), for an argument that takes a value.

So the order of precedence is command line, then environment, then default, and `m.source(id)` says which won. An
argument with a default is present. A `required` argument that has an environment value or a default is not missing.

## ARG9. `--help`, `--version`, and exit behavior

Every command has `-h`/`--help`, and `-V`/`--version` when it has a version (`.version(text)`); a subcommand gets
`--version` only when it has its own version. A command that declares an argument with the long name `help` or `version`
or the short name `h` or `V` keeps its own, and the automatic one for that name is dropped.

`try_parse` never exits and never prints. `--help` and `--version` are returned as an `ArgsError` of kind `Help` or
`Version` (`e.is_info()` is true, `e.exit_code()` is 0), and `e.message` is the text to print: the help of the command
at which `--help` was read (ARG12), or `<command path> <version>` (`tool 1.2.0`, `git remote 1.0`). The first of the
words that triggers one wins, so `tool --help --bogus` is help and `tool --bogus --help` is an unknown option.

`parse_env`, `parse_args`, `parse_into`, `parse_args_into`, and `exit_with(e)` act on an error:

| Error | Printed on | Text | Exit status |
| --- | --- | --- | --- |
| `Help`, `Version` | standard output | `e.message` and a newline | 0 |
| any usage error | standard error | the error (ARG10) and a newline | 2 |

## ARG10. Usage errors

`Display` of an `ArgsError` is `error: <message>`, then the hint indented by two spaces when there is one, then a blank
line, `Usage: <usage line>`, a blank line, and `For more information, try '<command path> --help'.` An error with no
command (one from `Matches.get`, or a `Definition`) is just `error: <message>` and its hint. The usage line and the
command path are those of the command that failed, so an error in `git remote add` shows `Usage: git remote add ...`.

| Kind | Message |
| --- | --- |
| `UnknownOption` | `unknown option '--vebose'`, `unknown option '-z'` |
| `UnknownSubcommand` | `unknown subcommand 'ad'` |
| `MissingOptionValue` | `option '--jobs' requires a value` |
| `UnexpectedValue` | `option '--quiet' does not take a value` |
| `UnexpectedArgument` | `unexpected argument 'c'` |
| `MissingRequired` | `missing required argument --name`, `missing required argument <FILES>` |
| `InvalidValue` | `invalid value 'red' for --color: expected one of auto, always, never` |
| `RepeatedOption` | `option '--jobs' was given more than once` |
| `MissingSubcommand` | `a subcommand is required`, with the hint `the subcommands are: add, remove` |

The argument is named by its first spelling: `--long` when it has one, else `-s`, else `<VALUE_NAME>`. A hidden
argument or subcommand is accepted and is not listed in a hint.

## ARG11. Suggestions

An unknown long option, an unknown subcommand, and a value that is not one of the choices get a hint
`did you mean '<near>'?` when a candidate is near: its edit distance (Damerau-Levenshtein, counting a transposition as
one step) to the word is at least 1 and at most `max(1, len / 3)`, where `len` is the word's length in characters; the
nearest wins, and the earlier one on a tie. The candidates are the command's visible long options plus `help` (and
`version` when set), its visible subcommands, or the argument's choices. An option's hint is spelled with its dashes
(`did you mean '--verbose'?`). An unknown subcommand with no near candidate gets `the subcommands are: ...` instead.
No hint is given when nothing is near, and none for an unknown short option.

## ARG12. The help text

`--help` prints, in this order, with a blank line between parts and any part with nothing to show left out:

1. the about text;
2. `Usage: <path>` followed by each required option that has no default and is not hidden (`--name <NAME>`),
   `[OPTIONS]`, each visible positional (`<FILES>` when required, `[FILES]` when not, with `...` when repeated), and
   `<COMMAND>` (when a subcommand is required) or `[COMMAND]`;
3. `Commands:` with each visible subcommand and its about text;
4. `Arguments:` with each visible positional (`<FILES>...`) and its help;
5. `Options:` with each visible option, then `-h, --help  Print help` and, when the command has a version,
   `-V, --version  Print version`;
6. the after-help text, verbatim.

An option is written `-j, --jobs <N>` (`    --color <COLOR>` when it has no short name, with the four spaces keeping the long
names aligned; no `<...>` for a flag or counter). Each section is a two-column table whose left column is padded to
the widest entry of that section, then two spaces and the help text. After the help text come, in this order and each
in square brackets, the environment variable (`[env: TOOL_JOBS]`), the default (`[default: 4]`), and the choices
(`[possible values: auto, always, never]`). Trailing spaces are trimmed.

## ARG13. `derive Args`

`interface Args { fn command(): Command }` and `derive Args` (a user derive, `spec/reflection.md`, RFL8/RFL9) write
`command()` for a struct from `Self.name` and `Self.fields`. The struct also derives `Deserialize`; construction goes
through the built-in `Deserialize` derive over a `Deserializer` that reads `Matches` (`Matches.deserialize<T>()`,
used by `parse_into`, `parse_args_into`, and `try_parse_into`). A derive's body resolves its names where the derive is
applied, so the module that uses `derive Args` has `Command` in scope (`use args.Command`, or `use args` and its
re-exported names).

The command is named after the struct, in kebab case, and each field becomes an argument whose id is the field name:

| Field type | Argument |
| --- | --- |
| `bool` | a flag |
| `Option<bool>` | a flag |
| `Option<X>` | an optional option |
| `List<X>` | a repeated option |
| any other type (an integer, a float, `String`, `char`, a user enum) | a required option with one value |

`u8` (and any integer) with `.into_flag().count()` makes a counter: `-vvv` reads as 3, and none as 0. The long name is
the field name with `_` written as `-`. Refining a field (a short name, a default, an environment variable, help text,
choices) is `.configure(field, |a| ...)` on the derived command (ARG4); a field with a default is no longer required.

Reading goes through the framework, so a type's own `Deserialize` is used for the value text: a number is read by
`FromArg`'s rules (ARG7), a `String` is the text, an `Option` is `Some` when the argument has a value and `None`
otherwise, a `List` is the repeated values, and a nested struct or an enum (ARG14) is read as a subcommand's
matches. Two things are reported as usage errors with the command's usage line, not as framework errors:

- a missing required argument: `missing required argument --name` (kind `MissingRequired`), and
- a bad value: `invalid value 'many' for --jobs: invalid integer` (kind `InvalidValue`), which names the argument
  rather than the field path. A value that is not a variant of the enum is `invalid value 'x' for --color` when the
  argument has no choices; with `choices_of` (ARG14) the parser has already checked it, and the message lists the
  choices and suggests the nearest (ARG11).

## ARG14. Enums and subcommands

A field whose type is a user enum with only unit variants is an option whose value is a variant name. By default the
word is matched against the variant name in PascalCase (`always` and `Always` are `Always`; `http-only` is `HttpOnly`).
`.choices_of<E>()` reads `E.variants` (`spec/reflection.md`) and sets the argument's choices to the variants' names in
kebab case (`auto, always, http-only`), so help lists them, a wrong word gets a suggestion (ARG11), and the match is
exact (not guessed from the text). A choice is matched ignoring case and the word read is normalized to the choice.

A subcommand enum is registered by builder, because the variants' payload types are structs with their own commands:
`cmd.subcommand_field("cmd")` says the field `cmd` of the struct (an `Option<E>`: `None` when no subcommand was given; add
`.subcommand_required()` to demand one) holds the subcommand, and one `.subcommand(...)` per variant adds
its command. Which variant is read is decided by the subcommand name that was chosen: the variant given with
`.variant("Name")` on the subcommand's `Command`, or else the subcommand's name in PascalCase (`list-all` is `ListAll`).
A unit variant is a subcommand with no arguments; a variant with one struct is a subcommand whose arguments are that
struct's (`AddArgs.command().name("add")`), and a variant may itself hold a struct with its own `subcommand_field`
(nested subcommands). `subcommand_field` removes the option the derive made for the field.

## ARG15. Completion scripts

`cmd.completions(Shell.Bash | Shell.Zsh | Shell.Fish | Shell.PowerShell)` returns the script. `Shell.parse(name)` accepts
`bash`, `zsh`, `fish`, `powershell`, and `pwsh`. A script is generated from the command tree with subcommands at any
depth, is deterministic (the same bytes on every run), and completes:

- the subcommand names (visible ones only) and the options of the command being completed, long and short, with the
  help text where the shell shows one;
- an option's value: the listed words for an option with choices, a file or directory for an option or positional whose
  value name contains `file`, `dir`, or `path` (in any case), and nothing for any other value. The PowerShell script
  completes only the choices of a command's first positional argument, as `burdin completions` does; the other three
  shells complete an option's value too;
- `-h`/`--help` and `-V`/`--version` as for the command.

The shapes follow `burdin completions` (`spec/build-tool.md`, BT9), whose generator is Rust code in
`crates/burdin_driver/src/completions.rs`. **That code cannot be shared**: the compiler is written in Rust and a Burdin
package cannot call it, and the package must not need the compiler's driver, so the two generators are separate
implementations of the same shapes, kept in step by hand and by the golden scripts under `tests/args/text/`. The file
header `# bash completion for git (generated by the args package)` says which wrote it. The scripts are checked as
`bash -n`, `zsh -n`, and `fish -n` when the shell is installed, and the bash script is run for completion (ARG15 tests).

## ARG16. Manual pages

`cmd.man_page()` is the roff text of the page of the root command. `cmd.man_pages()` is a `List<ManPage>`, the root's and
one per subcommand at every depth, each with the file name it belongs in (`tool.1`, `tool-add.1`, `tool-remote-add.1`)
and its text. The layout is that of `burdin man` (BT9): `.TH` (the upper-cased name, section 1, and the root's
`name version`), `NAME` (`tool \- the about text`), `SYNOPSIS` (the usage line), `COMMANDS` (the subcommands, for a
command that has them), `ARGUMENTS`, `OPTIONS`, `NOTES` (the after-help text), and `SEE ALSO` (the subcommand pages from
the root, the parent page from a subcommand). In roff text `-` and `\` are escaped, and a line starting with `.` or `'` is
shielded with `\&`. The pages are checked by groff when it is installed.

## Limits

- `Command` and `Matches` have no `Clone` or `Debug` derive. A command holds its subcommands, which is a recursive type;
  the compiler's checks cannot take the derive of a recursive value type (a stack overflow while deriving), so the
  tree is `List<Heap<Command>>` and `Option<Heap<Matches>>`, and a hand-written built-in interface is E9000 in this
  compiler. `Matches.dup()` is the copy it needs. Neither limit changes the language: no compiler change was made.
- A command has either positionals or subcommands (ARG4), and a non-repeated option given twice is an error rather
  than the last one winning.
- Not provided: interactive prompts, colors, `--no-flag` negation, abbreviated long options (`--verb` for `--verbose`),
  option groups and conflicts, value delimiters (`--tag a,b`), and response files. A suggestion is the only help for a
  misspelling.

## Tests

`tests/check_args.py` builds `tests/args/runner` against the package (a copy of `packages/`, selected with
`BURDIN_PACKAGES`) and runs these fixtures; every fixture has a `.expected` file next to it:

| Folder | Mode | Rules |
| --- | --- | --- |
| `tests/args/tool` | `parse tool`: parse the lines of `NAME.argv` (one argument per line, `''` for an empty one) and print every entry or the error, with `NAME.env` setting variables | ARG2, ARG5-ARG11 |
| `tests/args/git` | `parse git`: subcommands, nested subcommands, choices, hidden subcommands | ARG4-ARG6, ARG9-ARG11 |
| `tests/args/cli` | `into`: read the `derive Args` struct `Cli` and print it, or the error | ARG13, ARG14 |
| `tests/args/text/help-*`, `usage-*` | the help text and the usage line | ARG12 |
| `tests/args/text/bash`, `zsh`, `fish`, `powershell`, `tool-bash` | the completion scripts | ARG15 |
| `tests/args/text/man-*` | the manual pages | ARG16 |
| `tests/args/validate` | `validate`: good and bad definitions | ARG4 |

The check also covers, outside the fixtures:

- the process behavior of `parse_env` and `parse_into` (ARG9): `--help` and `--version` on standard output with status 0,
  a usage error on standard error with status 2 and nothing on standard output, and the process arguments being the ones
  parsed;
- `configure` of a name that does not exist panics and names the argument (ARG4);
- `bash -n`, `zsh -n`, and `fish -n` on the completion scripts, skipped where the shell is not installed, and bash
  running the completion function for subcommands, options, choices, and paths (ARG15);
- groff on the manual pages, skipped where it is not installed (ARG16);
- `use args` with no manifest entry, and that `burdin.lock` pins it with `source = "official"` and a tree checksum that
  changes when a file of the package changes (PKG16-PKG18).

The `test` items in `packages/args/src/args.bd` run in `tests/check_source_tests.py` (debug and release) and pin the
rules a fixture does not: clusters, counts, `--`, repeated options, defaults and the environment, choices, required
arguments, negative numbers, `get`/`get_opt`/`get_all`, `FromArg`, `configure`, `validate`, the help text, kebab and
Pascal case, and the derives. Every public item has a doc example, which the same run compiles and runs.
