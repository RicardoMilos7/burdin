//! `burdin login`, `burdin publish`, `burdin yank`, and `burdin search` (`spec/packages.md`, PKG47-PKG50).

use burdin_pkg::registry::{self, PublishOptions, SearchOptions, YankOptions};
use std::path::PathBuf;
use std::process::ExitCode;

/// `burdin login <token> [--registry <name-or-url>]`.
pub(crate) fn run_login(argv: &[String]) -> ExitCode {
    let mut token: Option<String> = None;
    let mut reg: Option<String> = None;
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        match arg.as_str() {
            "-h" | "--help" => {
                crate::cli::print_help("login");
                return ExitCode::SUCCESS;
            }
            "--registry" => {
                i += 1;
                let Some(val) = argv.get(i) else {
                    eprintln!("error: `--registry` requires a value");
                    return ExitCode::from(2);
                };
                reg = Some(val.clone());
            }
            other if other.starts_with("--registry=") => {
                reg = Some(other["--registry=".len()..].to_string());
            }
            other if other.starts_with('-') => {
                eprintln!("error: unknown option `{other}` for `burdin login`");
                return ExitCode::from(2);
            }
            positional => {
                if token.is_some() {
                    eprintln!("error: unexpected argument `{positional}` for `burdin login`");
                    return ExitCode::from(2);
                }
                token = Some(positional.to_string());
            }
        }
        i += 1;
    }
    let Some(token) = token else {
        eprintln!("error: `burdin login` requires a token argument");
        return ExitCode::from(2);
    };
    match registry::login(&token, reg.as_deref()) {
        Ok(path) => {
            println!("Saved registry token to {}", burdin_query::package::source_path_text(&path));
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

/// `burdin publish [<dir>] [--registry <dir>] [--token <token>] [--dry-run]`.
pub(crate) fn run_publish(argv: &[String]) -> ExitCode {
    let mut dir: Option<PathBuf> = None;
    let mut opts = PublishOptions::default();
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        match arg.as_str() {
            "-h" | "--help" => {
                crate::cli::print_help("publish");
                return ExitCode::SUCCESS;
            }
            "--dry-run" => opts.dry_run = true,
            "--registry" => {
                i += 1;
                let Some(val) = argv.get(i) else {
                    eprintln!("error: `--registry` requires a value");
                    return ExitCode::from(2);
                };
                opts.registry = Some(val.clone());
            }
            other if other.starts_with("--registry=") => {
                opts.registry = Some(other["--registry=".len()..].to_string());
            }
            "--token" => {
                i += 1;
                let Some(val) = argv.get(i) else {
                    eprintln!("error: `--token` requires a value");
                    return ExitCode::from(2);
                };
                opts.token = Some(val.clone());
            }
            other if other.starts_with("--token=") => {
                opts.token = Some(other["--token=".len()..].to_string());
            }
            other if other.starts_with('-') => {
                eprintln!("error: unknown option `{other}` for `burdin publish`");
                return ExitCode::from(2);
            }
            positional => {
                if dir.is_some() {
                    eprintln!("error: unexpected argument `{positional}` for `burdin publish`");
                    return ExitCode::from(2);
                }
                dir = Some(PathBuf::from(positional));
            }
        }
        i += 1;
    }
    let dir = dir.unwrap_or_else(|| PathBuf::from("."));
    if !dir.join("burdin.toml").is_file() {
        eprintln!("error: {} is not a package: it has no burdin.toml", burdin_query::package::source_path_text(&dir));
        return ExitCode::from(1);
    }
    match registry::publish(&dir, &opts) {
        Ok(res) if res.dry_run => {
            println!("Verified {}@{} ({}) [dry-run]", res.name, res.version, res.checksum);
            ExitCode::SUCCESS
        }
        Ok(res) => {
            println!("Published {}@{} ({})", res.name, res.version, res.checksum);
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

/// `burdin yank <name>@<version> [--undo] [--registry <dir>] [--token <token>]`
/// or `burdin yank <name> --version <version> [--undo] ...`.
pub(crate) fn run_yank(argv: &[String]) -> ExitCode {
    let mut spec: Option<String> = None;
    let mut version: Option<String> = None;
    let mut opts = YankOptions::default();
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        match arg.as_str() {
            "-h" | "--help" => {
                crate::cli::print_help("yank");
                return ExitCode::SUCCESS;
            }
            "--undo" => opts.undo = true,
            "--version" | "--vers" => {
                i += 1;
                let Some(val) = argv.get(i) else {
                    eprintln!("error: `--version` requires a version");
                    return ExitCode::from(2);
                };
                version = Some(val.clone());
            }
            other if other.starts_with("--version=") => {
                version = Some(other["--version=".len()..].to_string());
            }
            other if other.starts_with("--vers=") => {
                version = Some(other["--vers=".len()..].to_string());
            }
            "--registry" => {
                i += 1;
                let Some(val) = argv.get(i) else {
                    eprintln!("error: `--registry` requires a value");
                    return ExitCode::from(2);
                };
                opts.registry = Some(val.clone());
            }
            other if other.starts_with("--registry=") => {
                opts.registry = Some(other["--registry=".len()..].to_string());
            }
            "--token" => {
                i += 1;
                let Some(val) = argv.get(i) else {
                    eprintln!("error: `--token` requires a value");
                    return ExitCode::from(2);
                };
                opts.token = Some(val.clone());
            }
            other if other.starts_with("--token=") => {
                opts.token = Some(other["--token=".len()..].to_string());
            }
            other if other.starts_with('-') => {
                eprintln!("error: unknown option `{other}` for `burdin yank`");
                return ExitCode::from(2);
            }
            positional => {
                if spec.is_some() {
                    eprintln!("error: unexpected argument `{positional}` for `burdin yank`");
                    return ExitCode::from(2);
                }
                spec = Some(positional.to_string());
            }
        }
        i += 1;
    }
    let Some(spec) = spec else {
        eprintln!("error: `burdin yank` requires `<name>@<version>`");
        return ExitCode::from(2);
    };
    let (name, ver) = match spec.split_once('@') {
        Some((n, v)) => (n.to_string(), v.to_string()),
        None => match version {
            Some(v) => (spec, v),
            None => {
                eprintln!("error: `burdin yank` requires `<name>@<version>` or `--version <version>`");
                return ExitCode::from(2);
            }
        },
    };
    match registry::yank(&name, &ver, &opts) {
        Ok(()) => {
            let verb = if opts.undo { "Unyanked" } else { "Yanked" };
            println!("{verb} {name}@{ver}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

/// `burdin search [<query>] [--limit <n>] [--registry <dir>]`.
pub(crate) fn run_search(argv: &[String]) -> ExitCode {
    let mut query = String::new();
    let mut opts = SearchOptions::default();
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        match arg.as_str() {
            "-h" | "--help" => {
                crate::cli::print_help("search");
                return ExitCode::SUCCESS;
            }
            "--limit" => {
                i += 1;
                let Some(val) = argv.get(i) else {
                    eprintln!("error: `--limit` requires a number");
                    return ExitCode::from(2);
                };
                match val.parse::<usize>() {
                    Ok(n) => opts.limit = n,
                    Err(_) => {
                        eprintln!("error: invalid `--limit` value `{val}`");
                        return ExitCode::from(2);
                    }
                }
            }
            other if other.starts_with("--limit=") => {
                let val = &other["--limit=".len()..];
                match val.parse::<usize>() {
                    Ok(n) => opts.limit = n,
                    Err(_) => {
                        eprintln!("error: invalid `--limit` value `{val}`");
                        return ExitCode::from(2);
                    }
                }
            }
            "--registry" => {
                i += 1;
                let Some(val) = argv.get(i) else {
                    eprintln!("error: `--registry` requires a value");
                    return ExitCode::from(2);
                };
                opts.registry = Some(val.clone());
            }
            other if other.starts_with("--registry=") => {
                opts.registry = Some(other["--registry=".len()..].to_string());
            }
            other if other.starts_with('-') => {
                eprintln!("error: unknown option `{other}` for `burdin search`");
                return ExitCode::from(2);
            }
            positional => {
                if !query.is_empty() {
                    query.push(' ');
                }
                query.push_str(positional);
            }
        }
        i += 1;
    }
    match registry::search(&query, &opts) {
        Ok(hits) if hits.is_empty() => {
            println!("No packages found");
            ExitCode::SUCCESS
        }
        Ok(hits) => {
            for hit in hits {
                match hit.description {
                    Some(desc) => println!("{} = \"{}\"  # {desc}", hit.name, hit.version),
                    None => println!("{} = \"{}\"", hit.name, hit.version),
                }
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}
