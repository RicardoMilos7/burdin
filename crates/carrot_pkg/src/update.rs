//! `carrot update`: re-resolve one or all dependencies in `carrot.lock` (`spec/packages.md`, PKG44).

use crate::resolve::{self, Mode};
use carrot_query::lockfile::{self, Lockfile};
use carrot_query::workspace;
use std::path::Path;

/// One package whose pinned commit or version changed during `carrot update`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateChange {
    pub name: String,
    pub before: String,
    pub after: String,
}

/// The result of `carrot update`.
#[derive(Debug, PartialEq, Eq)]
pub struct UpdateReport {
    pub changes: Vec<UpdateChange>,
    pub wrote_lockfile: bool,
}

/// Options for [`update`].
#[derive(Clone, Debug, Default)]
pub struct UpdateOptions {
    /// Update only this package (keeping every other package's pinned commit). `None` updates all.
    pub package: Option<String>,
    /// Compute the update without writing `carrot.lock`.
    pub dry_run: bool,
    /// `--offline`: fetch nothing.
    pub offline: bool,
}

/// Re-resolves one or all dependencies of the package in `dir` within their manifest requirements.
pub fn update(dir: &Path, options: &UpdateOptions) -> Result<UpdateReport, String> {
    let lock_dir = workspace::lock_dir(dir)?;
    let existing = lockfile::read(&lock_dir)?;

    if let Some(ref target) = options.package {
        // Verify the package exists in the current graph before unpinning it.
        let current = resolve::resolve_with(
            dir,
            None,
            existing.as_ref(),
            Mode { locked: false, offline: options.offline, quiet: false },
        )?;
        if current.lock.package(target).is_none() {
            return Err(format!("package `{target}` is not in the dependency graph"));
        }
    }

    // Build the lockfile seed: remove the targeted package(s) so `resolve_with` re-resolves them fresh,
    // while preserving pinned commits for untouched packages.
    let seed: Option<Lockfile> = match (&existing, &options.package) {
        (Some(lock), Some(target)) => {
            Some(Lockfile { packages: lock.packages.iter().filter(|p| p.name != *target).cloned().collect() })
        }
        (_, None) => None,
        (None, Some(_)) => None,
    };

    let resolution = resolve::resolve_with(
        dir,
        None,
        seed.as_ref(),
        Mode { locked: false, offline: options.offline, quiet: false },
    )?;

    let mut changes = Vec::new();
    for new_pkg in &resolution.lock.packages {
        let old_pkg = existing.as_ref().and_then(|l| l.package(&new_pkg.name));
        let before = old_pkg.map(describe_pin).unwrap_or_else(|| "none".to_string());
        let after = describe_pin(new_pkg);
        if before != after {
            changes.push(UpdateChange { name: new_pkg.name.clone(), before, after });
        }
    }

    let should_write = !options.dry_run
        && existing.as_ref() != Some(&resolution.lock)
        && (existing.is_some() || resolution.has_pinned);

    if should_write {
        resolve::write(&lock_dir, &resolution.lock)?;
    }

    Ok(UpdateReport { changes, wrote_lockfile: should_write })
}

fn describe_pin(pkg: &lockfile::LockedPackage) -> String {
    if let Some(ref git) = pkg.git {
        let short = &git.commit[..git.commit.len().min(12)];
        match &pkg.version {
            Some(v) => format!("v{v} ({short})"),
            None => short.to_string(),
        }
    } else if pkg.official {
        match &pkg.version {
            Some(v) => format!("v{v} (official)"),
            None => "official".to_string(),
        }
    } else {
        pkg.version.as_ref().map(|v| format!("v{v}")).unwrap_or_else(|| "path".to_string())
    }
}
