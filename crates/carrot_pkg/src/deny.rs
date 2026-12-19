//! License, source, banned-package, and duplicate-version policy (`carrot deny`, issue #636).

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use carrot_query::lockfile::{self, LockedPackage, Lockfile};
use carrot_query::semver::{Version, VersionReq};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DenyLevel {
    Allow,
    Warn,
    Deny,
}

impl DenyLevel {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "allow" => Self::Allow,
            "warn" => Self::Warn,
            _ => Self::Deny,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DenyCheck {
    All,
    Licenses,
    Sources,
    Bans,
}

#[derive(Clone, Debug, Default)]
pub struct LicensePolicy {
    pub allow: Vec<String>,
    pub deny: Vec<String>,
    pub allow_unlicensed: bool,
}

#[derive(Clone, Debug)]
pub struct SourcePolicy {
    pub allow_registries: Vec<String>,
    pub allow_git: Vec<String>,
    pub allow_path: bool,
}

impl Default for SourcePolicy {
    fn default() -> Self {
        Self { allow_registries: Vec::new(), allow_git: Vec::new(), allow_path: true }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BannedPackage {
    pub name: String,
    pub version: Option<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug)]
pub struct BansPolicy {
    pub deny: Vec<BannedPackage>,
    pub multiple_versions: DenyLevel,
}

impl Default for BansPolicy {
    fn default() -> Self {
        Self { deny: Vec::new(), multiple_versions: DenyLevel::Allow }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Policy {
    pub licenses: LicensePolicy,
    pub sources: SourcePolicy,
    pub bans: BansPolicy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DenyViolation {
    pub kind: &'static str,
    pub level: DenyLevel,
    pub package: String,
    pub version: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Default)]
pub struct DenyReport {
    pub checked_packages: usize,
    pub violations: Vec<DenyViolation>,
}

impl DenyReport {
    pub fn has_errors(&self) -> bool {
        self.violations.iter().any(|v| v.level == DenyLevel::Deny)
    }

    pub fn format_human(&self) -> String {
        let mut out = String::new();
        for v in &self.violations {
            let sev = match v.level {
                DenyLevel::Deny => "error",
                DenyLevel::Warn => "warning",
                DenyLevel::Allow => continue,
            };
            let ver = v.version.as_deref().unwrap_or("-");
            out.push_str(&format!("{sev}[{}]: {} ({}): {}\n", v.kind, v.package, ver, v.message));
        }
        let errors = self.violations.iter().filter(|v| v.level == DenyLevel::Deny).count();
        let warnings = self.violations.iter().filter(|v| v.level == DenyLevel::Warn).count();
        out.push_str(&format!(
            "deny: {} package(s) checked, {} error(s), {} warning(s)\n",
            self.checked_packages, errors, warnings
        ));
        out
    }

    pub fn format_json(&self) -> String {
        let items: Vec<String> = self
            .violations
            .iter()
            .map(|v| {
                let level = match v.level {
                    DenyLevel::Deny => "error",
                    DenyLevel::Warn => "warning",
                    DenyLevel::Allow => "allow",
                };
                format!(
                    "{{\"kind\":{},\"level\":{},\"package\":{},\"version\":{},\"message\":{}}}",
                    json_str(v.kind),
                    json_str(level),
                    json_str(&v.package),
                    v.version.as_deref().map(json_str).unwrap_or_else(|| "null".to_string()),
                    json_str(&v.message),
                )
            })
            .collect();
        format!("{{\"checked_packages\":{},\"violations\":[{}]}}", self.checked_packages, items.join(","))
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

/// Parse `[policy.*]` sections from a `carrot.toml` manifest.
pub fn parse_policy(manifest_text: &str) -> Policy {
    let mut policy = Policy::default();
    let mut section = String::new();

    for raw_line in manifest_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        match (section.as_str(), key) {
            ("policy.licenses", "allow") => policy.licenses.allow = parse_string_array(val),
            ("policy.licenses", "deny") => policy.licenses.deny = parse_string_array(val),
            ("policy.licenses", "allow-unlicensed") => policy.licenses.allow_unlicensed = val == "true",
            ("policy.sources", "allow-registries") => policy.sources.allow_registries = parse_string_array(val),
            ("policy.sources", "allow-git") => policy.sources.allow_git = parse_string_array(val),
            ("policy.sources", "allow-path") => policy.sources.allow_path = val != "false",
            ("policy.bans", "deny") => policy.bans.deny = parse_banned_array(val),
            ("policy.bans", "multiple-versions") => policy.bans.multiple_versions = DenyLevel::parse(&unquote(val)),
            _ => {}
        }
    }
    policy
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
    inner.split(',').map(str::trim).filter(|x| !x.is_empty()).map(unquote).collect()
}

fn parse_banned_array(s: &str) -> Vec<BannedPackage> {
    let s = s.trim();
    let inner = s.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(s);
    let mut out = Vec::new();
    for item in inner.split(',').map(str::trim).filter(|x| !x.is_empty()) {
        if !item.starts_with('{') {
            out.push(BannedPackage { name: unquote(item), version: None, reason: None });
        }
    }
    out
}

/// Run `carrot deny` on the package/workspace in `dir`.
pub fn check_policy(dir: &Path, check: DenyCheck) -> Result<DenyReport, String> {
    let manifest_path = dir.join("carrot.toml");
    let manifest_text =
        fs::read_to_string(&manifest_path).map_err(|e| format!("failed to read {}: {e}", manifest_path.display()))?;
    let policy = parse_policy(&manifest_text);
    let lock = lockfile::read(dir)?.ok_or_else(|| format!("no carrot.lock found in {}", dir.display()))?;
    let licenses = HashMap::new();
    Ok(check_policy_on_lockfile(&policy, &lock, &licenses, check))
}

/// Pure core of `carrot deny`.
pub fn check_policy_on_lockfile(
    policy: &Policy,
    lock: &Lockfile,
    licenses: &HashMap<String, Option<String>>,
    check: DenyCheck,
) -> DenyReport {
    let mut report = DenyReport { checked_packages: lock.packages.len(), ..Default::default() };

    for pkg in &lock.packages {
        if matches!(check, DenyCheck::All | DenyCheck::Licenses) {
            check_license(policy, pkg, licenses.get(&pkg.name).and_then(|x| x.as_deref()), &mut report);
        }
        if matches!(check, DenyCheck::All | DenyCheck::Sources) {
            check_source(policy, pkg, &mut report);
        }
        if matches!(check, DenyCheck::All | DenyCheck::Bans) {
            check_bans(policy, pkg, &mut report);
        }
    }

    if matches!(check, DenyCheck::All | DenyCheck::Bans) && policy.bans.multiple_versions != DenyLevel::Allow {
        let mut versions_by_name: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for pkg in &lock.packages {
            if let Some(v) = &pkg.version {
                versions_by_name.entry(pkg.name.as_str()).or_default().push(v.as_str());
            }
        }
        for (name, mut vers) in versions_by_name {
            vers.sort();
            vers.dedup();
            if vers.len() > 1 {
                report.violations.push(DenyViolation {
                    kind: "duplicate-version",
                    level: policy.bans.multiple_versions,
                    package: name.to_string(),
                    version: None,
                    message: format!("multiple versions in lockfile: {}", vers.join(", ")),
                });
            }
        }
    }

    report
}

fn check_license(policy: &Policy, pkg: &LockedPackage, license: Option<&str>, report: &mut DenyReport) {
    if pkg.official {
        return;
    }
    let Some(lic) = license else {
        if !policy.licenses.allow_unlicensed && (!policy.licenses.allow.is_empty() || !policy.licenses.deny.is_empty())
        {
            report.violations.push(DenyViolation {
                kind: "license",
                level: DenyLevel::Deny,
                package: pkg.name.clone(),
                version: pkg.version.clone(),
                message: "package has no license field".to_string(),
            });
        }
        return;
    };

    if policy.licenses.deny.iter().any(|d| d == lic) {
        report.violations.push(DenyViolation {
            kind: "license",
            level: DenyLevel::Deny,
            package: pkg.name.clone(),
            version: pkg.version.clone(),
            message: format!("license `{lic}` is denied by policy"),
        });
        return;
    }

    if !policy.licenses.allow.is_empty() && !policy.licenses.allow.iter().any(|a| a == lic) {
        report.violations.push(DenyViolation {
            kind: "license",
            level: DenyLevel::Deny,
            package: pkg.name.clone(),
            version: pkg.version.clone(),
            message: format!("license `{lic}` is not in [policy.licenses].allow"),
        });
    }
}

fn check_source(policy: &Policy, pkg: &LockedPackage, report: &mut DenyReport) {
    if pkg.official {
        return;
    }
    if let Some(git) = &pkg.git {
        if !policy.sources.allow_git.is_empty() && !policy.sources.allow_git.iter().any(|p| git.url.starts_with(p)) {
            report.violations.push(DenyViolation {
                kind: "source",
                level: DenyLevel::Deny,
                package: pkg.name.clone(),
                version: pkg.version.clone(),
                message: format!("git source `{}` is not allowed by policy", git.url),
            });
        }
    } else if !policy.sources.allow_path {
        report.violations.push(DenyViolation {
            kind: "source",
            level: DenyLevel::Deny,
            package: pkg.name.clone(),
            version: pkg.version.clone(),
            message: "path dependencies are disallowed by [policy.sources].allow-path = false".to_string(),
        });
    }
}

fn check_bans(policy: &Policy, pkg: &LockedPackage, report: &mut DenyReport) {
    for banned in &policy.bans.deny {
        if banned.name != pkg.name {
            continue;
        }
        let matches_version = match (&banned.version, &pkg.version) {
            (None, _) => true,
            (Some(req_str), Some(ver_str)) => VersionReq::parse(req_str)
                .ok()
                .zip(Version::parse(ver_str).ok())
                .is_some_and(|(req, ver)| req.matches(&ver)),
            (Some(_), None) => false,
        };
        if matches_version {
            let reason = banned.reason.as_deref().unwrap_or("package is banned by [policy.bans]");
            report.violations.push(DenyViolation {
                kind: "ban",
                level: DenyLevel::Deny,
                package: pkg.name.clone(),
                version: pkg.version.clone(),
                message: reason.to_string(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use carrot_query::lockfile::{GitRef, GitSource};

    #[test]
    fn checks_licenses_sources_and_bans() {
        let manifest = r#"
[package]
name = "app"
version = "0.1.0"

[policy.licenses]
allow = ["MIT", "Apache-2.0"]
deny = ["GPL-3.0-only"]

[policy.sources]
allow-git = ["https://github.com/carrot-lang/"]

[policy.bans]
deny = ["bad_pkg"]
"#;
        let policy = parse_policy(manifest);
        let lock = Lockfile {
            packages: vec![
                LockedPackage {
                    name: "good_pkg".into(),
                    version: Some("1.0.0".into()),
                    git: Some(GitSource {
                        url: "https://github.com/carrot-lang/good_pkg.git".into(),
                        reference: GitRef::Branch("main".into()),
                        subdir: None,
                        commit: "abc".into(),
                    }),
                    official: false,
                    patched: false,
                    checksum: None,
                    dependencies: vec![],
                },
                LockedPackage {
                    name: "bad_pkg".into(),
                    version: Some("0.2.0".into()),
                    git: Some(GitSource {
                        url: "https://evil.example.com/bad_pkg.git".into(),
                        reference: GitRef::Branch("main".into()),
                        subdir: None,
                        commit: "def".into(),
                    }),
                    official: false,
                    patched: false,
                    checksum: None,
                    dependencies: vec![],
                },
            ],
        };
        let mut licenses = HashMap::new();
        licenses.insert("good_pkg".to_string(), Some("MIT".to_string()));
        licenses.insert("bad_pkg".to_string(), Some("GPL-3.0-only".to_string()));

        let report = check_policy_on_lockfile(&policy, &lock, &licenses, DenyCheck::All);
        assert!(report.has_errors());
        assert_eq!(report.violations.len(), 3);
    }
}
