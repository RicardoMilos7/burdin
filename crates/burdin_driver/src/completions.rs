//! `burdin completions <shell>` and `burdin man` (`spec/build-tool.md`, BT9, issue #363).
//!
//! Both are generated from the clap command tree in `cli.rs`, so a new command or option shows up in the completion
//! scripts and the manual pages with its help text and no second list to keep in step. There is no generator
//! dependency: each shell's script and the roff pages are plain text built here.

use crate::cli;
use clap::Command;
use std::fmt::Write as _;
use std::process::ExitCode;

/// The shells `burdin completions` writes a script for.
pub(crate) const SHELLS: [&str; 4] = ["bash", "zsh", "fish", "powershell"];

/// What `burdin completions --help` says after the options: where each script goes.
pub(crate) const INSTALL: &str = "\
Install (the script is written to standard output):
  bash        burdin completions bash > ~/.local/share/bash-completion/completions/burdin
  zsh         burdin completions zsh > \"${fpath[1]}/_burdin\"
  fish        burdin completions fish > ~/.config/fish/completions/burdin.fish
  powershell  burdin completions powershell | Out-String | Invoke-Expression   (add it to $PROFILE)";

/// What an option's value is completed with.
#[derive(Clone, PartialEq)]
enum Value {
    /// A flag: it takes no value.
    None,
    /// A value with no useful completion.
    Free,
    /// A file or directory.
    Path,
    /// One of these words.
    Words(Vec<String>),
}

struct Opt {
    long: Option<String>,
    short: Option<char>,
    value: Value,
    value_name: String,
    help: String,
}

struct Positional {
    name: String,
    help: String,
}

struct Cmd {
    name: String,
    aliases: Vec<String>,
    about: String,
    usage: String,
    opts: Vec<Opt>,
    positionals: Vec<Positional>,
    after_help: String,
    /// What the first positional argument is completed with.
    first: Value,
}

/// The command tree as plain data: the root first, then every command in the order of the help.
fn model() -> (Cmd, Vec<Cmd>) {
    let mut root = cli::command();
    root.build();
    let mut subcommands: Vec<&Command> = root.get_subcommands().collect();
    subcommands.sort_by_key(|c| c.get_display_order());
    let names: Vec<String> = subcommands.iter().map(|c| c.get_name().to_string()).collect();
    let commands = subcommands.into_iter().map(|c| describe(c, &names)).collect();
    (describe(&root, &names), commands)
}

fn describe(command: &Command, command_names: &[String]) -> Cmd {
    let mut opts = Vec::new();
    let mut positionals = Vec::new();
    let mut first = Value::None;
    for arg in command.get_arguments().filter(|a| !a.is_hide_set()) {
        let help = one_line(&arg.get_help().map(ToString::to_string).unwrap_or_default());
        let value_name = arg.get_value_names().and_then(|v| v.first()).map(ToString::to_string).unwrap_or_default();
        let possible: Vec<String> =
            arg.get_possible_values().iter().filter(|v| !v.is_hide_set()).map(|v| v.get_name().to_string()).collect();
        let value = if !arg.get_action().takes_values() {
            Value::None
        } else if !possible.is_empty() {
            Value::Words(possible)
        } else if let Some(words) = alternatives(&value_name) {
            Value::Words(words)
        } else if is_path_name(&value_name) {
            Value::Path
        } else {
            Value::Free
        };
        if arg.is_positional() {
            let name = if value_name.is_empty() { arg.get_id().to_string() } else { value_name };
            if positionals.is_empty() {
                first = match (command.get_name(), value) {
                    ("help" | "man", _) => Value::Words(command_names.to_vec()),
                    (_, Value::Free) => Value::Path,
                    (_, other) => other,
                };
            }
            positionals.push(Positional { name, help });
        } else {
            opts.push(Opt { long: arg.get_long().map(String::from), short: arg.get_short(), value, value_name, help });
        }
    }
    // `help` documents `[<command>]` in its usage only; the word is a command's name.
    if command.get_name() == "help" && positionals.is_empty() {
        first = Value::Words(command_names.to_vec());
    }
    let usage = command.clone().render_usage().to_string();
    let usage = usage.trim_end().strip_prefix("Usage: ").unwrap_or(usage.trim_end()).to_string();
    Cmd {
        name: command.get_name().to_string(),
        aliases: command.get_all_aliases().map(String::from).collect(),
        about: command.get_about().map(ToString::to_string).unwrap_or_default(),
        usage,
        opts,
        positionals,
        after_help: command.get_after_help().map(ToString::to_string).unwrap_or_default(),
        first,
    }
}

/// Whether an option's value name says it is a file, a directory, or a path.
fn is_path_name(value_name: &str) -> bool {
    let name = value_name.to_ascii_lowercase();
    ["file", "dir", "path", "package", "manifest", ".bd"].iter().any(|word| name.contains(word))
}

/// The words of a value name written as `a|b|c`.
fn alternatives(value_name: &str) -> Option<Vec<String>> {
    let words: Vec<&str> = value_name.split('|').collect();
    let plain = |w: &&str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    (words.len() > 1 && words.iter().all(plain)).then(|| words.into_iter().map(String::from).collect())
}

/// Help text on one line: its lines joined by single spaces.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Cmd {
    /// The name and its aliases.
    fn words(&self) -> Vec<&str> {
        std::iter::once(self.name.as_str()).chain(self.aliases.iter().map(String::as_str)).collect()
    }

    /// Every spelling of every option: `-o`, `--release`, ...
    fn flags(&self) -> Vec<String> {
        let mut flags = Vec::new();
        for opt in &self.opts {
            flags.extend(opt.short.map(|s| format!("-{s}")));
            flags.extend(opt.long.as_ref().map(|l| format!("--{l}")));
        }
        flags
    }
}

// --- burdin completions ---------------------------------------------------------------------------------------------

/// `burdin completions <shell>`.
pub(crate) fn run_completions(rest: &[String]) -> ExitCode {
    let shell = match rest {
        [] => {
            return cli::usage_error(
                "completions",
                &format!("`burdin completions` needs a shell: {}", SHELLS.join(", ")),
            );
        }
        [shell] => shell.as_str(),
        [_, extra, ..] => {
            return cli::usage_error("completions", &format!("`burdin completions` takes one shell, got `{extra}`"));
        }
    };
    let (root, commands) = model();
    let script = match shell {
        "bash" => bash(&root, &commands),
        "zsh" => zsh(&root, &commands),
        "fish" => fish(&root, &commands),
        "powershell" => powershell(&root, &commands),
        other => {
            return cli::usage_error(
                "completions",
                &format!("unknown shell `{other}`; the shells are {}", SHELLS.join(", ")),
            );
        }
    };
    print!("{script}");
    ExitCode::SUCCESS
}

fn bash(root: &Cmd, commands: &[Cmd]) -> String {
    let mut out = String::from("# bash completion for burdin (generated by `burdin completions bash`)\n_burdin() {\n");
    out.push_str("    local cur prev cmd i\n    COMPREPLY=()\n");
    out.push_str("    cur=\"${COMP_WORDS[COMP_CWORD]}\"\n    prev=\"${COMP_WORDS[COMP_CWORD-1]}\"\n    cmd=\"\"\n");
    out.push_str("    for ((i = 1; i < COMP_CWORD; i++)); do\n        case \"${COMP_WORDS[i]}\" in\n");
    for c in commands {
        let _ = writeln!(out, "            {}) cmd={}; break ;;", c.words().join("|"), c.name);
    }
    out.push_str("        esac\n    done\n");
    let all: Vec<&str> = commands.iter().flat_map(Cmd::words).collect();
    let _ = writeln!(
        out,
        "    if [[ -z $cmd ]]; then\n        COMPREPLY=($(compgen -W \"{} {}\" -- \"$cur\"))\n        return\n    fi",
        all.join(" "),
        root.flags().join(" ")
    );
    out.push_str("    local opts=\"\" words=\"\" files=1\n    case \"$cmd\" in\n");
    for c in commands {
        let _ = writeln!(out, "        {})", c.name);
        let _ = writeln!(out, "            opts=\"{}\"", c.flags().join(" "));
        let valued: Vec<&Opt> = c.opts.iter().filter(|o| o.value != Value::None).collect();
        if !valued.is_empty() {
            out.push_str("            case \"$prev\" in\n");
            for o in valued {
                let spellings: Vec<String> = o
                    .short
                    .map(|s| format!("-{s}"))
                    .into_iter()
                    .chain(o.long.as_ref().map(|l| format!("--{l}")))
                    .collect();
                let action = match &o.value {
                    Value::Words(words) => format!("COMPREPLY=($(compgen -W \"{}\" -- \"$cur\"))", words.join(" ")),
                    Value::Path => "COMPREPLY=($(compgen -f -- \"$cur\"))".to_string(),
                    _ => ":".to_string(),
                };
                let _ = writeln!(out, "                {}) {action}; return ;;", spellings.join("|"));
            }
            out.push_str("            esac\n");
        }
        match &c.first {
            Value::Words(words) => {
                let _ = writeln!(out, "            words=\"{}\"; files=0", words.join(" "));
            }
            Value::None => out.push_str("            files=0\n"),
            _ => {}
        }
        out.push_str("            ;;\n");
    }
    out.push_str("    esac\n");
    out.push_str("    if [[ $cur == -* ]]; then\n        COMPREPLY=($(compgen -W \"$opts\" -- \"$cur\"))\n");
    out.push_str("    elif [[ -n $words ]]; then\n        COMPREPLY=($(compgen -W \"$words\" -- \"$cur\"))\n");
    out.push_str("    elif [[ $files == 1 ]]; then\n        COMPREPLY=($(compgen -f -- \"$cur\"))\n    fi\n}\n");
    out.push_str("complete -o filenames -F _burdin burdin\n");
    out
}

/// `text` inside single quotes in a POSIX-like shell.
fn sh_quote(text: &str) -> String {
    text.replace('\'', "'\\''")
}

fn zsh(root: &Cmd, commands: &[Cmd]) -> String {
    let mut out =
        String::from("#compdef burdin\n# zsh completion for burdin (generated by `burdin completions zsh`)\n");
    out.push_str("_burdin() {\n    local curcontext=\"$curcontext\" state line\n    typeset -A opt_args\n");
    out.push_str("    local -a cmds\n    cmds=(\n");
    for c in commands {
        for word in c.words() {
            let _ = writeln!(out, "        '{}:{}'", word, sh_quote(&c.about));
        }
    }
    out.push_str("    )\n");
    let _ = writeln!(out, "    _arguments -C \\");
    for o in &root.opts {
        let help = sh_quote(&o.help).replace('[', "\\[").replace(']', "\\]");
        for spelling in o.long.iter().map(|l| format!("--{l}")).chain(o.short.map(|s| format!("-{s}"))) {
            let _ = writeln!(out, "        '{spelling}[{help}]' \\");
        }
    }
    out.push_str("        '1: :->command' '*:: :->args' && return\n");
    out.push_str("    case $state in\n        command) _describe -t commands 'burdin command' cmds ;;\n");
    out.push_str("        args)\n            case $words[1] in\n");
    for c in commands {
        let _ = writeln!(out, "                {})", c.words().join("|"));
        out.push_str("                    _arguments -s \\\n");
        for o in &c.opts {
            let help = sh_quote(&o.help).replace('[', "\\[").replace(']', "\\]");
            let action = match &o.value {
                Value::None => String::new(),
                Value::Free => format!(":{}: ", sh_quote(&o.value_name)),
                Value::Path => format!(":{}:_files", sh_quote(&o.value_name)),
                Value::Words(words) => format!(":{}:({})", sh_quote(&o.value_name), words.join(" ")),
            };
            if let Some(long) = &o.long {
                let eq = if o.value == Value::None { "" } else { "=" };
                let _ = writeln!(out, "                        '--{long}{eq}[{help}]{action}' \\");
            }
            if let Some(short) = o.short {
                let plus = if o.value == Value::None { "" } else { "+" };
                let _ = writeln!(out, "                        '-{short}{plus}[{help}]{action}' \\");
            }
        }
        let positional = match &c.first {
            Value::Words(words) => format!("'1:{}:({})'", positional_name(c), words.join(" ")),
            Value::None => String::new(),
            _ => format!("'*:{}:_files'", positional_name(c)),
        };
        let _ = writeln!(out, "                        {positional}");
        out.push_str("                    ;;\n");
    }
    out.push_str("            esac\n            ;;\n    esac\n}\n");
    out.push_str("if [[ $funcstack[1] == _burdin ]]; then\n    _burdin \"$@\"\nelse\n    compdef _burdin burdin\nfi\n");
    out
}

fn positional_name(c: &Cmd) -> String {
    c.positionals.first().map_or_else(|| "argument".to_string(), |p| sh_quote(&p.name).replace(':', "\\:"))
}

fn fish(root: &Cmd, commands: &[Cmd]) -> String {
    let mut out = String::from("# fish completion for burdin (generated by `burdin completions fish`)\n");
    out.push_str("complete -c burdin -f\n");
    for o in &root.opts {
        let mut line = String::from("complete -c burdin -n __fish_use_subcommand");
        push_fish_flags(&mut line, o);
        out.push_str(&line);
        out.push('\n');
    }
    for c in commands {
        for word in c.words() {
            let _ =
                writeln!(out, "complete -c burdin -n __fish_use_subcommand -a {word} -d '{}'", fish_quote(&c.about));
        }
    }
    for c in commands {
        let seen = format!("-n '__fish_seen_subcommand_from {}'", c.words().join(" "));
        for o in &c.opts {
            let mut line = format!("complete -c burdin {seen}");
            push_fish_flags(&mut line, o);
            out.push_str(&line);
            out.push('\n');
        }
        match &c.first {
            Value::Words(words) => {
                let _ = writeln!(out, "complete -c burdin {seen} -a '{}'", words.join(" "));
            }
            Value::None => {}
            _ => {
                let _ = writeln!(out, "complete -c burdin {seen} -F");
            }
        }
    }
    out
}

fn push_fish_flags(line: &mut String, o: &Opt) {
    if let Some(short) = o.short {
        let _ = write!(line, " -s {short}");
    }
    if let Some(long) = &o.long {
        let _ = write!(line, " -l {long}");
    }
    match &o.value {
        Value::None => {}
        Value::Free => line.push_str(" -r"),
        Value::Path => line.push_str(" -r -F"),
        Value::Words(words) => {
            let _ = write!(line, " -r -a '{}'", words.join(" "));
        }
    }
    let _ = write!(line, " -d '{}'", fish_quote(&o.help));
}

/// `text` inside single quotes in fish, where `\` and `'` are the escapes.
fn fish_quote(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\'', "\\'")
}

fn powershell(root: &Cmd, commands: &[Cmd]) -> String {
    let mut out = String::from("# PowerShell completion for burdin (generated by `burdin completions powershell`)\n");
    out.push_str("Register-ArgumentCompleter -Native -CommandName 'burdin' -ScriptBlock {\n");
    out.push_str("    param($wordToComplete, $commandAst, $cursorPosition)\n");
    out.push_str("    $commands = @{\n");
    for c in commands {
        let _ = writeln!(out, "        '{}' = '{}'", c.name, ps_quote(&c.about));
    }
    out.push_str("    }\n    $aliases = @{\n");
    for c in commands {
        for alias in &c.aliases {
            let _ = writeln!(out, "        '{alias}' = '{}'", c.name);
        }
    }
    out.push_str("    }\n    $options = @{\n");
    let entry = |out: &mut String, key: &str, c: &Cmd| {
        let _ = writeln!(out, "        '{key}' = @(");
        for o in &c.opts {
            for spelling in
                o.short.map(|s| format!("-{s}")).into_iter().chain(o.long.as_ref().map(|l| format!("--{l}")))
            {
                let _ = writeln!(out, "            ,@('{spelling}', '{}')", ps_quote(&o.help));
            }
        }
        out.push_str("        )\n");
    };
    entry(&mut out, "", root);
    for c in commands {
        entry(&mut out, &c.name, c);
    }
    out.push_str("    }\n    $words = @{\n");
    for c in commands {
        if let Value::Words(words) = &c.first {
            let list = words.iter().map(|w| format!("'{w}'")).collect::<Vec<_>>().join(", ");
            let _ = writeln!(out, "        '{}' = @({list})", c.name);
        }
    }
    out.push_str("    }\n");
    out.push_str(
        "    $elements = @($commandAst.CommandElements | Select-Object -Skip 1 | ForEach-Object { $_.ToString() })\n\
         \x20   $command = $null\n\
         \x20   foreach ($element in $elements) {\n\
         \x20       if ($element -eq $wordToComplete -or $element.StartsWith('-')) { continue }\n\
         \x20       if ($aliases.ContainsKey($element)) { $command = $aliases[$element]; break }\n\
         \x20       if ($commands.ContainsKey($element)) { $command = $element; break }\n\
         \x20   }\n\
         \x20   $results = @()\n\
         \x20   if ($wordToComplete.StartsWith('-')) {\n\
         \x20       $key = if ($command) { $command } else { '' }\n\
         \x20       foreach ($option in $options[$key]) { if ($option[0] -like \"$wordToComplete*\") { $results += , @($option[0], $option[1]) } }\n\
         \x20   } elseif (-not $command) {\n\
         \x20       foreach ($name in $commands.Keys + $aliases.Keys) {\n\
         \x20           if ($name -like \"$wordToComplete*\") {\n\
         \x20               $summary = if ($commands.ContainsKey($name)) { $commands[$name] } else { $commands[$aliases[$name]] }\n\
         \x20               $results += , @($name, $summary)\n\
         \x20           }\n\
         \x20       }\n\
         \x20   } elseif ($words.ContainsKey($command)) {\n\
         \x20       foreach ($word in $words[$command]) { if ($word -like \"$wordToComplete*\") { $results += , @($word, $word) } }\n\
         \x20   }\n\
         \x20   $results | Sort-Object { $_[0] } | ForEach-Object {\n\
         \x20       [System.Management.Automation.CompletionResult]::new($_[0], $_[0], 'ParameterValue', $_[1])\n\
         \x20   }\n\
         }\n",
    );
    out
}

/// `text` inside single quotes in PowerShell.
fn ps_quote(text: &str) -> String {
    text.replace('\'', "''")
}

// --- burdin man -----------------------------------------------------------------------------------------------------

/// `burdin man [<command>] [--out <dir>]`.
pub(crate) fn run_man(rest: &[String]) -> ExitCode {
    let mut word: Option<&str> = None;
    let mut out_dir: Option<&str> = None;
    let mut args = rest.iter();
    while let Some(arg) = args.next() {
        if arg == "--out" {
            match args.next() {
                Some(dir) => out_dir = Some(dir),
                None => return cli::usage_error("man", "`--out` needs a directory"),
            }
        } else if let Some(dir) = arg.strip_prefix("--out=") {
            out_dir = Some(dir);
        } else if arg.starts_with('-') {
            return cli::usage_error("man", &format!("unknown option `{arg}` for `burdin man`"));
        } else if let Some(first) = word {
            return cli::usage_error("man", &format!("`burdin man` takes one command, got `{first}` and `{arg}`"));
        } else {
            word = Some(arg);
        }
    }
    let (root, commands) = model();
    let selected = match word {
        None => None,
        Some(word) => match commands.iter().find(|c| c.words().contains(&word)) {
            Some(c) => Some(c),
            None => {
                return cli::usage_error("man", &format!("`{word}` is not a command; `burdin commands` lists them"));
            }
        },
    };
    let Some(dir) = out_dir else {
        print!("{}", page(selected.unwrap_or(&root), &commands));
        return ExitCode::SUCCESS;
    };
    let dir = std::path::Path::new(dir);
    if let Err(error) = std::fs::create_dir_all(dir) {
        eprintln!("error: cannot create `{}`: {error}", dir.display());
        return ExitCode::from(2);
    }
    let pages: Vec<&Cmd> = match selected {
        Some(c) => vec![c],
        None => std::iter::once(&root).chain(commands.iter()).collect(),
    };
    for c in pages {
        let file = dir.join(format!("{}.1", page_name(c)));
        if let Err(error) = std::fs::write(&file, page(c, &commands)) {
            eprintln!("error: cannot write `{}`: {error}", file.display());
            return ExitCode::from(2);
        }
        println!("{}", file.display());
    }
    ExitCode::SUCCESS
}

/// `burdin` for the root and `burdin-build` for a command.
fn page_name(c: &Cmd) -> String {
    if c.name == "burdin" { "burdin".to_string() } else { format!("burdin-{}", c.name) }
}

/// `text` as roff: `-` and `\` are escaped, and a line that would start a request is shielded.
fn roff(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('-', "\\-");
    escaped
        .lines()
        .map(
            |line| {
                if line.starts_with('.') || line.starts_with('\'') { format!("\\&{line}") } else { line.to_string() }
            },
        )
        .collect::<Vec<_>>()
        .join("\n")
}

/// The manual page of one command (or of `burdin` itself, the root), in roff.
fn page(c: &Cmd, commands: &[Cmd]) -> String {
    let name = page_name(c);
    let is_root = c.name == "burdin";
    let mut out = String::new();
    let _ = writeln!(out, ".TH {} 1 \"\" \"burdin\" \"Burdin Manual\"", name.to_ascii_uppercase().replace('-', "\\-"));
    let _ = writeln!(out, ".SH NAME\n{} \\- {}", roff(&name), roff(&c.about));
    out.push_str(".SH SYNOPSIS\n.nf\n");
    for line in c.usage.lines().filter(|l| !l.trim().is_empty()) {
        let _ = writeln!(out, "{}", roff(line.trim()));
    }
    out.push_str(".fi\n");
    if is_root {
        out.push_str(".SH COMMANDS\n");
        for command in commands {
            let aliases = if command.aliases.is_empty() {
                String::new()
            } else {
                format!(" (alias: {})", command.aliases.join(", "))
            };
            let _ = writeln!(
                out,
                ".TP\n\\fB{}\\fR(1)\n{}{}",
                roff(&page_name(command)),
                roff(&command.about),
                roff(&aliases)
            );
        }
    } else if !c.aliases.is_empty() {
        let _ = writeln!(out, ".SH ALIASES\n{}", roff(&c.aliases.join(", ")));
    }
    if !c.positionals.is_empty() {
        out.push_str(".SH ARGUMENTS\n");
        for p in &c.positionals {
            let _ = writeln!(out, ".TP\n\\fI{}\\fR\n{}", roff(&p.name), roff(&p.help));
        }
    }
    if !c.opts.is_empty() {
        out.push_str(".SH OPTIONS\n");
        for o in &c.opts {
            let mut spellings: Vec<String> = Vec::new();
            spellings.extend(o.short.map(|s| format!("\\fB\\-{s}\\fR")));
            spellings.extend(o.long.as_ref().map(|l| format!("\\fB\\-\\-{}\\fR", roff(l))));
            let value =
                if o.value == Value::None { String::new() } else { format!(" \\fI{}\\fR", roff(&o.value_name)) };
            let _ = writeln!(out, ".TP\n{}{value}\n{}", spellings.join(", "), roff(&o.help));
        }
    }
    let notes = if is_root { cli::ENVIRONMENT.to_string() } else { c.after_help.clone() };
    if !notes.trim().is_empty() {
        let heading = if is_root { "ENVIRONMENT" } else { "NOTES" };
        // Prose is filled; a block with indented lines (a table of variables, install lines) keeps its layout.
        let (open, close) = if notes.lines().any(|l| l.starts_with(' ')) { (".nf\n", "\n.fi") } else { ("", "") };
        let _ = writeln!(out, ".SH {heading}\n{open}{}{close}", roff(notes.trim_end()));
    }
    let see_also = if is_root { r"\fBburdin\-build\fR(1)" } else { r"\fBburdin\fR(1)" };
    let _ = writeln!(out, ".SH \"SEE ALSO\"\n{see_also}");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_of_the_tree_is_modelled_in_help_order() {
        let (root, commands) = model();
        assert_eq!(root.name, "burdin");
        assert_eq!(commands.first().map(|c| c.name.as_str()), Some("build"));
        assert_eq!(commands.last().map(|c| c.name.as_str()), Some("help"));
        let help = commands.iter().find(|c| c.name == "help").unwrap();
        assert!(matches!(&help.first, Value::Words(words) if words.contains(&"build".to_string())));
    }

    #[test]
    fn value_names_with_bars_are_alternatives() {
        assert_eq!(alternatives("auto|always|never").unwrap(), ["auto", "always", "never"]);
        assert!(alternatives("file.bd | package directory").is_none());
        assert!(alternatives("dir").is_none());
    }

    #[test]
    fn quoting_follows_each_shell() {
        assert_eq!(sh_quote("it's"), r"it'\''s");
        assert_eq!(fish_quote(r"it's a\b"), r"it\'s a\\b");
        assert_eq!(ps_quote("it's"), "it''s");
    }

    #[test]
    fn roff_escapes_hyphens_and_shields_requests() {
        assert_eq!(roff(r"a-b\c"), r"a\-b\\c");
        assert_eq!(roff(".TH x\n'y"), "\\&.TH x\n\\&'y");
    }
}
