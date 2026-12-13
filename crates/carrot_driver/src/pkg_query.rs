//! `carrot update`, `carrot tree`, and `carrot metadata` (`spec/packages.md`, PKG44-PKG46).

use carrot_pkg::metadata::{MetadataOptions, collect_metadata};
use carrot_pkg::tree::{EdgeKind, TreeOptions, render_tree};
use carrot_pkg::update::{UpdateOptions, update};
use std::path::PathBuf;
use std::process::ExitCode;

/// `carrot update [<dir>] [-p|--package <name>] [--dry-run] [--offline]`.
pub(crate) fn run_update(argv: &[String]) -> ExitCode {
    let mut dir: Option<PathBuf> = None;
    let mut opts = UpdateOptions::default();
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        match arg.as_str() {
            "-h" | "--help" => {
                crate::cli::print_help("update");
                return ExitCode::SUCCESS;
            }
            "--dry-run" => opts.dry_run = true,
            "--offline" => opts.offline = true,
            "-p" | "--package" => {
                i += 1;
                let Some(name) = argv.get(i) else {
                    eprintln!("error: `--package` requires a package name");
                    return ExitCode::from(2);
                };
                opts.package = Some(name.clone());
            }
            other if other.starts_with("--package=") => {
                opts.package = Some(other["--package=".len()..].to_string());
            }
            other if other.starts_with('-') => {
                eprintln!("error: unknown option `{other}` for `carrot update`");
                return ExitCode::from(2);
            }
            positional => {
                if dir.is_some() {
                    eprintln!("error: unexpected argument `{positional}` for `carrot update`");
                    return ExitCode::from(2);
                }
                dir = Some(PathBuf::from(positional));
            }
        }
        i += 1;
    }
    let dir = dir.unwrap_or_else(|| PathBuf::from("."));
    if !dir.join("carrot.toml").is_file() {
        eprintln!("error: {} is not a package: it has no carrot.toml", carrot_query::package::source_path_text(&dir));
        return ExitCode::from(1);
    }
    match update(&dir, &opts) {
        Ok(report) if report.changes.is_empty() => {
            println!("Dependencies are up to date");
            ExitCode::SUCCESS
        }
        Ok(report) => {
            let verb = if opts.dry_run { "Would update" } else { "Updated" };
            for change in &report.changes {
                println!("{verb} `{}` {} -> {}", change.name, change.before, change.after);
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

pub fn run_audit(args: &[String]) -> ExitCode {
    let mut dir = PathBuf::from(".");
    let mut dir_set = false;
    let mut db: Option<String> = None;
    let mut offline = false;
    let mut no_fetch = false;
    let mut unsafe_mode = false;
    let mut json = false;
    let mut ignore = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --db requires a path or URL");
                    return ExitCode::from(1);
                }
                db = Some(args[i].clone());
            }
            "--offline" => offline = true,
            "--no-fetch" => no_fetch = true,
            "--unsafe" => unsafe_mode = true,
            "--json" => json = true,
            "--ignore" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --ignore requires an advisory ID");
                    return ExitCode::from(1);
                }
                ignore.push(args[i].clone());
            }
            arg if !arg.starts_with('-') && !dir_set => {
                dir = PathBuf::from(arg);
                dir_set = true;
            }
            other => {
                eprintln!("error: unknown option `{other}` for `carrot audit`");
                return ExitCode::from(1);
            }
        }
        i += 1;
    }

    if unsafe_mode {
        match carrot_pkg::unsafe_report::audit_unsafe(&dir) {
            Ok(report) => {
                if json {
                    println!("{}", report.format_json());
                } else {
                    print!("{}", report.format_human());
                }
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(1);
            }
        }
    }

    let opts = carrot_pkg::audit::AuditOptions { db, offline, no_fetch, json, ignore };
    match carrot_pkg::audit::audit_lockfile(&dir, &opts) {
        Ok(report) => {
            if json {
                println!("{}", report.format_json());
            } else {
                print!("{}", report.format_human());
            }
            if report.has_findings() { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

pub fn run_deny(args: &[String]) -> ExitCode {
    let mut dir = PathBuf::from(".");
    let mut dir_set = false;
    let mut check = carrot_pkg::deny::DenyCheck::All;
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--licenses" => check = carrot_pkg::deny::DenyCheck::Licenses,
            "--sources" => check = carrot_pkg::deny::DenyCheck::Sources,
            "--bans" => check = carrot_pkg::deny::DenyCheck::Bans,
            "--json" => json = true,
            a if !a.starts_with('-') && !dir_set => {
                dir = PathBuf::from(a);
                dir_set = true;
            }
            other => {
                eprintln!("error: unknown option `{other}` for `carrot deny`");
                return ExitCode::from(1);
            }
        }
    }
    match carrot_pkg::deny::check_policy(&dir, check) {
        Ok(report) => {
            if json {
                println!("{}", report.format_json());
            } else {
                print!("{}", report.format_human());
            }
            if report.has_errors() { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// `carrot tree [<dir>] [--depth <n>] [--duplicates] [--invert <pkg>] [--edges <normal|dev|all>]`.
pub(crate) fn run_tree(argv: &[String]) -> ExitCode {
    let mut dir: Option<PathBuf> = None;
    let mut opts = TreeOptions::default();
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        match arg.as_str() {
            "-h" | "--help" => {
                crate::cli::print_help("tree");
                return ExitCode::SUCCESS;
            }
            "--duplicates" | "-d" => opts.duplicates = true,
            "--depth" => {
                i += 1;
                let Some(val) = argv.get(i) else {
                    eprintln!("error: `--depth` requires a non-negative integer");
                    return ExitCode::from(2);
                };
                match val.parse::<usize>() {
                    Ok(n) => opts.depth = Some(n),
                    Err(_) => {
                        eprintln!("error: invalid `--depth` value `{val}`");
                        return ExitCode::from(2);
                    }
                }
            }
            other if other.starts_with("--depth=") => {
                let val = &other["--depth=".len()..];
                match val.parse::<usize>() {
                    Ok(n) => opts.depth = Some(n),
                    Err(_) => {
                        eprintln!("error: invalid `--depth` value `{val}`");
                        return ExitCode::from(2);
                    }
                }
            }
            "--invert" | "-i" => {
                i += 1;
                let Some(pkg) = argv.get(i) else {
                    eprintln!("error: `--invert` requires a package name");
                    return ExitCode::from(2);
                };
                opts.invert = Some(pkg.clone());
            }
            other if other.starts_with("--invert=") => {
                opts.invert = Some(other["--invert=".len()..].to_string());
            }
            "--edges" | "-e" => {
                i += 1;
                let Some(val) = argv.get(i) else {
                    eprintln!("error: `--edges` requires `normal`, `dev`, or `all`");
                    return ExitCode::from(2);
                };
                match parse_edges(val) {
                    Ok(kind) => opts.edges = kind,
                    Err(msg) => {
                        eprintln!("error: {msg}");
                        return ExitCode::from(2);
                    }
                }
            }
            other if other.starts_with("--edges=") => {
                let val = &other["--edges=".len()..];
                match parse_edges(val) {
                    Ok(kind) => opts.edges = kind,
                    Err(msg) => {
                        eprintln!("error: {msg}");
                        return ExitCode::from(2);
                    }
                }
            }
            other if other.starts_with('-') => {
                eprintln!("error: unknown option `{other}` for `carrot tree`");
                return ExitCode::from(2);
            }
            positional => {
                if dir.is_some() {
                    eprintln!("error: unexpected argument `{positional}` for `carrot tree`");
                    return ExitCode::from(2);
                }
                dir = Some(PathBuf::from(positional));
            }
        }
        i += 1;
    }
    let dir = dir.unwrap_or_else(|| PathBuf::from("."));
    if !dir.join("carrot.toml").is_file() {
        eprintln!("error: {} is not a package: it has no carrot.toml", carrot_query::package::source_path_text(&dir));
        return ExitCode::from(1);
    }
    match render_tree(&dir, &opts) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

pub fn run_audit(args: &[String]) -> ExitCode {
    let mut dir = PathBuf::from(".");
    let mut dir_set = false;
    let mut db: Option<String> = None;
    let mut offline = false;
    let mut no_fetch = false;
    let mut unsafe_mode = false;
    let mut json = false;
    let mut ignore = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --db requires a path or URL");
                    return ExitCode::from(1);
                }
                db = Some(args[i].clone());
            }
            "--offline" => offline = true,
            "--no-fetch" => no_fetch = true,
            "--unsafe" => unsafe_mode = true,
            "--json" => json = true,
            "--ignore" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --ignore requires an advisory ID");
                    return ExitCode::from(1);
                }
                ignore.push(args[i].clone());
            }
            arg if !arg.starts_with('-') && !dir_set => {
                dir = PathBuf::from(arg);
                dir_set = true;
            }
            other => {
                eprintln!("error: unknown option `{other}` for `carrot audit`");
                return ExitCode::from(1);
            }
        }
        i += 1;
    }

    if unsafe_mode {
        match carrot_pkg::unsafe_report::audit_unsafe(&dir) {
            Ok(report) => {
                if json {
                    println!("{}", report.format_json());
                } else {
                    print!("{}", report.format_human());
                }
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(1);
            }
        }
    }

    let opts = carrot_pkg::audit::AuditOptions { db, offline, no_fetch, json, ignore };
    match carrot_pkg::audit::audit_lockfile(&dir, &opts) {
        Ok(report) => {
            if json {
                println!("{}", report.format_json());
            } else {
                print!("{}", report.format_human());
            }
            if report.has_findings() { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

pub fn run_deny(args: &[String]) -> ExitCode {
    let mut dir = PathBuf::from(".");
    let mut dir_set = false;
    let mut check = carrot_pkg::deny::DenyCheck::All;
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--licenses" => check = carrot_pkg::deny::DenyCheck::Licenses,
            "--sources" => check = carrot_pkg::deny::DenyCheck::Sources,
            "--bans" => check = carrot_pkg::deny::DenyCheck::Bans,
            "--json" => json = true,
            a if !a.starts_with('-') && !dir_set => {
                dir = PathBuf::from(a);
                dir_set = true;
            }
            other => {
                eprintln!("error: unknown option `{other}` for `carrot deny`");
                return ExitCode::from(1);
            }
        }
    }
    match carrot_pkg::deny::check_policy(&dir, check) {
        Ok(report) => {
            if json {
                println!("{}", report.format_json());
            } else {
                print!("{}", report.format_human());
            }
            if report.has_errors() { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn parse_edges(val: &str) -> Result<EdgeKind, String> {
    match val {
        "normal" => Ok(EdgeKind::Normal),
        "dev" => Ok(EdgeKind::Dev),
        "all" => Ok(EdgeKind::All),
        _ => Err(format!("invalid `--edges` value `{val}`; expected `normal`, `dev`, or `all`")),
    }
}

/// `carrot metadata [<dir>] [--format-version <n>] [--no-deps]`.
pub(crate) fn run_metadata(argv: &[String]) -> ExitCode {
    let mut dir: Option<PathBuf> = None;
    let mut opts = MetadataOptions::default();
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        match arg.as_str() {
            "-h" | "--help" => {
                crate::cli::print_help("metadata");
                return ExitCode::SUCCESS;
            }
            "--no-deps" => opts.no_deps = true,
            "--format-version" => {
                i += 1;
                let Some(val) = argv.get(i) else {
                    eprintln!("error: `--format-version` requires a version number");
                    return ExitCode::from(2);
                };
                match val.parse::<u32>() {
                    Ok(1) => opts.format_version = 1,
                    Ok(other) => {
                        eprintln!("error: unsupported `--format-version` {other}; only 1 is supported");
                        return ExitCode::from(2);
                    }
                    Err(_) => {
                        eprintln!("error: invalid `--format-version` value `{val}`");
                        return ExitCode::from(2);
                    }
                }
            }
            other if other.starts_with("--format-version=") => {
                let val = &other["--format-version=".len()..];
                match val.parse::<u32>() {
                    Ok(1) => opts.format_version = 1,
                    Ok(other) => {
                        eprintln!("error: unsupported `--format-version` {other}; only 1 is supported");
                        return ExitCode::from(2);
                    }
                    Err(_) => {
                        eprintln!("error: invalid `--format-version` value `{val}`");
                        return ExitCode::from(2);
                    }
                }
            }
            other if other.starts_with('-') => {
                eprintln!("error: unknown option `{other}` for `carrot metadata`");
                return ExitCode::from(2);
            }
            positional => {
                if dir.is_some() {
                    eprintln!("error: unexpected argument `{positional}` for `carrot metadata`");
                    return ExitCode::from(2);
                }
                dir = Some(PathBuf::from(positional));
            }
        }
        i += 1;
    }
    let dir = dir.unwrap_or_else(|| PathBuf::from("."));
    if !dir.join("carrot.toml").is_file() {
        eprintln!("error: {} is not a package: it has no carrot.toml", carrot_query::package::source_path_text(&dir));
        return ExitCode::from(1);
    }
    match collect_metadata(&dir, &opts) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

pub fn run_audit(args: &[String]) -> ExitCode {
    let mut dir = PathBuf::from(".");
    let mut dir_set = false;
    let mut db: Option<String> = None;
    let mut offline = false;
    let mut no_fetch = false;
    let mut unsafe_mode = false;
    let mut json = false;
    let mut ignore = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --db requires a path or URL");
                    return ExitCode::from(1);
                }
                db = Some(args[i].clone());
            }
            "--offline" => offline = true,
            "--no-fetch" => no_fetch = true,
            "--unsafe" => unsafe_mode = true,
            "--json" => json = true,
            "--ignore" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --ignore requires an advisory ID");
                    return ExitCode::from(1);
                }
                ignore.push(args[i].clone());
            }
            arg if !arg.starts_with('-') && !dir_set => {
                dir = PathBuf::from(arg);
                dir_set = true;
            }
            other => {
                eprintln!("error: unknown option `{other}` for `carrot audit`");
                return ExitCode::from(1);
            }
        }
        i += 1;
    }

    if unsafe_mode {
        match carrot_pkg::unsafe_report::audit_unsafe(&dir) {
            Ok(report) => {
                if json {
                    println!("{}", report.format_json());
                } else {
                    print!("{}", report.format_human());
                }
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(1);
            }
        }
    }

    let opts = carrot_pkg::audit::AuditOptions { db, offline, no_fetch, json, ignore };
    match carrot_pkg::audit::audit_lockfile(&dir, &opts) {
        Ok(report) => {
            if json {
                println!("{}", report.format_json());
            } else {
                print!("{}", report.format_human());
            }
            if report.has_findings() { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

pub fn run_deny(args: &[String]) -> ExitCode {
    let mut dir = PathBuf::from(".");
    let mut dir_set = false;
    let mut check = carrot_pkg::deny::DenyCheck::All;
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--licenses" => check = carrot_pkg::deny::DenyCheck::Licenses,
            "--sources" => check = carrot_pkg::deny::DenyCheck::Sources,
            "--bans" => check = carrot_pkg::deny::DenyCheck::Bans,
            "--json" => json = true,
            a if !a.starts_with('-') && !dir_set => {
                dir = PathBuf::from(a);
                dir_set = true;
            }
            other => {
                eprintln!("error: unknown option `{other}` for `carrot deny`");
                return ExitCode::from(1);
            }
        }
    }
    match carrot_pkg::deny::check_policy(&dir, check) {
        Ok(report) => {
            if json {
                println!("{}", report.format_json());
            } else {
                print!("{}", report.format_human());
            }
            if report.has_errors() { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}
