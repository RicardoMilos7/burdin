//! `carrot login`, `carrot publish`, `carrot yank`, and `carrot search` (`spec/packages.md`, PKG47-PKG50).

use carrot_pkg::registry::{self, OwnerAction, PublishOptions, SearchOptions, YankOptions};
use std::path::PathBuf;
use std::process::ExitCode;

/// `carrot login <token> [--registry <name-or-url>]`.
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
                eprintln!("error: unknown option `{other}` for `carrot login`");
                return ExitCode::from(2);
            }
            positional => {
                if token.is_some() {
                    eprintln!("error: unexpected argument `{positional}` for `carrot login`");
                    return ExitCode::from(2);
                }
                token = Some(positional.to_string());
            }
        }
        i += 1;
    }
    let Some(token) = token else {
        eprintln!("error: `carrot login` requires a token argument");
        return ExitCode::from(2);
    };
    match registry::login(&token, reg.as_deref()) {
        Ok(path) => {
            println!("Saved registry token to {}", carrot_query::package::source_path_text(&path));
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

pub(crate) fn run_logout(argv: &[String]) -> ExitCode {
    let mut registry_name = None;
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "-h" | "--help" => {
                crate::cli::print_help("logout");
                return ExitCode::SUCCESS;
            }
            "--registry" => {
                i += 1;
                let Some(value) = argv.get(i) else {
                    eprintln!("error: `--registry` requires a value");
                    return ExitCode::from(2);
                };
                registry_name = Some(value.clone());
            }
            arg if arg.starts_with("--registry=") => registry_name = Some(arg["--registry=".len()..].to_string()),
            arg if arg.starts_with('-') => {
                eprintln!("error: unknown option `{arg}` for `carrot logout`");
                return ExitCode::from(2);
            }
            arg => {
                eprintln!("error: unexpected argument `{arg}` for `carrot logout`");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }
    match registry::logout(registry_name.as_deref()) {
        Ok(true) => {
            println!("Removed saved registry credentials");
            ExitCode::SUCCESS
        }
        Ok(false) => {
            println!("No saved registry credentials");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

pub(crate) fn run_owner(argv: &[String]) -> ExitCode {
    let mut positional = Vec::new();
    let mut options = YankOptions::default();
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        match arg.as_str() {
            "-h" | "--help" => {
                crate::cli::print_help("owner");
                return ExitCode::SUCCESS;
            }
            "--registry" | "--token" => {
                let flag = arg.as_str();
                i += 1;
                let Some(value) = argv.get(i) else {
                    eprintln!("error: `{flag}` requires a value");
                    return ExitCode::from(2);
                };
                if flag == "--registry" {
                    options.registry = Some(value.clone());
                } else {
                    options.token = Some(value.clone());
                }
            }
            arg if arg.starts_with("--registry=") => options.registry = Some(arg["--registry=".len()..].to_string()),
            arg if arg.starts_with("--token=") => options.token = Some(arg["--token=".len()..].to_string()),
            arg if arg.starts_with('-') => {
                eprintln!("error: unknown option `{arg}` for `carrot owner`");
                return ExitCode::from(2);
            }
            _ => positional.push(arg.clone()),
        }
        i += 1;
    }
    let Some(action) = positional.first().map(String::as_str) else {
        eprintln!("error: `carrot owner` requires `add`, `remove`, or `list`");
        return ExitCode::from(2);
    };
    let Some(name) = positional.get(1) else {
        eprintln!("error: `carrot owner {action}` requires a package name");
        return ExitCode::from(2);
    };
    let (kind, owner) = match action {
        "add" if positional.len() == 3 => (OwnerAction::Add, Some(positional[2].as_str())),
        "remove" if positional.len() == 3 => (OwnerAction::Remove, Some(positional[2].as_str())),
        "list" if positional.len() == 2 => (OwnerAction::List, None),
        "add" | "remove" => {
            eprintln!("error: `carrot owner {action}` requires exactly one owner name");
            return ExitCode::from(2);
        }
        "list" => {
            eprintln!("error: `carrot owner list` takes only a package name");
            return ExitCode::from(2);
        }
        other => {
            eprintln!("error: unknown owner action `{other}`; expected `add`, `remove`, or `list`");
            return ExitCode::from(2);
        }
    };
    match registry::owner(name, owner, kind, &options) {
        Ok(owners) if kind == OwnerAction::List && owners.is_empty() => {
            println!("No owners for {name}");
            ExitCode::SUCCESS
        }
        Ok(owners) if kind == OwnerAction::List => {
            for owner in owners {
                println!("{owner}");
            }
            ExitCode::SUCCESS
        }
        Ok(_) => {
            println!("Updated owners for {name}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

pub(crate) fn run_info(argv: &[String]) -> ExitCode {
    let mut name = None;
    let mut registry_name = None;
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        match arg.as_str() {
            "-h" | "--help" => {
                crate::cli::print_help("info");
                return ExitCode::SUCCESS;
            }
            "--registry" => {
                i += 1;
                let Some(value) = argv.get(i) else {
                    eprintln!("error: `--registry` requires a value");
                    return ExitCode::from(2);
                };
                registry_name = Some(value.clone());
            }
            arg if arg.starts_with("--registry=") => registry_name = Some(arg["--registry=".len()..].to_string()),
            arg if arg.starts_with('-') => {
                eprintln!("error: unknown option `{arg}` for `carrot info`");
                return ExitCode::from(2);
            }
            _ if name.is_none() => name = Some(arg.clone()),
            _ => {
                eprintln!("error: `carrot info` takes one package name");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }
    let Some(name) = name else {
        eprintln!("error: `carrot info` requires a package name");
        return ExitCode::from(2);
    };
    match registry::info(&name, registry_name.as_deref()) {
        Ok(info) => {
            println!("{} v{}", info.name, info.version);
            if let Some(description) = info.description {
                println!("{description}");
            }
            println!("checksum: {}", info.checksum);
            if !info.owners.is_empty() {
                println!("owners: {}", info.owners.join(", "));
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

/// `carrot publish [<dir>] [--registry <dir>] [--token <token>] [--dry-run]`.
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
            "--allow-dirty" => opts.allow_dirty = true,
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
                eprintln!("error: unknown option `{other}` for `carrot publish`");
                return ExitCode::from(2);
            }
            positional => {
                if dir.is_some() {
                    eprintln!("error: unexpected argument `{positional}` for `carrot publish`");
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
    match registry::publish(&dir, &opts) {
        Ok(res) if res.dry_run => {
            println!("Verified {}@{} ({}) [dry-run]", res.name, res.version, res.checksum);
            match &res.registry {
                Some(registry) => println!("Would publish {} file(s) to {registry}:", res.files.len()),
                None => println!("Would publish {} file(s) (no registry is configured):", res.files.len()),
            }
            for file in &res.files {
                println!("  {file}");
            }
            for warning in &res.warnings {
                eprintln!("warning: {warning}");
            }
            ExitCode::SUCCESS
        }
        Ok(res) => {
            println!("Published {}@{} ({})", res.name, res.version, res.checksum);
            for warning in &res.warnings {
                eprintln!("warning: {warning}");
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

/// `carrot yank <name>@<version> [--undo] [--registry <dir>] [--token <token>]`
/// or `carrot yank <name> --version <version> [--undo] ...`.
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
                eprintln!("error: unknown option `{other}` for `carrot yank`");
                return ExitCode::from(2);
            }
            positional => {
                if spec.is_some() {
                    eprintln!("error: unexpected argument `{positional}` for `carrot yank`");
                    return ExitCode::from(2);
                }
                spec = Some(positional.to_string());
            }
        }
        i += 1;
    }
    let Some(spec) = spec else {
        eprintln!("error: `carrot yank` requires `<name>@<version>`");
        return ExitCode::from(2);
    };
    let (name, ver) = match spec.split_once('@') {
        Some((n, v)) => (n.to_string(), v.to_string()),
        None => match version {
            Some(v) => (spec, v),
            None => {
                eprintln!("error: `carrot yank` requires `<name>@<version>` or `--version <version>`");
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

/// `carrot search [<query>] [--limit <n>] [--registry <dir>]`.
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
                eprintln!("error: unknown option `{other}` for `carrot search`");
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
