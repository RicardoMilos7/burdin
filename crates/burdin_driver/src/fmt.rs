//! `burdin fmt`: the formatter's command line (`spec/fmt.md`, FM12). It formats files in place, checks them for CI, or
//! filters standard input to standard output for editors. The formatting itself is `burdin_fmt`; this module finds
//! the files, tells the formatter how to group `use` declarations, and reports.

use crate::package;
use crate::workspace;
use crate::{
    ColorChoice, DiagnosticOptions, flag_without_value, jobs_or_default, option_value, parse_color, parse_format,
    parse_jobs, parse_number,
};
use crate::{render_options, source_path_text};
use burdin_diag::SourceMap;
use burdin_fmt::{FormatError, Options, PartialFormat, UseGroups};
use std::collections::HashMap;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// What the command line asked for.
#[derive(Debug, Default)]
struct FmtArgs {
    paths: Vec<PathBuf>,
    check: bool,
    diff: bool,
    stdin: bool,
    stdin_filepath: Option<PathBuf>,
    range: Option<(usize, usize)>,
    /// `-j`: the most files formatted at once.
    jobs: Option<usize>,
    diagnostics: DiagnosticOptions,
    /// `-p`, `--workspace`, and `--exclude`: the members whose directories to format (`spec/workspaces.md`, WS13).
    packages: Vec<String>,
    workspace: bool,
    exclude: Vec<String>,
}

impl FmtArgs {
    /// Whether a selection flag was given, so the paths come from the workspace instead of the command line.
    fn selects(&self) -> bool {
        !self.packages.is_empty() || self.workspace || !self.exclude.is_empty()
    }
}

fn parse_fmt_args(argv: &[String]) -> Result<FmtArgs, String> {
    let mut args = FmtArgs::default();
    let mut it = argv.iter();
    while let Some(raw) = it.next() {
        let (a, inline) = match raw.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            // `-j4` is `-j 4`, as in cargo and make.
            _ if raw.len() > 2 && raw.starts_with("-j") => ("-j", Some(&raw[2..])),
            _ => (raw.as_str(), None),
        };
        match a {
            "--check" => args.check = flag_without_value(a, inline)?,
            "--diff" => args.diff = flag_without_value(a, inline)?,
            "--stdin" => args.stdin = flag_without_value(a, inline)?,
            "-j" | "--jobs" => args.jobs = Some(parse_jobs(&mut it, inline, a)?),
            "-p" | "--package" => args.packages.push(option_value(&mut it, inline, a, "a package name")?),
            "--workspace" => args.workspace = flag_without_value(a, inline)?,
            "--exclude" => args.exclude.push(option_value(&mut it, inline, a, "a member name")?),
            "--stdin-filepath" => args.stdin_filepath = Some(option_value(&mut it, inline, a, "a path")?.into()),
            "--range" => {
                let value = option_value(&mut it, inline, a, "a byte range such as 10:200")?;
                args.range = Some(parse_range(&value)?);
            }
            "--diagnostic-format" => {
                let format = parse_format(&option_value(&mut it, inline, a, "a value")?)?;
                if format == burdin_diag::DiagnosticFormat::Sarif {
                    // `fmt` reports each file as it goes, and a SARIF log is one document for a whole run.
                    return Err("`burdin fmt` does not support `--diagnostic-format sarif`; use human, short, or json"
                        .to_string());
                }
                args.diagnostics.format = format;
            }
            "--color" => args.diagnostics.color = parse_color(&option_value(&mut it, inline, a, "a value")?)?,
            "--no-color" => {
                flag_without_value(a, inline)?;
                args.diagnostics.color = ColorChoice::Never;
            }
            "--width" => {
                let value = option_value(&mut it, inline, a, "a number")?;
                args.diagnostics.width = Some(parse_number(a, &value)?);
            }
            "--error-limit" => {
                let value = option_value(&mut it, inline, a, "a number")?;
                let limit = parse_number(a, &value)?;
                args.diagnostics.error_limit = (limit > 0).then_some(limit);
            }
            _ if a.starts_with('-') && a != "-" => return Err(format!("unknown option `{a}`")),
            _ => args.paths.push(PathBuf::from(a)),
        }
    }
    if args.selects() && (args.stdin || !args.paths.is_empty()) {
        return Err(
            "`-p`, `--workspace`, and `--exclude` select the packages to format; they cannot be combined with paths \
             or `--stdin`"
                .to_string(),
        );
    }
    if args.stdin {
        if !args.paths.is_empty() {
            return Err("`--stdin` formats standard input; it does not take files".to_string());
        }
    } else {
        if args.stdin_filepath.is_some() {
            return Err("`--stdin-filepath` is only valid with `--stdin`".to_string());
        }
        if args.range.is_some() {
            return Err("`--range` is only valid with `--stdin`".to_string());
        }
        if args.paths.is_empty() && !args.selects() {
            args.paths.push(PathBuf::from("."));
        }
    }
    Ok(args)
}

/// `lo:hi`, two byte offsets with `lo <= hi`.
fn parse_range(value: &str) -> Result<(usize, usize), String> {
    let bad = || format!("`--range` needs two byte offsets such as `10:200`, got `{value}`");
    let (lo, hi) = value.split_once(':').ok_or_else(bad)?;
    let (lo, hi): (usize, usize) = (lo.trim().parse().map_err(|_| bad())?, hi.trim().parse().map_err(|_| bad())?);
    if lo > hi {
        return Err(format!("`--range` must not end before it starts, got `{value}`"));
    }
    Ok((lo, hi))
}

pub(crate) fn run(argv: &[String]) -> ExitCode {
    let mut args = match parse_fmt_args(argv) {
        Ok(args) => args,
        Err(message) => return crate::cli::usage_error("fmt", &message),
    };
    if args.selects() {
        // The selection is found from the working directory: the workspace it belongs to (WS13).
        let flags = workspace::Flags { packages: &args.packages, workspace: args.workspace, exclude: &args.exclude };
        args.paths = match workspace::choose(Path::new("."), flags, false) {
            Ok(workspace::Scope::Members { members, .. }) => members.into_iter().map(|member| member.dir).collect(),
            Ok(workspace::Scope::Standalone) => vec![PathBuf::from(".")],
            Err(workspace::Failure::Usage(message)) => return crate::cli::usage_error("fmt", &message),
            Err(workspace::Failure::Error(message)) => {
                eprintln!("error: {message}");
                return ExitCode::from(1);
            }
        };
    }
    if args.stdin { run_stdin(&args) } else { run_files(&args) }
}

/// The `use` grouping for a file: the standard library's module names, and the dependencies of the package the file is
/// in (the nearest `burdin.toml` above it). `burdin fix` formats what it touched with the same grouping (FX8).
pub(crate) struct Grouping {
    std_modules: Vec<String>,
    manifests: HashMap<PathBuf, Vec<String>>,
}

impl Grouping {
    pub(crate) fn new() -> Grouping {
        Grouping { std_modules: package::std_module_names(), manifests: HashMap::new() }
    }

    pub(crate) fn options_for(&mut self, file: &Path) -> Options {
        let dependencies = match package::manifest_dir(file) {
            Some(dir) => self.manifests.entry(dir.clone()).or_insert_with(|| package::dependency_names(&dir)).clone(),
            None => Vec::new(),
        };
        Options { groups: UseGroups { std_modules: self.std_modules.clone(), dependencies } }
    }
}

/// What formatting one source came to.
enum Outcome {
    Formatted(String),
    /// The source has syntax errors; the diagnostics are already printed, and any valid items may have been formatted.
    Rejected(Option<String>),
    /// The formatter failed on a valid source; the message is already printed.
    Failed,
}

fn format_one(name: &str, text: &str, options: &Options, range: Option<(usize, usize)>, args: &FmtArgs) -> Outcome {
    let result = match range {
        Some((lo, hi)) => burdin_fmt::format_range(text, lo, hi, options),
        None => burdin_fmt::format_source(text, options),
    };
    report(name, text, result, args)
}

/// Prints what went wrong with one source, if anything, and says what formatting it came to.
fn report(name: &str, text: &str, result: Result<String, FormatError>, args: &FmtArgs) -> Outcome {
    match result {
        Ok(out) => Outcome::Formatted(out),
        Err(FormatError::Syntax(diags)) => {
            print_syntax_error(name, text, &diags, args);
            eprintln!("error: {name} was not formatted because it has syntax errors");
            Outcome::Rejected(None)
        }
        Err(FormatError::Internal(message)) => {
            eprintln!("error: the formatter could not format {name}, which is left as it is: {message}");
            eprintln!("this is a bug in `burdin fmt`; please report it with the file");
            Outcome::Failed
        }
    }
}

fn print_syntax_error(name: &str, text: &str, diags: &burdin_diag::Diagnostics, args: &FmtArgs) {
    let mut sources = SourceMap::default();
    sources.add(name.to_string(), text.to_string());
    let render = render_options(&args.diagnostics, std::io::stderr().is_terminal());
    eprint!("{}", diags.render_with(&sources, &render).text);
}

fn report_partial(name: &str, text: &str, result: Result<String, PartialFormat>, args: &FmtArgs) -> Outcome {
    match result {
        Ok(out) => Outcome::Formatted(out),
        Err(PartialFormat::Syntax { diags, output }) => {
            print_syntax_error(name, text, &diags, args);
            let changed = output.as_ref().is_some_and(|out| out != text);
            if changed {
                eprintln!("error: {name} has syntax errors; only the valid items were formatted");
            } else {
                eprintln!("error: {name} was not formatted because it has syntax errors");
            }
            Outcome::Rejected(output)
        }
        Err(PartialFormat::Internal(message)) => {
            eprintln!("error: the formatter could not format {name}, which is left as it is: {message}");
            eprintln!("this is a bug in `burdin fmt`; please report it with the file");
            Outcome::Failed
        }
    }
}

/// One file read and formatted by a worker, before anything about it is printed or written.
type Formatted = Result<(String, Result<String, PartialFormat>), std::io::Error>;

/// Reads and formats `files` on up to `jobs` threads (0 is the machine's parallelism). Each worker takes the next
/// file from a shared counter; the results come back in the order of `files`, so what is printed and written next
/// does not depend on the thread count (issue #773).
fn format_all(files: &[(PathBuf, Options)], jobs: usize) -> Vec<Formatted> {
    let format = |(file, options): &(PathBuf, Options)| -> Formatted {
        let text = std::fs::read_to_string(file)?;
        let result = burdin_fmt::format_partial(&text, options);
        Ok((text, result))
    };
    let workers = burdin_codegen::resolve_jobs(jobs).min(files.len());
    if workers <= 1 {
        return files.iter().map(format).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<Formatted>>> = files.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(file) = files.get(index) else { break };
                    let result = format(file);
                    *slots[index].lock().expect("a formatting thread panicked") = Some(result);
                }
            });
        }
    });
    slots.into_iter().map(|slot| slot.into_inner().expect("a formatting thread panicked").expect("formatted")).collect()
}

fn run_stdin(args: &FmtArgs) -> ExitCode {
    let mut bytes = Vec::new();
    if let Err(e) = std::io::stdin().read_to_end(&mut bytes) {
        eprintln!("error: cannot read standard input: {e}");
        return ExitCode::from(2);
    }
    let Ok(text) = String::from_utf8(bytes) else {
        eprintln!("error: standard input is not valid UTF-8");
        return ExitCode::from(2);
    };
    let path = args.stdin_filepath.clone().unwrap_or_else(|| PathBuf::from("<stdin>"));
    let options = Grouping::new().options_for(&path);
    let name = source_path_text(&path);
    match format_one(&name, &text, &options, args.range, args) {
        Outcome::Formatted(out) if args.check || args.diff => {
            if out == text {
                ExitCode::SUCCESS
            } else {
                if args.diff {
                    print!("{}", burdin_diag::edit::unified_diff(&crate::lint::diff_path(&path), &text, &out));
                } else {
                    println!("{name}");
                }
                ExitCode::from(1)
            }
        }
        Outcome::Formatted(out) => {
            let mut stdout = std::io::stdout().lock();
            if stdout.write_all(out.as_bytes()).and_then(|_| stdout.flush()).is_err() {
                eprintln!("error: cannot write to standard output");
                return ExitCode::from(2);
            }
            ExitCode::SUCCESS
        }
        Outcome::Rejected(_) | Outcome::Failed => ExitCode::from(2),
    }
}

fn run_files(args: &FmtArgs) -> ExitCode {
    let mut files: Vec<PathBuf> = Vec::new();
    for path in &args.paths {
        if let Err(message) = collect(path, &mut files) {
            eprintln!("error: {message}");
            return ExitCode::from(2);
        }
    }
    let mut seen = std::collections::HashSet::new();
    files.retain(|f| seen.insert(f.canonicalize().unwrap_or_else(|_| f.clone())));
    let mut grouping = Grouping::new();
    let jobs: Vec<(PathBuf, Options)> = files.iter().map(|file| (file.clone(), grouping.options_for(file))).collect();
    let results = format_all(&jobs, jobs_or_default(args.jobs));
    let dry_run = args.check || args.diff;
    let (mut differing, mut failed) = (0usize, 0usize);
    for (file, result) in files.iter().zip(results) {
        let (text, result) = match result {
            Ok(formatted) => formatted,
            Err(e) => {
                eprintln!("error: cannot read {}: {e}", file.display());
                failed += 1;
                continue;
            }
        };
        let name = file.display().to_string();
        match report_partial(&name, &text, result, args) {
            Outcome::Formatted(out) if out == text => {}
            Outcome::Formatted(out) => {
                differing += 1;
                if !dry_run && let Err(e) = std::fs::write(file, &out) {
                    eprintln!("error: cannot write {}: {e}", file.display());
                    failed += 1;
                    continue;
                }
                if args.diff {
                    print!("{}", burdin_diag::edit::unified_diff(&crate::lint::diff_path(file), &text, &out));
                } else {
                    println!("{name}");
                }
            }
            Outcome::Rejected(partial) => {
                if let Some(out) = partial
                    && out != text
                    && !dry_run
                    && std::fs::write(file, &out).is_ok()
                {
                    println!("{name}");
                }
                failed += 1;
            }
            Outcome::Failed => failed += 1,
        }
    }
    if failed > 0 {
        return ExitCode::from(2);
    }
    if dry_run && differing > 0 {
        eprintln!(
            "{differing} file{} would be reformatted; run `burdin fmt` to fix",
            if differing == 1 { "" } else { "s" }
        );
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

/// An active `[fmt] exclude` scope: the manifest's canonical directory and its patterns.
struct ExcludeScope {
    root: PathBuf,
    target: PathBuf,
    patterns: Vec<String>,
}

fn scope_for(dir: &Path) -> Result<Option<ExcludeScope>, String> {
    if !dir.join("burdin.toml").is_file() {
        return Ok(None);
    }
    let patterns = package::fmt_exclude(dir)?;
    let root = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let target = burdin_query::workspace::target_dir(&root);
    let target = target.canonicalize().unwrap_or(target);
    Ok(Some(ExcludeScope { root, target, patterns }))
}

fn initial_scopes(dir: &Path) -> Result<Vec<ExcludeScope>, String> {
    let canonical = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let mut ancestors: Vec<&Path> = canonical.ancestors().collect();
    ancestors.reverse();
    let mut scopes = Vec::new();
    for ancestor in ancestors {
        if let Some(scope) = scope_for(ancestor)? {
            scopes.push(scope);
        }
    }
    Ok(scopes)
}

fn relative_slash(base: &Path, path: &Path) -> Option<String> {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let rel = canonical.strip_prefix(base).ok()?;
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    if parts.is_empty() { None } else { Some(parts.join("/")) }
}

fn is_excluded(path: &Path, is_dir: bool, scopes: &[ExcludeScope]) -> bool {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    for scope in scopes {
        if is_dir && canonical == scope.target {
            return true;
        }
        if !scope.patterns.is_empty()
            && let Some(rel) = relative_slash(&scope.root, &canonical)
            && scope.patterns.iter().any(|p| burdin_pkg::archive::pattern_selects(p, &rel))
        {
            return true;
        }
    }
    false
}

/// The `.bd` files a command-line path stands for: the file itself, or every `.bd` file under a directory, skipping
/// hidden directories, `target` (build output), and paths excluded by `[fmt] exclude` in `burdin.toml`.
fn collect(path: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if path.is_file() {
        out.push(path.to_path_buf());
        return Ok(());
    }
    if !path.is_dir() {
        return Err(format!("cannot open {}: no such file or directory", path.display()));
    }
    let scopes = initial_scopes(path)?;
    collect_dir(path, &scopes, out)
}

fn collect_dir(dir: &Path, scopes: &[ExcludeScope], out: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for entry in entries {
        let name = entry.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let is_dir = entry.is_dir();
        if is_dir && (name.starts_with('.') || name == "target") {
            continue;
        }
        if !is_dir && !entry.extension().is_some_and(|e| e == "bd") {
            continue;
        }
        if is_excluded(&entry, is_dir, scopes) {
            continue;
        }
        if is_dir {
            if let Some(child_scope) = scope_for(&entry)? {
                let mut child_scopes: Vec<ExcludeScope> = scopes
                    .iter()
                    .map(|s| ExcludeScope {
                        root: s.root.clone(),
                        target: s.target.clone(),
                        patterns: s.patterns.clone(),
                    })
                    .collect();
                child_scopes.push(child_scope);
                collect_dir(&entry, &child_scopes, out)?;
            } else {
                collect_dir(&entry, scopes, out)?;
            }
        } else {
            out.push(entry);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<FmtArgs, String> {
        parse_fmt_args(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn no_path_means_the_current_directory() {
        assert_eq!(parse(&[]).unwrap().paths, vec![PathBuf::from(".")]);
    }

    #[test]
    fn stdin_options_need_stdin() {
        assert!(parse(&["a.bd", "--range", "1:2"]).unwrap_err().contains("only valid with `--stdin`"));
        assert!(parse(&["--stdin", "a.bd"]).unwrap_err().contains("does not take files"));
        let args = parse(&["--stdin", "--range=3:9", "--stdin-filepath", "x.bd"]).unwrap();
        assert_eq!(args.range, Some((3, 9)));
    }

    #[test]
    fn jobs_take_a_positive_number() {
        assert_eq!(parse(&["-j", "4"]).unwrap().jobs, Some(4));
        assert_eq!(parse(&["--jobs=1", "src"]).unwrap().jobs, Some(1));
        assert!(parse(&["-j", "0"]).unwrap_err().contains("at least 1"));
    }

    #[test]
    fn a_range_needs_two_offsets_in_order() {
        assert!(parse_range("5").is_err());
        assert!(parse_range("9:3").is_err());
        assert_eq!(parse_range("0:10").unwrap(), (0, 10));
    }

    #[test]
    fn diff_and_check_flags_parse() {
        let args = parse(&["--diff"]).unwrap();
        assert!(args.diff && !args.check);
        let args = parse(&["--check", "--diff", "--stdin"]).unwrap();
        assert!(args.diff && args.check && args.stdin);
    }
}
