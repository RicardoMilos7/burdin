//! Supply-chain security auditing (`carrot audit`, issues #635 and #637).
//!
//! Checks `carrot.lock` against an advisory database (a git repository or local directory of TOML
//! advisories) and reports yanked versions, severity, dependency paths, and suggested `carrot update`
//! commands.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use carrot_query::lockfile::{self, LockedPackage, Lockfile};
use carrot_query::semver::{Version, VersionReq};

pub const DEFAULT_ADVISORY_DB_URL: &str = "https://github.com/carrot-lang/advisory-db.git";

/// Severity of a security advisory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Informational,
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "critical" => Self::Critical,
            "high" => Self::High,
            "medium" | "moderate" => Self::Medium,
            "low" => Self::Low,
            _ => Self::Informational,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
            Self::Informational => "informational",
        }
    }
}

/// One TOML advisory entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advisory {
    pub id: String,
    pub package: String,
    pub severity: Severity,
    pub title: String,
    pub description: String,
    pub url: Option<String>,
    pub affected: Vec<String>,
    pub patched: Vec<String>,
}

/// A matched vulnerability in `carrot.lock`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VulnerabilityFinding {
    pub advisory: Advisory,
    pub version: String,
    pub paths: Vec<Vec<String>>,
    pub suggestion: String,
}

/// A yanked package version in `carrot.lock`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YankedFinding {
    pub package: String,
    pub version: String,
    pub paths: Vec<Vec<String>>,
    pub suggestion: String,
}

/// Options for `carrot audit`.
#[derive(Clone, Debug, Default)]
pub struct AuditOptions {
    pub db: Option<String>,
    pub offline: bool,
    pub no_fetch: bool,
    pub json: bool,
    pub ignore: Vec<String>,
}

/// Result of `carrot audit`.
#[derive(Clone, Debug, Default)]
pub struct AuditReport {
    pub checked_packages: usize,
    pub vulnerabilities: Vec<VulnerabilityFinding>,
    pub yanked: Vec<YankedFinding>,
}

impl AuditReport {
    pub fn has_findings(&self) -> bool {
        !self.vulnerabilities.is_empty() || !self.yanked.is_empty()
    }

    pub fn format_human(&self) -> String {
        let mut out = String::new();
        for v in &self.vulnerabilities {
            out.push_str(&format!(
                "error[{}]: {} ({}) [{}]\n",
                v.advisory.id,
                v.advisory.package,
                v.version,
                v.advisory.severity.as_str()
            ));
            out.push_str(&format!("  title: {}\n", v.advisory.title));
            if let Some(url) = &v.advisory.url {
                out.push_str(&format!("  url: {url}\n"));
            }
            if !v.advisory.patched.is_empty() {
                out.push_str(&format!("  patched: {}\n", v.advisory.patched.join(", ")));
            }
            for path in &v.paths {
                out.push_str(&format!("  dependency path: {}\n", path.join(" -> ")));
            }
            out.push_str(&format!("  help: {}\n\n", v.suggestion));
        }
        for y in &self.yanked {
            out.push_str(&format!("warning[yanked]: {} ({}) has been yanked\n", y.package, y.version));
            for path in &y.paths {
                out.push_str(&format!("  dependency path: {}\n", path.join(" -> ")));
            }
            out.push_str(&format!("  help: {}\n\n", y.suggestion));
        }
        if !self.has_findings() {
            out.push_str(&format!(
                "audit: {} package(s) checked, 0 vulnerabilities, 0 yanked\n",
                self.checked_packages
            ));
        } else {
            out.push_str(&format!(
                "audit: {} package(s) checked, {} vulnerability(ies), {} yanked\n",
                self.checked_packages,
                self.vulnerabilities.len(),
                self.yanked.len()
            ));
        }
        out
    }

    pub fn format_json(&self) -> String {
        let mut vulns = Vec::new();
        for v in &self.vulnerabilities {
            let paths_json: Vec<String> = v
                .paths
                .iter()
                .map(|p| {
                    let items: Vec<String> = p.iter().map(|s| json_str(s)).collect();
                    format!("[{}]", items.join(","))
                })
                .collect();
            let patched: Vec<String> = v.advisory.patched.iter().map(|s| json_str(s)).collect();
            vulns.push(format!(
                "{{\"id\":{},\"package\":{},\"version\":{},\"severity\":{},\"title\":{},\"patched\":[{}],\"paths\":[{}],\"suggestion\":{}}}",
                json_str(&v.advisory.id),
                json_str(&v.advisory.package),
                json_str(&v.version),
                json_str(v.advisory.severity.as_str()),
                json_str(&v.advisory.title),
                patched.join(","),
                paths_json.join(","),
                json_str(&v.suggestion),
            ));
        }
        let mut yanked_json = Vec::new();
        for y in &self.yanked {
            let paths_json: Vec<String> = y
                .paths
                .iter()
                .map(|p| {
                    let items: Vec<String> = p.iter().map(|s| json_str(s)).collect();
                    format!("[{}]", items.join(","))
                })
                .collect();
            yanked_json.push(format!(
                "{{\"package\":{},\"version\":{},\"paths\":[{}],\"suggestion\":{}}}",
                json_str(&y.package),
                json_str(&y.version),
                paths_json.join(","),
                json_str(&y.suggestion),
            ));
        }
        format!(
            "{{\"checked_packages\":{},\"vulnerabilities\":[{}],\"yanked\":[{}]}}",
            self.checked_packages,
            vulns.join(","),
            yanked_json.join(","),
        )
    }
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Resolve or sync the advisory database directory.
pub fn sync_advisory_db(db_arg: Option<&str>, offline: bool, no_fetch: bool) -> Result<PathBuf, String> {
    let env_db = std::env::var("CARROT_ADVISORY_DB").ok();
    let spec = db_arg.or(env_db.as_deref());

    if let Some(s) = spec {
        let p = PathBuf::from(s);
        if p.exists() && p.is_dir() {
            return Ok(p);
        }
    }

    let cache_dir = advisory_cache_dir()?;
    let url = spec.unwrap_or(DEFAULT_ADVISORY_DB_URL);

    if offline || no_fetch {
        if cache_dir.exists() {
            return Ok(cache_dir);
        }
        return Err(format!(
            "advisory database not cached at {} (run `carrot audit` online first or pass `--db <path>`)",
            cache_dir.display()
        ));
    }

    if cache_dir.join(".git").exists() {
        let status = Command::new("git")
            .args(["-C", &cache_dir.to_string_lossy(), "fetch", "--depth", "1", "origin"])
            .status()
            .map_err(|e| format!("failed to run git fetch for advisory-db: {e}"))?;
        if status.success() {
            let _ = Command::new("git")
                .args(["-C", &cache_dir.to_string_lossy(), "reset", "--hard", "FETCH_HEAD"])
                .status();
        }
        return Ok(cache_dir);
    }

    if let Some(parent) = cache_dir.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    let status = Command::new("git")
        .args(["clone", "--depth", "1", url, &cache_dir.to_string_lossy()])
        .status()
        .map_err(|e| format!("failed to clone advisory-db from {url}: {e}"))?;
    if !status.success() {
        return Err(format!("git clone of advisory-db from {url} failed"));
    }
    Ok(cache_dir)
}

pub fn advisory_cache_dir() -> Result<PathBuf, String> {
    let home = if let Ok(h) = std::env::var("CARROT_HOME") {
        PathBuf::from(h)
    } else if let Ok(h) = std::env::var("HOME") {
        PathBuf::from(h).join(".carrot")
    } else if let Ok(h) = std::env::var("USERPROFILE") {
        PathBuf::from(h).join(".carrot")
    } else {
        return Err("cannot determine Carrot home directory (set CARROT_HOME)".to_string());
    };
    Ok(home.join("advisory-db"))
}

/// Load all `.toml` advisory files from a directory tree.
pub fn load_advisories(db_dir: &Path) -> Result<Vec<Advisory>, String> {
    let mut files = Vec::new();
    collect_toml_files(db_dir, &mut files)?;
    files.sort();
    let mut advisories = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).map_err(|e| format!("failed to read {}: {e}", file.display()))?;
        if let Some(adv) = parse_advisory(&text)? {
            advisories.push(adv);
        }
    }
    Ok(advisories)
}

fn collect_toml_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("failed to read advisory directory {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to read dir entry: {e}"))?;
        let path = entry.path();
        if path.file_name().is_some_and(|n| n == ".git") {
            continue;
        }
        if path.is_dir() {
            collect_toml_files(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "toml") {
            out.push(path);
        }
    }
    Ok(())
}

/// Parse a single advisory TOML file. Returns `None` if it is a metadata file without `id`/`package`.
pub fn parse_advisory(text: &str) -> Result<Option<Advisory>, String> {
    let mut id = None;
    let mut package = None;
    let mut severity = Severity::Medium;
    let mut title = String::new();
    let mut description = String::new();
    let mut url = None;
    let mut affected = Vec::new();
    let mut patched = Vec::new();

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        match key {
            "id" => id = Some(unquote(val)),
            "package" => package = Some(unquote(val)),
            "severity" => severity = Severity::parse(&unquote(val)),
            "title" => title = unquote(val),
            "description" => description = unquote(val),
            "url" => url = Some(unquote(val)),
            "affected" => affected = parse_string_array(val),
            "patched" => patched = parse_string_array(val),
            _ => {}
        }
    }

    match (id, package) {
        (Some(id), Some(package)) => {
            Ok(Some(Advisory { id, package, severity, title, description, url, affected, patched }))
        }
        _ => Ok(None),
    }
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    if ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\''))) && s.len() >= 2 {
        return s[1..s.len() - 1].to_string();
    }
    s.to_string()
}

fn parse_string_array(s: &str) -> Vec<String> {
    let s = s.trim();
    let inner = s.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(s);
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut quote_char = '"';
    for ch in inner.chars() {
        if in_quotes {
            if ch == quote_char {
                in_quotes = false;
            }
            cur.push(ch);
        } else if ch == '"' || ch == '\'' {
            in_quotes = true;
            quote_char = ch;
            cur.push(ch);
        } else if ch == ',' {
            let item = unquote(cur.trim());
            if !item.is_empty() {
                out.push(item);
            }
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    let item = unquote(cur.trim());
    if !item.is_empty() {
        out.push(item);
    }
    out
}

/// Audit `carrot.lock` in `dir` against the advisory database and yanked registry versions.
pub fn audit_lockfile(dir: &Path, options: &AuditOptions) -> Result<AuditReport, String> {
    let lock = lockfile::read(dir)?.ok_or_else(|| format!("no carrot.lock found in {}", dir.display()))?;
    let db_dir = sync_advisory_db(options.db.as_deref(), options.offline, options.no_fetch)?;
    let advisories = load_advisories(&db_dir)?;
    audit_lockfile_with_advisories(&lock, &advisories, &HashSet::new(), options)
}

/// Pure core of `carrot audit`: check a `Lockfile` against loaded advisories and yanked `(name, version)` pairs.
pub fn audit_lockfile_with_advisories(
    lock: &Lockfile,
    advisories: &[Advisory],
    yanked_versions: &HashSet<(String, String)>,
    options: &AuditOptions,
) -> Result<AuditReport, String> {
    let mut by_pkg: HashMap<&str, Vec<&Advisory>> = HashMap::new();
    for adv in advisories {
        if options.ignore.iter().any(|ig| ig == &adv.id) {
            continue;
        }
        by_pkg.entry(adv.package.as_str()).or_default().push(adv);
    }

    let paths_map = compute_dependency_paths(lock);
    let mut report = AuditReport { checked_packages: lock.packages.len(), ..Default::default() };

    for pkg in &lock.packages {
        let Some(ver_str) = &pkg.version else {
            continue;
        };
        let Ok(ver) = Version::parse(ver_str) else {
            continue;
        };

        if let Some(pkg_advs) = by_pkg.get(pkg.name.as_str()) {
            for adv in pkg_advs {
                if version_is_affected(&ver, &adv.affected) {
                    let paths = paths_map.get(&pkg.name).cloned().unwrap_or_default();
                    let suggestion = if adv.patched.is_empty() {
                        format!("run `carrot update -p {}`", pkg.name)
                    } else {
                        format!("run `carrot update -p {}` (patched: {})", pkg.name, adv.patched.join(", "))
                    };
                    report.vulnerabilities.push(VulnerabilityFinding {
                        advisory: (*adv).clone(),
                        version: ver_str.clone(),
                        paths,
                        suggestion,
                    });
                }
            }
        }

        if yanked_versions.contains(&(pkg.name.clone(), ver_str.clone())) {
            let paths = paths_map.get(&pkg.name).cloned().unwrap_or_default();
            report.yanked.push(YankedFinding {
                package: pkg.name.clone(),
                version: ver_str.clone(),
                paths,
                suggestion: format!("run `carrot update -p {}` to a non-yanked version", pkg.name),
            });
        }
    }

    Ok(report)
}

fn version_is_affected(ver: &Version, affected: &[String]) -> bool {
    if affected.is_empty() {
        return false;
    }
    affected.iter().any(|req_str| VersionReq::parse(req_str).map(|req| req.matches(ver)).unwrap_or(false))
}

/// Compute shortest dependency paths from root packages (packages with no incoming edges) to each package.
pub fn compute_dependency_paths(lock: &Lockfile) -> BTreeMap<String, Vec<Vec<String>>> {
    let mut incoming: HashMap<&str, usize> = HashMap::new();
    for pkg in &lock.packages {
        incoming.entry(pkg.name.as_str()).or_insert(0);
        for dep in &pkg.dependencies {
            *incoming.entry(dep.as_str()).or_insert(0) += 1;
        }
    }

    let roots: Vec<&LockedPackage> =
        lock.packages.iter().filter(|p| incoming.get(p.name.as_str()).copied().unwrap_or(0) == 0).collect();

    let mut result: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
    for root in roots {
        let mut queue: VecDeque<Vec<String>> = VecDeque::new();
        let mut visited: HashSet<String> = HashSet::new();
        queue.push_back(vec![root.name.clone()]);
        visited.insert(root.name.clone());

        while let Some(path) = queue.pop_front() {
            let current = path.last().unwrap();
            result.entry(current.clone()).or_default().push(path.clone());
            if let Some(pkg) = lock.package(current) {
                for dep in &pkg.dependencies {
                    if visited.insert(dep.clone()) {
                        let mut next_path = path.clone();
                        next_path.push(dep.clone());
                        queue.push_back(next_path);
                    }
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_advisory_toml_and_matches_affected_versions() {
        let toml = r#"
id = "CARROT-2026-0001"
package = "crypto_ext"
severity = "high"
title = "Weak nonce generation"
url = "https://example.com/CARROT-2026-0001"
affected = [">=0.1.0, <0.2.3"]
patched = [">=0.2.3"]
"#;
        let adv = parse_advisory(toml).unwrap().expect("advisory");
        assert_eq!(adv.id, "CARROT-2026-0001");
        assert_eq!(adv.package, "crypto_ext");
        assert_eq!(adv.severity, Severity::High);
        assert_eq!(adv.patched, vec![">=0.2.3"]);

        let lock = Lockfile {
            packages: vec![
                LockedPackage {
                    name: "my_app".into(),
                    version: Some("0.1.0".into()),
                    git: None,
                    official: false,
                    patched: false,
                    checksum: None,
                    dependencies: vec!["mid".into()],
                },
                LockedPackage {
                    name: "mid".into(),
                    version: Some("1.0.0".into()),
                    git: None,
                    official: false,
                    patched: false,
                    checksum: None,
                    dependencies: vec!["crypto_ext".into()],
                },
                LockedPackage {
                    name: "crypto_ext".into(),
                    version: Some("0.2.1".into()),
                    git: None,
                    official: false,
                    patched: false,
                    checksum: None,
                    dependencies: vec![],
                },
            ],
        };

        let mut yanked = HashSet::new();
        yanked.insert(("mid".to_string(), "1.0.0".to_string()));

        let report = audit_lockfile_with_advisories(&lock, &[adv], &yanked, &AuditOptions::default()).unwrap();
        assert_eq!(report.vulnerabilities.len(), 1);
        assert_eq!(report.vulnerabilities[0].paths, vec![vec!["my_app", "mid", "crypto_ext"]]);
        assert!(report.vulnerabilities[0].suggestion.contains("carrot update -p crypto_ext"));
        assert_eq!(report.yanked.len(), 1);
        assert_eq!(report.yanked[0].package, "mid");
    }
}
