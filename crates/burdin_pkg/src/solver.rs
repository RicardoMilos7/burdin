//! SemVer version solver: unification, minimal-version selection, source precedence, and conflict diagnostics
//! (`spec/packages.md`, PKG38-PKG41).
//!
//! Algorithm: deterministic backtracking constraint solver. Pure greedy selection fails on diamond dependencies when
//! the first chosen version of an intermediate package introduces a transitive conflict that another compatible version
//! avoids; backtracking solves diamond graphs cleanly without the complexity of a full CDCL/PubGrub SAT solver.

use burdin_query::semver::{Version, VersionReq};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Version selection strategy when multiple candidate versions satisfy all requirements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Strategy {
    /// Minimal-version selection (MVS): choose the lowest version that satisfies every requirement.
    #[default]
    Minimal,
    /// Choose the highest version that satisfies every requirement.
    Highest,
}

/// Where a candidate package comes from, ordered by precedence: `path > git > official > registry` (PKG40).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceKind {
    Registry = 0,
    Official = 1,
    Git = 2,
    Path = 3,
}

impl SourceKind {
    /// Numeric precedence rank; higher wins when the same package is available from multiple sources.
    pub fn precedence(self) -> u8 {
        self as u8
    }
}

impl fmt::Display for SourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path => f.write_str("path"),
            Self::Git => f.write_str("git"),
            Self::Official => f.write_str("official"),
            Self::Registry => f.write_str("registry"),
        }
    }
}

/// One version requirement placed on `package` by `dependent`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requirement {
    pub dependent: String,
    pub package: String,
    pub req: VersionReq,
}

/// One available version of a package in the candidate catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub package: String,
    pub version: Version,
    pub source: SourceKind,
    pub deps: Vec<(String, VersionReq)>,
}

/// The unified version assignment produced by [`solve`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SolveResult {
    pub selected: BTreeMap<String, Candidate>,
}

/// A structured version-solving conflict diagnostic (PKG41).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub package: String,
    pub requirements: Vec<(String, VersionReq)>,
    pub available: Vec<Version>,
}

impl fmt::Display for Conflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "failed to resolve version for package `{}`:", self.package)?;
        for (dependent, req) in &self.requirements {
            writeln!(f, "  - `{dependent}` requires `{} {req}`", self.package)?;
        }
        if self.available.is_empty() {
            write!(f, "  no versions of `{}` are available", self.package)
        } else {
            let versions: Vec<String> = self.available.iter().map(ToString::to_string).collect();
            write!(f, "  available versions of `{}`: {}", self.package, versions.join(", "))
        }
    }
}

/// Filters `candidates` to the highest-precedence [`SourceKind`] present (`path > git > official > registry`).
pub fn apply_source_precedence(candidates: &[Candidate]) -> Vec<Candidate> {
    let Some(best) = candidates.iter().map(|c| c.source.precedence()).max() else {
        return Vec::new();
    };
    candidates.iter().filter(|c| c.source.precedence() == best).cloned().collect()
}

/// Solves version constraints starting from `roots` against `catalog` using `strategy`.
///
/// Every package name is unified to a single [`Candidate`] across the graph. Source precedence (`path > git > official
/// > registry`) is applied per package before selecting versions.
pub fn solve(
    roots: &[Requirement],
    catalog: &BTreeMap<String, Vec<Candidate>>,
    strategy: Strategy,
) -> Result<SolveResult, Conflict> {
    // Pre-filter catalog by source precedence and sort candidates according to strategy.
    let mut ordered_catalog: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();
    for (name, candidates) in catalog {
        let mut filtered = apply_source_precedence(candidates);
        filtered.sort_by(|a, b| match strategy {
            Strategy::Minimal => a.version.cmp(&b.version),
            Strategy::Highest => b.version.cmp(&a.version),
        });
        ordered_catalog.insert(name.clone(), filtered);
    }

    let mut constraints: BTreeMap<String, Vec<(String, VersionReq)>> = BTreeMap::new();
    for r in roots {
        constraints.entry(r.package.clone()).or_default().push((r.dependent.clone(), r.req.clone()));
    }
    let mut selected: BTreeMap<String, Candidate> = BTreeMap::new();
    let mut best_conflict: Option<Conflict> = None;

    if backtrack(&ordered_catalog, &constraints, &mut selected, &mut best_conflict) {
        Ok(SolveResult { selected })
    } else {
        Err(best_conflict.unwrap_or_else(|| Conflict {
            package: roots.first().map(|r| r.package.clone()).unwrap_or_default(),
            requirements: Vec::new(),
            available: Vec::new(),
        }))
    }
}

fn backtrack(
    catalog: &BTreeMap<String, Vec<Candidate>>,
    constraints: &BTreeMap<String, Vec<(String, VersionReq)>>,
    selected: &mut BTreeMap<String, Candidate>,
    best_conflict: &mut Option<Conflict>,
) -> bool {
    // Verify all already-selected packages still satisfy all active constraints.
    for (pkg, cand) in selected.iter() {
        if let Some(reqs) = constraints.get(pkg)
            && !reqs.iter().all(|(_, req)| req.matches(&cand.version))
        {
            record_conflict(pkg, reqs, catalog, best_conflict);
            return false;
        }
    }

    // Pick the next unresolved package in deterministic alphabetical order.
    let next_pkg = constraints.keys().find(|pkg| !selected.contains_key(*pkg)).cloned();
    let Some(pkg) = next_pkg else {
        return true;
    };

    let reqs = constraints.get(&pkg).cloned().unwrap_or_default();
    let candidates = catalog.get(&pkg).cloned().unwrap_or_default();
    let matching: Vec<Candidate> =
        candidates.iter().filter(|c| reqs.iter().all(|(_, req)| req.matches(&c.version))).cloned().collect();

    if matching.is_empty() {
        record_conflict(&pkg, &reqs, catalog, best_conflict);
        return false;
    }

    for cand in matching {
        let mut next_constraints = constraints.clone();
        for (dep_name, dep_req) in &cand.deps {
            next_constraints
                .entry(dep_name.clone())
                .or_default()
                .push((format!("{} {}", cand.package, cand.version), dep_req.clone()));
        }
        selected.insert(pkg.clone(), cand);
        if backtrack(catalog, &next_constraints, selected, best_conflict) {
            return true;
        }
        selected.remove(&pkg);
    }

    false
}

fn record_conflict(
    pkg: &str,
    reqs: &[(String, VersionReq)],
    catalog: &BTreeMap<String, Vec<Candidate>>,
    best_conflict: &mut Option<Conflict>,
) {
    let available: Vec<Version> = catalog
        .get(pkg)
        .map(|cs| {
            let set: BTreeSet<Version> = cs.iter().map(|c| c.version.clone()).collect();
            set.into_iter().collect()
        })
        .unwrap_or_default();
    let conflict = Conflict { package: pkg.to_string(), requirements: reqs.to_vec(), available };
    // Prefer the conflict with more requirements (more informative diamond conflict).
    let replace = match best_conflict {
        None => true,
        Some(prev) => conflict.requirements.len() >= prev.requirements.len(),
    };
    if replace {
        *best_conflict = Some(conflict);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ver(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn req(s: &str) -> VersionReq {
        VersionReq::parse(s).unwrap()
    }

    fn cand(pkg: &str, v: &str, source: SourceKind, deps: &[(&str, &str)]) -> Candidate {
        Candidate {
            package: pkg.to_string(),
            version: ver(v),
            source,
            deps: deps.iter().map(|(d, r)| ((*d).to_string(), req(r))).collect(),
        }
    }

    #[test]
    fn minimal_version_selection_picks_lowest_matching() {
        let mut catalog = BTreeMap::new();
        catalog.insert(
            "log".to_string(),
            vec![
                cand("log", "1.0.0", SourceKind::Registry, &[]),
                cand("log", "1.2.0", SourceKind::Registry, &[]),
                cand("log", "1.5.0", SourceKind::Registry, &[]),
                cand("log", "2.0.0", SourceKind::Registry, &[]),
            ],
        );
        let roots = vec![Requirement { dependent: "app".to_string(), package: "log".to_string(), req: req("^1.2.0") }];
        let minimal = solve(&roots, &catalog, Strategy::Minimal).unwrap();
        assert_eq!(minimal.selected["log"].version, ver("1.2.0"));

        let highest = solve(&roots, &catalog, Strategy::Highest).unwrap();
        assert_eq!(highest.selected["log"].version, ver("1.5.0"));
    }

    #[test]
    fn diamond_dependency_unifies_with_backtracking() {
        // `app` depends on `a ^1.0` and `b ^1.0`.
        // `a 1.0.0` requires `c ^1.0`, while `a 1.1.0` requires `c ^2.0`.
        // `b 1.0.0` requires `c ^2.0`.
        // Under MVS, `a 1.0.0` is tried first, conflicts with `b 1.0.0` on `c`, so solver backtracks to `a 1.1.0` + `c 2.0.0`.
        let mut catalog = BTreeMap::new();
        catalog.insert(
            "a".to_string(),
            vec![
                cand("a", "1.0.0", SourceKind::Registry, &[("c", "^1.0")]),
                cand("a", "1.1.0", SourceKind::Registry, &[("c", "^2.0")]),
            ],
        );
        catalog.insert("b".to_string(), vec![cand("b", "1.0.0", SourceKind::Registry, &[("c", "^2.0")])]);
        catalog.insert(
            "c".to_string(),
            vec![
                cand("c", "1.0.0", SourceKind::Registry, &[]),
                cand("c", "2.0.0", SourceKind::Registry, &[]),
                cand("c", "2.1.0", SourceKind::Registry, &[]),
            ],
        );
        let roots = vec![
            Requirement { dependent: "app".to_string(), package: "a".to_string(), req: req("^1.0") },
            Requirement { dependent: "app".to_string(), package: "b".to_string(), req: req("^1.0") },
        ];
        let res = solve(&roots, &catalog, Strategy::Minimal).unwrap();
        assert_eq!(res.selected["a"].version, ver("1.1.0"));
        assert_eq!(res.selected["b"].version, ver("1.0.0"));
        assert_eq!(res.selected["c"].version, ver("2.0.0"));
    }

    #[test]
    fn source_precedence_prefers_path_over_git_over_registry() {
        let mut catalog = BTreeMap::new();
        catalog.insert(
            "util".to_string(),
            vec![
                cand("util", "1.0.0", SourceKind::Registry, &[]),
                cand("util", "1.2.0", SourceKind::Git, &[]),
                cand("util", "1.5.0", SourceKind::Path, &[]),
            ],
        );
        let roots = vec![Requirement { dependent: "app".to_string(), package: "util".to_string(), req: req("^1.0") }];
        let res = solve(&roots, &catalog, Strategy::Minimal).unwrap();
        assert_eq!(res.selected["util"].source, SourceKind::Path);
        assert_eq!(res.selected["util"].version, ver("1.5.0"));
    }

    #[test]
    fn conflict_diagnostic_names_package_dependents_and_available_versions() {
        let mut catalog = BTreeMap::new();
        catalog.insert("a".to_string(), vec![cand("a", "1.0.0", SourceKind::Registry, &[("c", "^1.0")])]);
        catalog.insert("b".to_string(), vec![cand("b", "1.0.0", SourceKind::Registry, &[("c", "^2.0")])]);
        catalog.insert(
            "c".to_string(),
            vec![cand("c", "1.0.0", SourceKind::Registry, &[]), cand("c", "2.0.0", SourceKind::Registry, &[])],
        );
        let roots = vec![
            Requirement { dependent: "app".to_string(), package: "a".to_string(), req: req("^1.0") },
            Requirement { dependent: "app".to_string(), package: "b".to_string(), req: req("^1.0") },
        ];
        let err = solve(&roots, &catalog, Strategy::Minimal).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("failed to resolve version for package `c`"), "{msg}");
        assert!(msg.contains("`a 1.0.0` requires `c ^1.0`"), "{msg}");
        assert!(msg.contains("`b 1.0.0` requires `c ^2.0`"), "{msg}");
        assert!(msg.contains("available versions of `c`: 1.0.0, 2.0.0"), "{msg}");
    }
}
