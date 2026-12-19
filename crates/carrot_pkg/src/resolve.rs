//! Dependency resolution and `carrot.lock` (`spec/packages.md`, PKG5-PKG10).
//!
//! `resolve` walks the graph from the entry package, or from every member of a manifest-level workspace, because the
//! lockfile at its root covers them all (`spec/workspaces.md`, WS14): a path dependency is read where it is, and a git dependency is
//! pinned to the commit `carrot.lock` already records for its repository and reference, or resolved now when the
//! lockfile has none. The walk covers every dependency a build could use, whatever its features and platform, and the
//! entry package's dev-dependencies (`spec/packages.md`, PKG33), so one lockfile serves every build. Each git package is checked out once per commit and its files are hashed; a checksum that
//! disagrees with the lockfile is an error, because the files are no longer the ones the lockfile pinned. An
//! official package is read from the compiler's `packages/` folder and hashed too, but its files belong to the
//! compiler, so a different checksum is a difference between the lockfile and the graph, not a corrupt checkout.
//!
//! `sync` runs before a build: it compares the resolved graph with `carrot.lock` and writes the file when they
//! differ, or reports the difference and fails under `--locked`.

use crate::cache;
use crate::git;
use crate::sha256::Sha256;
use crate::solver;
use crate::source::{Replacement, SourceConfig};
use carrot_query::lockfile::{self, GitRef, GitSource, LockedPackage, Lockfile};
use carrot_query::package::{self, DepSource, Dependency, source_path_text};
use carrot_query::semver::{Version, VersionReq};
use carrot_query::workspace;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// The resolved graph of one entry package.
#[derive(Debug)]
pub struct Resolution {
    /// What `carrot.lock` should say.
    pub lock: Lockfile,
    /// Whether any package came from git or is official: a graph of path packages alone has nothing to pin, so it
    /// needs no lockfile until one exists (PKG6).
    pub has_pinned: bool,
    /// Warnings the resolution produced (PKG57: an unused `[patch]` entry), printed by `sync_with` unless quiet.
    pub warnings: Vec<String>,
}

/// What `sync` did.
#[derive(Debug, PartialEq, Eq)]
pub enum Synced {
    /// `carrot.lock` already matched the graph.
    UpToDate,
    /// `carrot.lock` was created or rewritten.
    Wrote,
    /// The graph has only path packages and there was no lockfile, so none was written.
    NotNeeded,
}

/// What a command may do about the lockfile and the network (PKG8, PKG24).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mode {
    /// `--locked`: a lockfile that would change is an error, and nothing is written (PKG8).
    pub locked: bool,
    /// `--offline`: a git package is read from the git cache or `vendor/`, and nothing is fetched (PKG24).
    pub offline: bool,
    /// `-q`/`--quiet`: resolution warnings (PKG57) are not printed.
    pub quiet: bool,
}

/// [`sync_with`] for a build that is not offline.
pub fn sync(dir: &Path, locked: bool) -> Result<Synced, String> {
    sync_with(dir, Mode { locked, offline: false, quiet: false })
}

/// Resolves the graph of the package in `dir` against its lockfile and writes the lockfile when it changed. With
/// `locked`, a lockfile that would change is an error that names each difference, and nothing is written (PKG8).
pub fn sync_with(dir: &Path, mode: Mode) -> Result<Synced, String> {
    // The lockfile is the workspace root's when the package is a member (WS14), and its own otherwise.
    let lock_dir = workspace::lock_dir(dir)?;
    let existing = lockfile::read(&lock_dir)?;
    let resolution = resolve_with(dir, None, existing.as_ref(), mode)?;
    if !mode.quiet {
        for warning in &resolution.warnings {
            eprintln!("warning: {warning}");
        }
    }
    if existing.as_ref() == Some(&resolution.lock) {
        return Ok(Synced::UpToDate);
    }
    if existing.is_none() && !resolution.has_pinned {
        return Ok(Synced::NotNeeded);
    }
    if mode.locked {
        return Err(stale_message(&differences(existing.as_ref(), &resolution.lock)));
    }
    write(&lock_dir, &resolution.lock)?;
    Ok(Synced::Wrote)
}

/// Writes `carrot.lock` in `dir` atomically: a concurrent reader sees either the old file or the complete new one.
pub fn write(dir: &Path, lock: &Lockfile) -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = dir.join(lockfile::FILE_NAME);
    let temporary = dir.join(format!(
        ".{}.tmp-{}-{}",
        lockfile::FILE_NAME,
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = std::fs::write(&temporary, lock.render()).and_then(|()| std::fs::rename(&temporary, &path));
    if let Err(e) = result {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("cannot write {}: {e}", source_path_text(&path)));
    }
    Ok(())
}

/// The `--locked`/`--frozen` failure: the lockfile and the manifests disagree (PKG8, PKG52, PKG58).
fn stale_message(reasons: &[String]) -> String {
    let mut message =
        String::from("carrot.lock is out of date with carrot.toml, and --locked/--frozen forbids updating it:");
    for reason in reasons {
        message.push_str("\n  - ");
        message.push_str(reason);
    }
    message.push_str("\nrun the command without --locked, or run `carrot update`, to update carrot.lock");
    message
}

/// Each way the lockfile `old` differs from the resolved `new`, one line each.
pub fn differences(old: Option<&Lockfile>, new: &Lockfile) -> Vec<String> {
    let Some(old) = old else {
        return vec!["there is no carrot.lock".to_string()];
    };
    let mut reasons = Vec::new();
    for package in &new.packages {
        let Some(locked) = old.package(&package.name) else {
            reasons.push(format!("`{}` is a dependency but is not in carrot.lock", package.name));
            continue;
        };
        if locked.version != package.version {
            let show = |v: &Option<String>| v.clone().unwrap_or_else(|| "none".to_string());
            reasons.push(format!(
                "`{}` is version {} but carrot.lock records {}",
                package.name,
                show(&package.version),
                show(&locked.version)
            ));
        }
        if source_of(locked) != source_of(package) {
            reasons.push(format!(
                "`{}` comes from {} but carrot.lock records {}",
                package.name,
                describe_source(package),
                describe_source(locked)
            ));
        } else if let (Some(a), Some(b)) = (&locked.git, &package.git)
            && a.commit != b.commit
        {
            reasons
                .push(format!("`{}` resolves to commit {} but carrot.lock pins {}", package.name, b.commit, a.commit));
        } else if package.official && locked.checksum != package.checksum {
            let show = |checksum: &Option<String>| checksum.clone().unwrap_or_else(|| "none".to_string());
            reasons.push(format!(
                "`{}` is an official package whose files are not the ones carrot.lock pinned: checksum {} but \
                 carrot.lock records {}",
                package.name,
                show(&package.checksum),
                show(&locked.checksum)
            ));
        } else if package.git.is_some() && locked.checksum != package.checksum {
            // A lockfile written before PKG7 left the package's own carrot.lock out of the checksum still matches
            // its commit; the next unlocked build records the new checksum.
            let show = |checksum: &Option<String>| checksum.clone().unwrap_or_else(|| "none".to_string());
            reasons.push(format!(
                "`{}` has checksum {} but carrot.lock records {}; the lockfile was written before a package's own \
                 carrot.lock was left out of the checksum",
                package.name,
                show(&package.checksum),
                show(&locked.checksum)
            ));
        }
        if locked.dependencies != package.dependencies {
            reasons.push(format!(
                "`{}` depends on [{}] but carrot.lock records [{}]",
                package.name,
                package.dependencies.join(", "),
                locked.dependencies.join(", ")
            ));
        }
    }
    for locked in &old.packages {
        if new.package(&locked.name).is_none() {
            reasons.push(format!("`{}` is in carrot.lock but is no longer a dependency", locked.name));
        }
    }
    reasons
}

/// What decides whether two lockfile entries come from the same place: the git repository, reference, and optional
/// subdirectory, and whether the package is official or patched.
#[derive(PartialEq, Eq)]
struct SourceIdentity<'a> {
    git: Option<(&'a str, &'a GitRef, Option<&'a str>)>,
    official: bool,
    patched: bool,
}

fn source_of(package: &LockedPackage) -> SourceIdentity<'_> {
    SourceIdentity {
        git: package.git.as_ref().map(|git| (git.url.as_str(), &git.reference, git.subdir.as_deref())),
        official: package.official,
        patched: package.patched,
    }
}

fn describe_git_place(url: &str, reference: &GitRef, subdir: Option<&str>) -> String {
    match subdir {
        Some(subdir) => format!("{url} ({}, subdir {subdir})", reference.describe()),
        None => format!("{url} ({})", reference.describe()),
    }
}

fn describe_source(package: &LockedPackage) -> String {
    let base = match &package.git {
        Some(git) => describe_git_place(&git.url, &git.reference, git.subdir.as_deref()),
        None if package.official => "the official packages".to_string(),
        None => "a path".to_string(),
    };
    if package.patched { format!("{base} (patched)") } else { base }
}

/// Where a visited package came from, with the checksum of the files a git or an official package was read from.
#[derive(Clone, Debug)]
enum Origin {
    Path,
    Git(GitSource, String),
    Official(String),
    /// A `[patch]` replaced this package's own source (PKG57): the inner origin is the patch's source.
    Patched(Box<Origin>),
}

impl Origin {
    /// Whether two ways of reaching one directory are the same source.
    fn same_source(&self, other: &Origin) -> bool {
        match (self, other) {
            (Origin::Patched(a), Origin::Patched(b)) => a.same_source(b),
            (Origin::Patched(a), other) | (other, Origin::Patched(a)) => a.same_source(other),
            (Origin::Path, Origin::Path) | (Origin::Official(_), Origin::Official(_)) => true,
            (Origin::Git(a, _), Origin::Git(b, _)) => {
                a.url == b.url && a.reference == b.reference && a.subdir == b.subdir
            }
            _ => false,
        }
    }

    fn describe(&self) -> String {
        match self {
            Origin::Path => "a path".to_string(),
            Origin::Git(git, _) => describe_git_place(&git.url, &git.reference, git.subdir.as_deref()),
            Origin::Official(_) => "the official packages".to_string(),
            Origin::Patched(inner) => format!("{} (patched)", inner.describe()),
        }
    }

    /// The (git source, official, checksum, patched) a lockfile record takes from this origin (PKG57).
    fn lock_fields(&self) -> (Option<GitSource>, bool, Option<String>, bool) {
        match self {
            Origin::Path => (None, false, None, false),
            Origin::Git(source, checksum) => (Some(source.clone()), false, Some(checksum.clone()), false),
            Origin::Official(checksum) => (None, true, Some(checksum.clone()), false),
            Origin::Patched(inner) => {
                let (git, official, checksum, _) = inner.lock_fields();
                (git, official, checksum, true)
            }
        }
    }
}

/// Resolves the graph of the package in `dir`. `root_manifest` stands in for the text of its `carrot.toml` (what
/// `carrot add` is about to write). `existing` pins git dependencies; with `locked`, a git dependency it does not
/// record is an error instead of a fresh resolution.
pub fn resolve(
    dir: &Path,
    root_manifest: Option<&str>,
    existing: Option<&Lockfile>,
    locked: bool,
) -> Result<Resolution, String> {
    resolve_with(dir, root_manifest, existing, Mode { locked, offline: false, quiet: false })
}

/// [`resolve`] under `mode`: offline, a pinned git package that the cache lacks comes from `vendor/` (PKG24).
pub fn resolve_with(
    dir: &Path,
    root_manifest: Option<&str>,
    existing: Option<&Lockfile>,
    mode: Mode,
) -> Result<Resolution, String> {
    let dir = dir.canonicalize().map_err(|e| format!("cannot open {}: {e}", dir.display()))?;
    // The lockfile of a workspace covers every member, whichever one the command names (WS14), so every member is a
    // root of the graph. `root_manifest` replaces the manifest of `dir`, wherever the graph reaches it.
    let layout = workspace::layout_of(&dir)?;
    let roots: Vec<PathBuf> = match &layout {
        Some(layout) => layout.members.iter().map(|member| member.dir.clone()).collect(),
        None => vec![dir.clone()],
    };
    // `[patch]` overrides (PKG57): the entry package's own, and its workspace root's when that is another
    // manifest. Two different sources for one package are ambiguous and fail the resolution here.
    let mut patches: BTreeMap<String, (Dependency, PathBuf)> = BTreeMap::new();
    let entry_manifest_path = dir.join("carrot.toml");
    let entry_patches = match root_manifest {
        Some(text) => package::parse_manifest_text(text, &entry_manifest_path)?.patches,
        // A virtual workspace root is not a package; its `[patch]` table is read on its own (PKG57).
        None if package::is_virtual_root(&dir) => package::manifest_patches(&entry_manifest_path)?,
        None => package::parse_manifest(&entry_manifest_path)?.patches,
    };
    register_patches(&mut patches, &entry_patches, &dir)?;
    if let Some(layout) = &layout
        && layout.root != dir
    {
        let root_patches = package::manifest_patches(&layout.root.join("carrot.toml"))?;
        register_patches(&mut patches, &root_patches, &layout.root)?;
    }
    let entry = workspace::lock_dir(&dir)?;
    let source_config = SourceConfig::load(&entry)?;
    let mut walker = Walker {
        existing,
        locked: mode.locked,
        offline: mode.offline,
        // A workspace vendors once, at its root: that is where an offline build looks (WS14, PKG24).
        entry,
        source_config,
        names: HashMap::new(),
        dirs: HashMap::new(),
        packages: BTreeMap::new(),
        git: HashMap::new(),
        official: HashMap::new(),
        requirements: BTreeMap::new(),
        visiting: Vec::new(),
        edited: root_manifest.map(|text| (dir.clone(), text.to_string())),
        patches,
        used_patches: std::collections::BTreeSet::new(),
    };
    // Every member is a root, and every member's dev-dependencies are in the lockfile (`spec/workspaces.md`, WS14).
    for root in &roots {
        walker.visit(root, None, Origin::Path, true)?;
    }
    walker.verify_version_requirements()?;
    let has_pinned = walker.packages.values().any(|p| p.git.is_some() || p.official || p.patched);
    // An override nothing reached is reported, not silently kept (PKG57).
    let mut warnings = Vec::new();
    for (name, (_, base)) in &walker.patches {
        if !walker.used_patches.contains(name) {
            warnings.push(format!(
                "`[patch]` entry `{name}` in {} is not used: no dependency resolves to that package; remove \
                 the entry or check the name",
                source_path_text(&base.join("carrot.toml"))
            ));
        }
    }
    Ok(Resolution { lock: Lockfile { packages: walker.packages.into_values().collect() }, has_pinned, warnings })
}

/// Registers `[patch]` entries defined in `base` (PKG57), refusing two different sources for one package.
fn register_patches(
    patches: &mut BTreeMap<String, (Dependency, PathBuf)>,
    entries: &[Dependency],
    base: &Path,
) -> Result<(), String> {
    for patch in entries {
        if let Some((existing, existing_base)) = patches.get(&patch.name) {
            if existing.source != patch.source {
                return Err(format!(
                    "`[patch]` entry `{}` is ambiguous: {} defines {:?} and {} defines {:?}; keep one source",
                    patch.name,
                    source_path_text(&existing_base.join("carrot.toml")),
                    existing.source,
                    source_path_text(&base.join("carrot.toml")),
                    patch.source
                ));
            }
            continue;
        }
        patches.insert(patch.name.clone(), (patch.clone(), base.to_path_buf()));
    }
    Ok(())
}

/// Key and cached result for a resolved git dependency `(url, ref, subdir)` -> `(commit, package_dir, checksum)`.
type GitKey = (String, GitRef, Option<String>);
type GitResolved = (String, PathBuf, String);

struct Walker<'a> {
    existing: Option<&'a Lockfile>,
    locked: bool,
    /// `--offline`: nothing is fetched (PKG24).
    offline: bool,
    /// The entry package's directory: an offline build reads its `vendor/` (PKG24).
    entry: PathBuf,
    /// Source replacements and registry mirrors from `.carrot/config.toml` or `CARROT_CONFIG` (PKG43).
    source_config: SourceConfig,
    /// The package name and origin of each visited directory.
    dirs: HashMap<PathBuf, (String, Origin)>,
    /// The directory each package name came from: names are unique in a graph.
    names: HashMap<String, PathBuf>,
    packages: BTreeMap<String, LockedPackage>,
    /// Each repository, reference, and optional subdirectory resolved so far: the commit, its package directory, and
    /// the checksum of its checkout files.
    git: HashMap<GitKey, GitResolved>,
    /// Each official package resolved so far: its directory and the checksum of its files.
    official: HashMap<String, (PathBuf, String)>,
    /// Version requirements placed on each resolved package name by its dependents (PKG38-PKG41).
    requirements: BTreeMap<String, Vec<(String, VersionReq)>>,
    /// The directories being visited, to report a cycle.
    visiting: Vec<PathBuf>,
    /// The directory whose manifest is being edited (`carrot add`) and the text it is about to have.
    edited: Option<(PathBuf, String)>,
    /// `[patch]` overrides in force (PKG57): package name to (entry, defining directory).
    patches: BTreeMap<String, (Dependency, PathBuf)>,
    /// The patch entries some dependency actually used (PKG57).
    used_patches: std::collections::BTreeSet<String>,
}

impl Walker<'_> {
    /// Visits the package in `dir` (canonical) and its dependencies; returns its package name. `is_root` is the entry
    /// package, whose dev-dependencies are part of the graph (PKG26).
    fn visit(
        &mut self,
        dir: &Path,
        manifest_text: Option<&str>,
        origin: Origin,
        is_root: bool,
    ) -> Result<String, String> {
        if self.visiting.iter().any(|d| d == dir) {
            let mut chain: Vec<String> = self.visiting.iter().map(|p| source_path_text(p)).collect();
            chain.push(source_path_text(dir));
            return Err(format!("dependency cycle: {}", chain.join(" -> ")));
        }
        if let Some((name, seen_origin)) = self.dirs.get(dir) {
            if !seen_origin.same_source(&origin) {
                let (a, b) = (seen_origin.describe(), origin.describe());
                return Err(format!(
                    "package `{name}` is required as both {a} and {b}, which are the same files; name it one way"
                ));
            }
            return Ok(name.clone());
        }
        let manifest_path = dir.join("carrot.toml");
        let edited = self.edited.as_ref().filter(|(edited_dir, _)| edited_dir == dir).map(|(_, text)| text.as_str());
        let manifest = match edited.or(manifest_text) {
            Some(text) => package::parse_manifest_text(text, &manifest_path)?,
            None => package::parse_manifest(&manifest_path)?,
        };
        if let Some(previous) = self.names.get(&manifest.name) {
            return Err(format!(
                "package `{}` is provided by both {} and {}; package names must be unique",
                manifest.name,
                source_path_text(previous),
                source_path_text(dir)
            ));
        }
        self.names.insert(manifest.name.clone(), dir.to_path_buf());
        self.dirs.insert(dir.to_path_buf(), (manifest.name.clone(), origin.clone()));
        self.visiting.push(dir.to_path_buf());
        let mut dependencies = Vec::new();
        // The potential graph (PKG33): every dependency the manifest declares, whatever its features and platform,
        // and the dev-dependencies of the entry package alone (PKG26). An official package a source imports without
        // declaring it is a dependency too, and is pinned like a declared one (PKG15, PKG17).
        let mut declared: Vec<Dependency> = manifest.deps.clone();
        if is_root {
            declared.extend(manifest.dev_deps.iter().cloned());
        }
        declared.extend(package::implicit_official_deps(dir, &manifest).into_iter().map(|name| Dependency {
            name,
            source: DepSource::Official,
            version: None,
            optional: false,
            default_features: true,
            features: Vec::new(),
            target: None,
        }));
        for dependency in &declared {
            let name = self.visit_dependency(dir, &manifest_path, dependency)?;
            if let Some(req) = &dependency.version {
                self.requirements.entry(name.clone()).or_default().push((manifest.name.clone(), req.clone()));
            }
            dependencies.push(name);
        }
        self.visiting.pop();
        dependencies.sort();
        dependencies.dedup();
        let (git, official, checksum, patched) = origin.lock_fields();
        let name = manifest.name.clone();
        self.packages.insert(
            name.clone(),
            LockedPackage {
                name: name.clone(),
                version: manifest.version,
                git,
                official,
                patched,
                checksum,
                dependencies,
            },
        );
        Ok(name)
    }

    /// Visits one dependency of the package in `dir`, applying a `[patch]` override when one replaces it
    /// (PKG57): by the dependency's name, or by the name of the package its own source resolves to.
    fn visit_dependency(
        &mut self,
        dir: &Path,
        manifest_path: &Path,
        dependency: &Dependency,
    ) -> Result<String, String> {
        if let Some((patch, base)) = self.patches.get(&dependency.name).cloned() {
            self.used_patches.insert(patch.name.clone());
            let (dep_dir, origin) =
                self.resolve_source(&patch.name, &base, &base.join("carrot.toml"), &patch.source)?;
            let patched = package::parse_manifest(&dep_dir.join("carrot.toml"))?;
            if patched.name != patch.name {
                return Err(format!(
                    "`[patch]` entry `{}` in {} resolves to package `{}`, not `{}`: a patch must provide the \
                     package it replaces",
                    patch.name,
                    source_path_text(&base.join("carrot.toml")),
                    patched.name,
                    patch.name
                ));
            }
            return self.visit(&dep_dir, None, Origin::Patched(Box::new(origin)), false);
        }
        let (dep_dir, origin) = self.resolve_source(&dependency.name, dir, manifest_path, &dependency.source)?;
        if !self.patches.is_empty() {
            let resolved = package::parse_manifest(&dep_dir.join("carrot.toml"))?;
            if let Some((patch, base)) = self.patches.get(&resolved.name).cloned() {
                self.used_patches.insert(patch.name.clone());
                let (patched_dir, patched_origin) =
                    self.resolve_source(&patch.name, &base, &base.join("carrot.toml"), &patch.source)?;
                let patched = package::parse_manifest(&patched_dir.join("carrot.toml"))?;
                if patched.name != patch.name {
                    return Err(format!(
                        "`[patch]` entry `{}` in {} resolves to package `{}`, not `{}`: a patch must provide \
                         the package it replaces",
                        patch.name,
                        source_path_text(&base.join("carrot.toml")),
                        patched.name,
                        patch.name
                    ));
                }
                return self.visit(&patched_dir, None, Origin::Patched(Box::new(patched_origin)), false);
            }
        }
        self.visit(&dep_dir, None, origin, false)
    }

    /// The directory and origin a dependency source resolves to, as the walker visits it (PKG57 refactors the
    /// three sources here so a patch source and a declared source resolve alike). A missing path names the
    /// command that fixes it (PKG58).
    fn resolve_source(
        &mut self,
        key: &str,
        dir: &Path,
        manifest_path: &Path,
        source: &DepSource,
    ) -> Result<(PathBuf, Origin), String> {
        match source {
            DepSource::Path(relative) => {
                let dep_dir = dir.join(relative).canonicalize().map_err(|e| {
                    format!(
                        "`{}`: dependency `{key}`: {e}: the path `{relative}` does not exist; check the path in \
                         the manifest, or remove the dependency with `carrot remove {key}`",
                        manifest_path.display()
                    )
                })?;
                Ok((dep_dir, Origin::Path))
            }
            DepSource::Git { url, reference, subdir } => {
                let (commit, dep_dir, checksum) = self.git_dependency(key, url, reference, subdir.as_deref())?;
                let source =
                    GitSource { url: url.clone(), reference: reference.clone(), subdir: subdir.clone(), commit };
                Ok((dep_dir, Origin::Git(source, checksum)))
            }
            DepSource::Official => {
                let (dep_dir, checksum) = self
                    .official_dependency(key)
                    .map_err(|e| format!("`{}`: dependency `{key}` (official): {e}", manifest_path.display()))?;
                Ok((dep_dir, Origin::Official(checksum)))
            }
        }
    }

    /// Checks that every resolved package satisfies every SemVer `version` requirement placed on it (PKG38-PKG41).
    fn verify_version_requirements(&self) -> Result<(), String> {
        for (pkg_name, reqs) in &self.requirements {
            let Some(pkg) = self.packages.get(pkg_name) else {
                continue;
            };
            let Some(raw_version) = &pkg.version else {
                let conflict =
                    solver::Conflict { package: pkg_name.clone(), requirements: reqs.clone(), available: Vec::new() };
                return Err(format!("{conflict}\n  (package `{pkg_name}` has no `[package] version` in its manifest)"));
            };
            let version = Version::parse(raw_version)
                .map_err(|e| format!("package `{pkg_name}` has an invalid `[package] version` `{raw_version}`: {e}"))?;
            if !reqs.iter().all(|(_, req)| req.matches(&version)) {
                let conflict = solver::Conflict {
                    package: pkg_name.clone(),
                    requirements: reqs.clone(),
                    available: vec![version],
                };
                return Err(conflict.to_string());
            }
        }
        Ok(())
    }

    /// The directory and checksum of the official package `name` (PKG15-PKG17).
    fn official_dependency(&mut self, name: &str) -> Result<(PathBuf, String), String> {
        if let Some(found) = self.official.get(name) {
            return Ok(found.clone());
        }
        let dir = package::official_dir(name)?;
        let dir = dir.canonicalize().map_err(|e| format!("cannot open {}: {e}", source_path_text(&dir)))?;
        let result = (dir.clone(), checksum(&dir)?);
        self.official.insert(name.to_string(), result.clone());
        Ok(result)
    }

    /// The checkout of a pinned git package in an offline build (PKG24): the git cache's when it has one, otherwise a
    /// copy of `vendor/<name>` restored into the cache. With neither, an error; nothing is fetched.
    fn offline_checkout(&self, key: &str, url: &str, commit: &str, name: &str) -> Result<PathBuf, String> {
        let cached = lockfile::git_checkout_dir(url, commit)?;
        if cached.is_dir() {
            return Ok(cached);
        }
        let vendored = self.entry.join("vendor").join(name);
        if vendored.is_dir() {
            return git::restore(url, commit, &vendored);
        }
        Err(format!(
            "git dependency `{key}` ({url} at {commit}) is not in the git cache, and {} does not have it: --offline \
             fetches nothing; run `carrot vendor` with network access first",
            source_path_text(&vendored)
        ))
    }

    /// The commit, package directory, and checksum of a git dependency: the lockfile's commit when it records this
    /// repository, reference, and optional subdirectory, otherwise a fresh resolution (refused under `--locked`).
    fn git_dependency(
        &mut self,
        key: &str,
        url: &str,
        reference: &GitRef,
        subdir: Option<&str>,
    ) -> Result<(String, PathBuf, String), String> {
        let memo = (url.to_string(), reference.clone(), subdir.map(str::to_string));
        if let Some(found) = self.git.get(&memo) {
            return Ok(found.clone());
        }
        let replacement = self.source_config.resolve(url)?;
        let pinned = self.existing.and_then(|lock| lock.git_package(url, reference, subdir));
        let describe_missing = || match subdir {
            Some(sub) => format!("{}, subdir {sub}", reference.describe()),
            None => reference.describe(),
        };
        let result = match replacement {
            Some(Replacement::Directory(vendor_root)) => {
                let pkg_name = pinned.map(|p| p.name.as_str()).unwrap_or(key);
                let vendored = vendor_root.join(pkg_name);
                if !vendored.is_dir() {
                    return Err(format!(
                        "source replacement for `{url}` points to {}, which does not exist",
                        source_path_text(&vendored)
                    ));
                }
                let commit = pinned
                    .and_then(|p| p.git.as_ref().map(|g| g.commit.clone()))
                    .unwrap_or_else(|| "0000000000000000000000000000000000000000".to_string());
                let dir = git::restore(url, &commit, &vendored)?;
                let sum = checksum(&dir)?;
                if let Some(expected) = pinned.and_then(|p| p.checksum.as_deref())
                    && !checksum_matches_legacy(&dir, expected, &sum)?
                {
                    return Err(format!(
                        "the files of git dependency `{key}` ({url} at {commit}) do not match the checksum in \
                         carrot.lock: expected {expected}, found {sum}; the vendored directory at {} was changed",
                        source_path_text(&vendored)
                    ));
                }
                let _ = cache::put(&dir, &sum);
                let pkg_dir = lockfile::git_package_dir(&dir, subdir)?;
                (commit, pkg_dir, sum)
            }
            Some(Replacement::Git(mirror_url)) => {
                let (commit, mirror_dir) = match pinned {
                    Some(package) => {
                        let commit = package.git.as_ref().map(|g| g.commit.clone()).unwrap_or_default();
                        let dir = if self.offline {
                            self.offline_checkout(key, &mirror_url, &commit, &package.name)?
                        } else {
                            git::checkout(&mirror_url, &commit)?
                        };
                        (commit, dir)
                    }
                    None if self.locked => {
                        return Err(stale_message(&[format!(
                            "git dependency `{key}` ({url}, {}) is not in carrot.lock",
                            describe_missing()
                        )]));
                    }
                    None if self.offline => {
                        return Err(format!(
                            "git dependency `{key}` ({url}, {}) is not in carrot.lock, and --offline does not resolve a \
                             reference: run the command without --offline to record it",
                            describe_missing()
                        ));
                    }
                    None => {
                        let commit = git::resolve(&mirror_url, reference)?;
                        let dir = git::checkout(&mirror_url, &commit)?;
                        (commit, dir)
                    }
                };
                let dir = git::restore(url, &commit, &mirror_dir)?;
                let sum = checksum(&dir)?;
                if let Some(expected) = pinned.and_then(|p| p.checksum.as_deref())
                    && !checksum_matches_legacy(&dir, expected, &sum)?
                {
                    return Err(format!(
                        "the files of git dependency `{key}` ({url} at {commit}) do not match the checksum in \
                         carrot.lock: expected {expected}, found {sum}; the checkout at {} was changed, so \
                         delete it to fetch it again",
                        source_path_text(&dir)
                    ));
                }
                let _ = cache::put(&dir, &sum);
                let pkg_dir = lockfile::git_package_dir(&dir, subdir)?;
                (commit, pkg_dir, sum)
            }
            _ => match pinned {
                Some(package) => {
                    let commit = package.git.as_ref().map(|g| g.commit.clone()).unwrap_or_default();
                    let dir = if self.offline {
                        self.offline_checkout(key, url, &commit, &package.name)?
                    } else {
                        git::checkout(url, &commit)?
                    };
                    let checksum = checksum(&dir)?;
                    if let Some(expected) = &package.checksum
                        && !checksum_matches_legacy(&dir, expected, &checksum)?
                    {
                        return Err(format!(
                            "the files of git dependency `{key}` ({url} at {commit}) do not match the checksum in \
                             carrot.lock: expected {expected}, found {checksum}; the checkout at {} was changed, so \
                             delete it to fetch it again",
                            source_path_text(&dir)
                        ));
                    }
                    let _ = cache::put(&dir, &checksum);
                    let pkg_dir = lockfile::git_package_dir(&dir, subdir)?;
                    (commit, pkg_dir, checksum)
                }
                None if self.locked => {
                    return Err(stale_message(&[format!(
                        "git dependency `{key}` ({url}, {}) is not in carrot.lock",
                        describe_missing()
                    )]));
                }
                None if self.offline => {
                    return Err(format!(
                        "git dependency `{key}` ({url}, {}) is not in carrot.lock, and --offline does not resolve a \
                         reference: run the command without --offline to record it",
                        describe_missing()
                    ));
                }
                None => {
                    let commit = git::resolve(url, reference)?;
                    let dir = git::checkout(url, &commit)?;
                    let checksum = checksum(&dir)?;
                    let _ = cache::put(&dir, &checksum);
                    let pkg_dir = lockfile::git_package_dir(&dir, subdir)?;
                    (commit, pkg_dir, checksum)
                }
            },
        };
        self.git.insert(memo, result.clone());
        Ok(result)
    }
}

/// `sha256:<hex>` of a package's files: every file under `dir` except the top-level `.git` and `target`
/// directories (build output) and the `carrot.lock` of the package or of any nested package (generated metadata,
/// not source), in byte order of their `/`-separated relative paths, each hashed as its path, a NUL, its length in
/// decimal, a NUL, and its bytes (PKG7, PKG17).
pub fn checksum(dir: &Path) -> Result<String, String> {
    checksum_files(dir, false)
}

/// Whether `expected` is `sum` or the checksum an older carrot computed with the package's own top-level
/// `carrot.lock` included (PKG7). Such a lockfile still matches its pinned commit and is rewritten to the current
/// checksum on the next unlocked build.
fn checksum_matches_legacy(dir: &Path, expected: &str, sum: &str) -> Result<bool, String> {
    if expected == sum {
        return Ok(true);
    }
    Ok(checksum_files(dir, true)? == expected)
}

fn checksum_files(dir: &Path, include_lockfile: bool) -> Result<String, String> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    collect_files(dir, "", include_lockfile, &mut files)?;
    files.sort();
    let mut hasher = Sha256::new();
    for (relative, path) in files {
        let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", source_path_text(&path)))?;
        hasher.update(relative.as_bytes());
        hasher.update(&[0]);
        hasher.update(bytes.len().to_string().as_bytes());
        hasher.update(&[0]);
        hasher.update(&bytes);
    }
    Ok(format!("sha256:{}", hasher.finish_hex()))
}

fn collect_files(
    dir: &Path,
    prefix: &str,
    include_lockfile: bool,
    files: &mut Vec<(String, PathBuf)>,
) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", source_path_text(dir)))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read {}: {e}", source_path_text(dir)))?;
        let name = entry.file_name().to_string_lossy().to_string();
        if prefix.is_empty() && (name == ".git" || name == "target") {
            continue;
        }
        if !include_lockfile && name == "carrot.lock" && (prefix.is_empty() || dir.join("carrot.toml").is_file()) {
            continue;
        }
        let relative = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, &relative, include_lockfile, files)?;
        } else {
            files.push((relative, path));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Scratch {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "carrot-pkg-{tag}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }

        fn package(&self, name: &str, manifest: &str) -> PathBuf {
            let dir = self.0.join(name);
            fs::create_dir_all(dir.join("src")).unwrap();
            fs::write(dir.join("carrot.toml"), manifest).unwrap();
            let stem = name.rsplit('/').next().unwrap_or(name);
            fs::write(dir.join("src").join(format!("{stem}.ct")), "fn f() {}\n").unwrap();
            dir
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn writing_a_lockfile_replaces_it_atomically() {
        let s = Scratch::new("lockwrite");
        let app = s.package("app", "[package]\nname = \"app\"\nversion = \"1.0.0\"\n");
        let first = resolve(&app, None, None, false).unwrap().lock;
        write(&app, &first).unwrap();
        assert_eq!(fs::read_to_string(app.join("carrot.lock")).unwrap(), first.render());
        let mut second = first.clone();
        second.packages[0].version = Some("2.0.0".to_string());
        write(&app, &second).unwrap();
        assert_eq!(fs::read_to_string(app.join("carrot.lock")).unwrap(), second.render());
        let leftovers: Vec<_> = fs::read_dir(&app)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "temporary lockfiles left behind: {leftovers:?}");
    }

    #[test]
    fn a_path_graph_resolves_to_sorted_packages() {
        let s = Scratch::new("path");
        s.package("util", "[package]\nname = \"util\"\nversion = \"0.2.0\"\n");
        s.package("lib", "[package]\nname = \"lib\"\n[dependencies]\nutil = { path = \"../util\" }\n");
        let app = s.package(
            "app",
            "[package]\nname = \"app\"\nversion = \"1.0.0\"\n[dependencies]\nlib = \"../lib\"\nu = \"../util\"\n",
        );
        let resolution = resolve(&app, None, None, false).unwrap();
        assert!(!resolution.has_pinned);
        let names: Vec<&str> = resolution.lock.packages.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["app", "lib", "util"]);
        assert_eq!(resolution.lock.packages[0].dependencies, ["lib", "util"]);
        assert_eq!(resolution.lock.packages[2].version.as_deref(), Some("0.2.0"));
        // No git package and no lockfile: nothing to write.
        assert_eq!(sync(&app, false).unwrap(), Synced::NotNeeded);
        assert!(!app.join("carrot.lock").exists());
    }

    #[test]
    fn the_lockfile_pins_the_potential_graph() {
        let s = Scratch::new("potential");
        s.package("inner", "[package]\nname = \"inner\"\n");
        s.package("libdev", "[package]\nname = \"libdev\"\n");
        s.package("opt", "[package]\nname = \"opt\"\n");
        s.package("wintool", "[package]\nname = \"wintool\"\n");
        s.package("testkit", "[package]\nname = \"testkit\"\n[dependencies]\ninner = { path = \"../inner\" }\n");
        // A dependency's own dev-dependencies are never part of the graph.
        s.package("lib", "[package]\nname = \"lib\"\n[dev-dependencies]\nlibdev = { path = \"../libdev\" }\n");
        let app = s.package(
            "app",
            "[package]\nname = \"app\"\nversion = \"1.0.0\"\n\
             [dependencies]\nlib = { path = \"../lib\" }\nopt = { path = \"../opt\", optional = true }\n\
             [target.windows.dependencies]\nwintool = { path = \"../wintool\" }\n\
             [dev-dependencies]\ntestkit = { path = \"../testkit\" }\n",
        );
        let lock = resolve(&app, None, None, false).unwrap().lock;
        let names: Vec<&str> = lock.packages.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["app", "inner", "lib", "opt", "testkit", "wintool"]);
        let deps = |name: &str| lock.packages.iter().find(|p| p.name == name).unwrap().dependencies.clone();
        assert_eq!(deps("app"), ["lib", "opt", "testkit", "wintool"]);
        assert_eq!(deps("testkit"), ["inner"]);
        assert!(deps("lib").is_empty(), "a dependency's dev-dependencies are not in the lockfile");
        // The lockfile does not depend on the platform or the features, so a second resolution is the same.
        assert_eq!(resolve(&app, None, None, false).unwrap().lock, lock);
    }

    #[test]
    fn a_missing_dev_dependency_path_is_an_error_in_every_build() {
        let s = Scratch::new("missing-dev");
        let app = s.package("app", "[package]\nname = \"app\"\n[dev-dependencies]\ngone = { path = \"../gone\" }\n");
        let error = resolve(&app, None, None, false).map(|_| ()).expect_err("the resolution must fail");
        assert!(error.contains("dependency `gone`"), "{error}");
    }

    #[test]
    fn an_existing_lockfile_is_kept_current_and_locked_reports_why() {
        let s = Scratch::new("stale");
        s.package("lib", "[package]\nname = \"lib\"\nversion = \"0.1.0\"\n");
        let app = s.package("app", "[package]\nname = \"app\"\n[dependencies]\nlib = \"../lib\"\n");
        let lock = resolve(&app, None, None, false).unwrap().lock;
        write(&app, &lock).unwrap();
        assert_eq!(sync(&app, true).unwrap(), Synced::UpToDate);
        fs::write(s.0.join("lib").join("carrot.toml"), "[package]\nname = \"lib\"\nversion = \"0.2.0\"\n").unwrap();
        let error = sync(&app, true).unwrap_err();
        assert!(error.contains("out of date"), "{error}");
        assert!(error.contains("`lib` is version 0.2.0 but carrot.lock records 0.1.0"), "{error}");
        assert_eq!(fs::read_to_string(app.join("carrot.lock")).unwrap(), lock.render(), "--locked wrote the file");
        assert_eq!(sync(&app, false).unwrap(), Synced::Wrote);
        assert_eq!(sync(&app, true).unwrap(), Synced::UpToDate);
    }

    #[test]
    fn differences_name_each_change() {
        let package = |name: &str, deps: &[&str]| LockedPackage {
            name: name.into(),
            version: None,
            git: None,
            official: false,
            patched: false,
            checksum: None,
            dependencies: deps.iter().map(|d| d.to_string()).collect(),
        };
        let old = Lockfile { packages: vec![package("app", &["gone"]), package("gone", &[])] };
        let new = Lockfile { packages: vec![package("app", &["new"]), package("new", &[])] };
        assert_eq!(
            differences(Some(&old), &new),
            [
                "`app` depends on [new] but carrot.lock records [gone]",
                "`new` is a dependency but is not in carrot.lock",
                "`gone` is in carrot.lock but is no longer a dependency",
            ]
        );
        assert_eq!(differences(None, &new), ["there is no carrot.lock"]);

        // A package that moves from a path to the official packages, and one whose official files changed.
        let official = |name: &str, checksum: &str| LockedPackage {
            official: true,
            patched: false,
            checksum: Some(checksum.to_string()),
            ..package(name, &[])
        };
        let old = Lockfile { packages: vec![official("json", "sha256:aa"), package("text", &[])] };
        let new = Lockfile { packages: vec![official("json", "sha256:bb"), official("text", "sha256:cc")] };
        assert_eq!(
            differences(Some(&old), &new),
            [
                "`json` is an official package whose files are not the ones carrot.lock pinned: checksum sha256:bb but \
                 carrot.lock records sha256:aa",
                "`text` comes from the official packages but carrot.lock records a path",
            ]
        );
    }

    #[test]
    fn an_official_package_is_pinned_by_its_files() {
        let s = Scratch::new("official");
        let json = s.package("official/json", "[package]\nname = \"json\"\nversion = \"0.1.0\"\n");
        // An official package may need another one, through `use` like any implicit dependency.
        s.package("official/text", "[package]\nname = \"text\"\n");
        fs::write(json.join("src").join("json.ct"), "use text.f\n\nfn f() {}\n").unwrap();
        let app = s.package("app", "[package]\nname = \"app\"\n");
        fs::write(app.join("src").join("app.ct"), "use json.f\n\nfn main() {}\n").unwrap();
        // SAFETY: this is the only test of this crate that sets the variable, and it sets it once.
        unsafe { std::env::set_var(package::PACKAGES_ENV, s.0.join("official")) };

        let resolution = resolve(&app, None, None, false).unwrap();
        assert!(resolution.has_pinned);
        let json_entry = resolution.lock.package("json").unwrap();
        assert!(json_entry.official && json_entry.git.is_none());
        assert_eq!(
            json_entry.checksum,
            Some(checksum(&s.0.join("official").join("json").canonicalize().unwrap()).unwrap())
        );
        assert_eq!(json_entry.dependencies, ["text"]);
        assert!(resolution.lock.package("text").unwrap().official);
        assert!(!resolution.lock.package("app").unwrap().official);

        // No lockfile and a pinned package: one is written, and then it is kept.
        assert!(sync(&app, true).unwrap_err().contains("there is no carrot.lock"));
        assert_eq!(sync(&app, false).unwrap(), Synced::Wrote);
        assert_eq!(sync(&app, true).unwrap(), Synced::UpToDate);

        // A different file in the official package is a difference, and `--locked` names it.
        fs::write(s.0.join("official").join("text").join("src").join("text.ct"), "fn g() {}\n").unwrap();
        let error = sync(&app, true).unwrap_err();
        assert!(
            error.contains("`text` is an official package whose files are not the ones carrot.lock pinned"),
            "{error}"
        );
        assert_eq!(sync(&app, false).unwrap(), Synced::Wrote);
        assert_eq!(sync(&app, true).unwrap(), Synced::UpToDate);

        // An official package is not declared in the manifest.
        fs::write(app.join("carrot.toml"), "[package]\nname = \"app\"\n[dependencies]\nyaml = true\n").unwrap();
        let error = resolve(&app, None, None, false).unwrap_err();
        assert!(error.contains("official packages are not declared"), "{error}");

        // The same directory reached as an official package and as a path is refused.
        fs::write(app.join("carrot.toml"), "[package]\nname = \"app\"\n[dependencies]\nb = \"../b\"\n").unwrap();
        s.package("b", "[package]\nname = \"b\"\n[dependencies]\nj = \"../official/json\"\n");
        let error = resolve(&app, None, None, false).unwrap_err();
        assert!(error.contains("which are the same files") && error.contains("the official packages"), "{error}");
        // SAFETY: as above.
        unsafe { std::env::remove_var(package::PACKAGES_ENV) };
    }

    #[test]
    fn errors_for_cycles_and_duplicate_names() {
        let s = Scratch::new("errors");
        s.package("a", "[package]\nname = \"a\"\n[dependencies]\nb = \"../b\"\n");
        s.package("b", "[package]\nname = \"b\"\n[dependencies]\na = \"../a\"\n");
        assert!(resolve(&s.0.join("a"), None, None, false).unwrap_err().contains("dependency cycle"));
        s.package("x", "[package]\nname = \"same\"\n");
        s.package("y", "[package]\nname = \"same\"\n");
        let app = s.package("app", "[package]\nname = \"app\"\n[dependencies]\nx = \"../x\"\ny = \"../y\"\n");
        assert!(resolve(&app, None, None, false).unwrap_err().contains("must be unique"));
    }

    #[test]
    fn checksums_cover_paths_and_contents_but_not_build_output() {
        let s = Scratch::new("sum");
        let dir = s.package("lib", "[package]\nname = \"lib\"\n");
        let first = checksum(&dir).unwrap();
        assert!(first.starts_with("sha256:") && first.len() == 7 + 64, "{first}");
        fs::create_dir_all(dir.join("target").join("carrot")).unwrap();
        fs::write(dir.join("target").join("carrot").join("out"), "x").unwrap();
        assert_eq!(checksum(&dir).unwrap(), first, "build output changed the checksum");
        fs::write(dir.join("src").join("lib.ct"), "fn g() {}\n").unwrap();
        assert_ne!(checksum(&dir).unwrap(), first);
    }

    #[test]
    fn checksums_ignore_the_packages_own_top_level_lockfile() {
        let s = Scratch::new("sum-lock");
        let dir = s.package("lib", "[package]\nname = \"lib\"\n");
        let first = checksum(&dir).unwrap();
        // Refreshing the package's own carrot.lock does not change the checksum other lockfiles record for it.
        fs::write(dir.join("carrot.lock"), "version = 1\n").unwrap();
        assert_eq!(checksum(&dir).unwrap(), first, "the top-level carrot.lock changed the checksum");
        fs::write(dir.join("carrot.lock"), "version = 1\n# refreshed\n").unwrap();
        assert_eq!(checksum(&dir).unwrap(), first);
        // A nested package's own lockfile is metadata too, so an official package with examples stays stable.
        fs::create_dir_all(dir.join("examples").join("demo").join("src")).unwrap();
        fs::write(dir.join("examples").join("demo").join("carrot.toml"), "[package]\nname = \"demo\"\n").unwrap();
        let with_nested = checksum(&dir).unwrap();
        assert_ne!(with_nested, first, "a nested package's files are package content");
        fs::write(dir.join("examples").join("demo").join("carrot.lock"), "version = 1\n").unwrap();
        assert_eq!(checksum(&dir).unwrap(), with_nested, "a nested package's carrot.lock changed the checksum");
        // Only a package lockfile is metadata; an unrelated file named carrot.lock inside src/ is package content.
        fs::write(dir.join("src").join("carrot.lock"), "version = 1\n").unwrap();
        assert_ne!(checksum(&dir).unwrap(), first);
        // The pre-PKG7 checksum that included the top-level lockfile is still recognized for pinned checkouts.
        let legacy = checksum_files(&dir, true).unwrap();
        assert!(legacy != checksum(&dir).unwrap());
        assert!(checksum_matches_legacy(&dir, &legacy, &checksum(&dir).unwrap()).unwrap());
        assert!(!checksum_matches_legacy(&dir, "sha256:bad", &checksum(&dir).unwrap()).unwrap());
    }

    #[test]
    fn a_patch_replaces_a_dependency_and_unused_patches_warn() {
        let s = Scratch::new("patch");
        s.package("lib", "[package]\nname = \"lib\"\nversion = \"0.1.0\"\n");
        s.package("fork", "[package]\nname = \"lib\"\nversion = \"0.1.1\"\n");
        s.package("unused", "[package]\nname = \"unused\"\n");
        // The fork provides package `lib` at version 0.1.1; app asks for `^0.1` from the original path.
        let app = s.package(
            "app",
            "[package]\nname = \"app\"\n[dependencies]\nlib = { path = \"../lib\", version = \"^0.1\" }\n\
             [patch]\nlib = { path = \"../fork\" }\ngone = { path = \"../unused\" }\n",
        );
        let resolution = resolve(&app, None, None, false).unwrap();
        let lib = resolution.lock.package("lib").unwrap();
        assert!(lib.patched, "the lockfile must record the override: {:?}", lib);
        assert_eq!(lib.version.as_deref(), Some("0.1.1"));
        assert!(resolution.lock.render().contains("source = \"patch\""));
        assert_eq!(resolution.warnings.len(), 1, "{:?}", resolution.warnings);
        assert!(resolution.warnings[0].contains("`[patch]` entry `gone`"), "{}", resolution.warnings[0]);
        assert!(resolution.warnings[0].contains("is not used"), "{}", resolution.warnings[0]);

        // A patch whose package is not the package it replaces is an error.
        s.package("other", "[package]\nname = \"other\"\n");
        let app2 = s.package(
            "app2",
            "[package]\nname = \"app2\"\n[dependencies]\nlib = { path = \"../original2\" }\n\
             [patch]\nlib = { path = \"../other\" }\n",
        );
        s.package("original2", "[package]\nname = \"lib\"\n");
        let error = resolve(&app2, None, None, false).unwrap_err();
        assert!(error.contains("a patch must provide the package it replaces"), "{error}");
    }
}
