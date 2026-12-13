//! `carrot remove`: the command line of `carrot_pkg::add::remove` (`spec/packages.md`, PKG55, PKG58).

use std::path::PathBuf;
use std::process::ExitCode;

/// `carrot remove <name> [--manifest-path <path>]`. Exit status 2 for a usage error, 1 when the dependency
/// cannot be removed; on failure neither `carrot.toml` nor `carrot.lock` changes.
pub(crate) fn run(argv: &[String]) -> ExitCode {
    let mut name: Option<String> = None;
    let mut manifest: Option<PathBuf> = None;
    let mut it = argv.iter();
    while let Some(raw) = it.next() {
        let (flag, inline) = match raw.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (raw.as_str(), None),
        };
        match flag {
            "-h" | "--help" => {
                crate::cli::print_help("remove");
                return ExitCode::SUCCESS;
            }
            "--manifest-path" => {
                let value = match inline {
                    Some(value) => value,
                    None => match it.next() {
                        Some(value) => value.clone(),
                        None => return crate::cli::usage_error("remove", "`--manifest-path` needs a path"),
                    },
                };
                manifest = Some(PathBuf::from(value));
            }
            option if option.starts_with('-') => {
                return crate::cli::usage_error("remove", &format!("unknown option `{option}`"));
            }
            _ if name.is_none() => name = Some(raw.clone()),
            _ => return crate::cli::usage_error("remove", &format!("unexpected argument `{raw}`")),
        }
    }
    let Some(name) = name else {
        return crate::cli::usage_error("remove", "`remove` needs a dependency name");
    };
    let manifest_dir = match crate::add::manifest_dir(manifest.as_deref()) {
        Ok(dir) => dir,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(1);
        }
    };
    let request = carrot_pkg::add::RemoveRequest { manifest_dir, name };
    match carrot_pkg::add::remove(&request) {
        Ok(removed) => {
            for warning in &removed.warnings {
                eprintln!("warning: {warning}");
            }
            println!("Removed dependency `{}` (from [{}])", removed.name, removed.section);
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}
