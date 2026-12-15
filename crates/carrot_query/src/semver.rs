//! Semantic versioning (SemVer 2.0.0) and Cargo-compatible version requirement parsing (`spec/packages.md`, PKG38).
//!
//! Supported requirement syntax:
//! - Caret (default when bare): `^1.2.3` / `1.2.3`, `^0.2.3`, `^0.0.3`, `^1.2`, `^1`, `^0.0`, `^0`
//! - Tilde: `~1.2.3`, `~1.2`, `~1`
//! - Wildcard: `*`, `1.*`, `1.2.*` (`x` and `X` are accepted in place of `*`)
//! - Exact: `=1.2.3`, `=1.2`, `=1`
//! - Comparisons: `>`, `>=`, `<`, `<=` with full or partial versions
//! - Compound requirements: comma-separated comparators (logical AND), e.g. `>=1.2.0, <2.0.0`
//! - Alternatives: `||`-separated groups (logical OR), e.g. `^1.2.3 || ~2.4`

use std::cmp::Ordering;
use std::fmt;

/// One dot-separated identifier of a SemVer pre-release tag.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PrereleaseId {
    Numeric(u64),
    AlphaNumeric(String),
}

impl Ord for PrereleaseId {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            (Self::Numeric(_), Self::AlphaNumeric(_)) => Ordering::Less,
            (Self::AlphaNumeric(_), Self::Numeric(_)) => Ordering::Greater,
            (Self::AlphaNumeric(a), Self::AlphaNumeric(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PrereleaseId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for PrereleaseId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Numeric(n) => write!(f, "{n}"),
            Self::AlphaNumeric(s) => f.write_str(s),
        }
    }
}

/// A SemVer 2.0.0 version: `major.minor.patch[-pre][+build]`.
///
/// Equality and ordering follow SemVer 2.0.0 §10–§11: build metadata does not affect precedence.
#[derive(Clone, Debug)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<PrereleaseId>,
    pub build: Vec<String>,
}

impl Version {
    /// Creates a release version with no pre-release or build metadata.
    pub fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self { major, minor, patch, pre: Vec::new(), build: Vec::new() }
    }

    /// Parses a SemVer 2.0.0 version string.
    pub fn parse(input: &str) -> Result<Self, String> {
        let s = input.trim();
        if s.is_empty() {
            return Err("version cannot be empty".to_string());
        }
        let (core_and_pre, build) = match s.split_once('+') {
            Some((left, right)) => (left, parse_build(right)?),
            None => (s, Vec::new()),
        };
        let (core, pre) = match core_and_pre.split_once('-') {
            Some((left, right)) => (left, parse_prerelease(right)?),
            None => (core_and_pre, Vec::new()),
        };
        let mut parts = core.split('.');
        let major = parse_numeric_id(parts.next().unwrap_or(""), "major")?;
        let minor = parse_numeric_id(
            parts.next().ok_or_else(|| format!("invalid version `{s}`: expected `major.minor.patch`"))?,
            "minor",
        )?;
        let patch = parse_numeric_id(
            parts.next().ok_or_else(|| format!("invalid version `{s}`: expected `major.minor.patch`"))?,
            "patch",
        )?;
        if parts.next().is_some() {
            return Err(format!("invalid version `{s}`: too many numeric components"));
        }
        Ok(Self { major, minor, patch, pre, build })
    }

    /// Whether this version has a pre-release tag.
    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.major
            .cmp(&other.major)
            .then_with(|| self.minor.cmp(&other.minor))
            .then_with(|| self.patch.cmp(&other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            f.write_str("-")?;
            for (i, id) in self.pre.iter().enumerate() {
                if i > 0 {
                    f.write_str(".")?;
                }
                write!(f, "{id}")?;
            }
        }
        if !self.build.is_empty() {
            f.write_str("+")?;
            for (i, id) in self.build.iter().enumerate() {
                if i > 0 {
                    f.write_str(".")?;
                }
                f.write_str(id)?;
            }
        }
        Ok(())
    }
}

/// The operator of a single version comparator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Exact,
    Greater,
    GreaterEq,
    Less,
    LessEq,
    Tilde,
    Caret,
    Wildcard,
}

/// One comparator inside a [`VersionReq`], such as `^1.2.3` or `<2.0.0`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparator {
    pub op: Op,
    /// `None` only for a bare `*` wildcard.
    pub major: Option<u64>,
    pub minor: Option<u64>,
    pub patch: Option<u64>,
    pub pre: Vec<PrereleaseId>,
}

impl Comparator {
    /// Whether `version` satisfies this comparator.
    pub fn matches(&self, version: &Version) -> bool {
        if version.is_prerelease() && !self.matches_prerelease_core(version) {
            return false;
        }
        self.matches_ignoring_prerelease(version)
    }

    /// The operator test alone, without the pre-release opt-in rule (which a whole alternative applies).
    fn matches_ignoring_prerelease(&self, version: &Version) -> bool {
        match self.op {
            Op::Wildcard => self.matches_wildcard(version),
            Op::Exact => self.matches_exact(version),
            Op::Greater => self.matches_greater(version),
            Op::GreaterEq => self.matches_greater_eq(version),
            Op::Less => self.matches_less(version),
            Op::LessEq => self.matches_less_eq(version),
            Op::Tilde => self.matches_tilde(version),
            Op::Caret => self.matches_caret(version),
        }
    }

    /// Pre-release versions only match a comparator that explicitly names a pre-release on the same `major.minor.patch`.
    fn matches_prerelease_core(&self, version: &Version) -> bool {
        if self.pre.is_empty() {
            return false;
        }
        self.major == Some(version.major)
            && self.minor.unwrap_or(0) == version.minor
            && self.patch.unwrap_or(0) == version.patch
    }

    fn matches_wildcard(&self, v: &Version) -> bool {
        let Some(major) = self.major else {
            return true;
        };
        if v.major != major {
            return false;
        }
        if let Some(minor) = self.minor
            && v.minor != minor
        {
            return false;
        }
        true
    }

    fn matches_exact(&self, v: &Version) -> bool {
        let major = self.major.unwrap_or(0);
        if v.major != major {
            return false;
        }
        if let Some(minor) = self.minor {
            if v.minor != minor {
                return false;
            }
            if let Some(patch) = self.patch {
                return v.patch == patch && v.pre == self.pre;
            }
        }
        true
    }

    fn matches_greater(&self, v: &Version) -> bool {
        let major = self.major.unwrap_or(0);
        if v.major != major {
            return v.major > major;
        }
        match self.minor {
            None => false,
            Some(minor) => {
                if v.minor != minor {
                    return v.minor > minor;
                }
                match self.patch {
                    None => false,
                    Some(patch) => {
                        if v.patch != patch {
                            return v.patch > patch;
                        }
                        cmp_pre(&v.pre, &self.pre) == Ordering::Greater
                    }
                }
            }
        }
    }

    fn matches_greater_eq(&self, v: &Version) -> bool {
        let target = Version {
            major: self.major.unwrap_or(0),
            minor: self.minor.unwrap_or(0),
            patch: self.patch.unwrap_or(0),
            pre: self.pre.clone(),
            build: Vec::new(),
        };
        v >= &target
    }

    fn matches_less(&self, v: &Version) -> bool {
        let target = Version {
            major: self.major.unwrap_or(0),
            minor: self.minor.unwrap_or(0),
            patch: self.patch.unwrap_or(0),
            pre: self.pre.clone(),
            build: Vec::new(),
        };
        v < &target
    }

    fn matches_less_eq(&self, v: &Version) -> bool {
        let major = self.major.unwrap_or(0);
        if v.major != major {
            return v.major < major;
        }
        let Some(minor) = self.minor else {
            return true;
        };
        if v.minor != minor {
            return v.minor < minor;
        }
        let Some(patch) = self.patch else {
            return true;
        };
        if v.patch != patch {
            return v.patch < patch;
        }
        cmp_pre(&v.pre, &self.pre) != Ordering::Greater
    }

    fn matches_tilde(&self, v: &Version) -> bool {
        if !self.matches_greater_eq(v) {
            return false;
        }
        let major = self.major.unwrap_or(0);
        match self.minor {
            None => v.major == major,
            Some(minor) => v.major == major && v.minor == minor,
        }
    }

    fn matches_caret(&self, v: &Version) -> bool {
        if !self.matches_greater_eq(v) {
            return false;
        }
        let major = self.major.unwrap_or(0);
        if major > 0 {
            return v.major == major;
        }
        // major == 0
        if v.major != 0 {
            return false;
        }
        let Some(minor) = self.minor else {
            return true;
        };
        if minor > 0 {
            return v.minor == minor;
        }
        // major == 0, minor == 0
        if v.minor != 0 {
            return false;
        }
        match self.patch {
            None => true,
            Some(patch) => v.patch == patch,
        }
    }
}

impl fmt::Display for Comparator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.op {
            Op::Wildcard => match (self.major, self.minor) {
                (None, _) => f.write_str("*"),
                (Some(major), None) => write!(f, "{major}.*"),
                (Some(major), Some(minor)) => write!(f, "{major}.{minor}.*"),
            },
            op => {
                let prefix = match op {
                    Op::Exact => "=",
                    Op::Greater => ">",
                    Op::GreaterEq => ">=",
                    Op::Less => "<",
                    Op::LessEq => "<=",
                    Op::Tilde => "~",
                    Op::Caret => "^",
                    Op::Wildcard => unreachable!(),
                };
                write!(f, "{prefix}{}", self.major.unwrap_or(0))?;
                if let Some(minor) = self.minor {
                    write!(f, ".{minor}")?;
                    if let Some(patch) = self.patch {
                        write!(f, ".{patch}")?;
                    }
                }
                if !self.pre.is_empty() {
                    f.write_str("-")?;
                    for (i, id) in self.pre.iter().enumerate() {
                        if i > 0 {
                            f.write_str(".")?;
                        }
                        write!(f, "{id}")?;
                    }
                }
                Ok(())
            }
        }
    }
}

/// A SemVer version requirement: `||`-separated alternatives, each a comma-separated AND of comparators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionReq {
    pub alternatives: Vec<Vec<Comparator>>,
}

impl VersionReq {
    /// A requirement matching any release version (`*`).
    pub fn any() -> Self {
        Self {
            alternatives: vec![vec![Comparator {
                op: Op::Wildcard,
                major: None,
                minor: None,
                patch: None,
                pre: Vec::new(),
            }]],
        }
    }

    /// Parses a Cargo-compatible version requirement string.
    pub fn parse(input: &str) -> Result<Self, String> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err("version requirement cannot be empty".to_string());
        }
        let mut alternatives = Vec::new();
        for alternative in trimmed.split("||") {
            let alternative = alternative.trim();
            if alternative.is_empty() {
                return Err(format!("invalid version requirement `{trimmed}`: empty alternative"));
            }
            let mut comparators = Vec::new();
            for part in alternative.split(',') {
                let part = part.trim();
                if part.is_empty() {
                    return Err(format!("invalid version requirement `{trimmed}`: empty comparator"));
                }
                comparators.push(parse_comparator(part, trimmed)?);
            }
            alternatives.push(comparators);
        }
        Ok(Self { alternatives })
    }

    /// Whether `version` satisfies any alternative of this requirement.
    pub fn matches(&self, version: &Version) -> bool {
        self.alternatives.iter().any(|comparators| matches_all(comparators, version))
    }
}

/// Whether `version` satisfies every comparator of one alternative.
fn matches_all(comparators: &[Comparator], version: &Version) -> bool {
    if version.is_prerelease() {
        // Within the alternative, one comparator must explicitly opt into this pre-release's major.minor.patch,
        // and all comparators must otherwise match.
        let opted_in = comparators.iter().any(|c| c.matches_prerelease_core(version));
        if !opted_in {
            return false;
        }
        return comparators.iter().all(|c| c.matches_ignoring_prerelease(version));
    }
    comparators.iter().all(|c| c.matches(version))
}

impl fmt::Display for VersionReq {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, alternative) in self.alternatives.iter().enumerate() {
            if i > 0 {
                f.write_str(" || ")?;
            }
            for (j, comp) in alternative.iter().enumerate() {
                if j > 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{comp}")?;
            }
        }
        Ok(())
    }
}

fn parse_comparator(part: &str, full: &str) -> Result<Comparator, String> {
    if is_wildcard_token(part) {
        return Ok(Comparator { op: Op::Wildcard, major: None, minor: None, patch: None, pre: Vec::new() });
    }
    let (explicit_op, rest) = if let Some(r) = part.strip_prefix(">=") {
        (Some(Op::GreaterEq), r.trim())
    } else if let Some(r) = part.strip_prefix("<=") {
        (Some(Op::LessEq), r.trim())
    } else if let Some(r) = part.strip_prefix('>') {
        (Some(Op::Greater), r.trim())
    } else if let Some(r) = part.strip_prefix('<') {
        (Some(Op::Less), r.trim())
    } else if let Some(r) = part.strip_prefix('=') {
        (Some(Op::Exact), r.trim())
    } else if let Some(r) = part.strip_prefix('~') {
        (Some(Op::Tilde), r.trim())
    } else if let Some(r) = part.strip_prefix('^') {
        (Some(Op::Caret), r.trim())
    } else {
        (None, part)
    };
    if rest.is_empty() {
        return Err(format!("invalid version requirement `{full}`: missing version after operator"));
    }
    // Strip optional build metadata (+...), which is ignored in requirements.
    let rest = match rest.split_once('+') {
        Some((left, build)) => {
            parse_build(build)?;
            left
        }
        None => rest,
    };
    let (core, pre) = match rest.split_once('-') {
        Some((left, pre_str)) => (left, parse_prerelease(pre_str)?),
        None => (rest, Vec::new()),
    };
    let segs: Vec<&str> = core.split('.').collect();
    if segs.is_empty() || segs.len() > 3 {
        return Err(format!("invalid version requirement `{full}`: invalid version `{core}`"));
    }
    if segs.iter().any(|s| is_wildcard_token(s)) {
        if explicit_op.is_some() {
            return Err(format!("invalid version requirement `{full}`: wildcard cannot be combined with an operator"));
        }
        if !pre.is_empty() {
            return Err(format!("invalid version requirement `{full}`: wildcard cannot have a pre-release tag"));
        }
        return match segs.as_slice() {
            [a, b] if is_wildcard_token(b) => Ok(Comparator {
                op: Op::Wildcard,
                major: Some(parse_numeric_id(a, "major")?),
                minor: None,
                patch: None,
                pre: Vec::new(),
            }),
            [a, b, c] if is_wildcard_token(c) => Ok(Comparator {
                op: Op::Wildcard,
                major: Some(parse_numeric_id(a, "major")?),
                minor: Some(parse_numeric_id(b, "minor")?),
                patch: None,
                pre: Vec::new(),
            }),
            _ => Err(format!("invalid version requirement `{full}`: malformed wildcard `{part}`")),
        };
    }
    let major = parse_numeric_id(segs[0], "major")?;
    let minor = if segs.len() >= 2 { Some(parse_numeric_id(segs[1], "minor")?) } else { None };
    let patch = if segs.len() == 3 { Some(parse_numeric_id(segs[2], "patch")?) } else { None };
    if !pre.is_empty() && patch.is_none() {
        return Err(format!("invalid version requirement `{full}`: pre-release tag requires `major.minor.patch`"));
    }
    Ok(Comparator { op: explicit_op.unwrap_or(Op::Caret), major: Some(major), minor, patch, pre })
}

fn is_wildcard_token(s: &str) -> bool {
    matches!(s, "*" | "x" | "X")
}

fn parse_numeric_id(s: &str, label: &str) -> Result<u64, String> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("invalid {label} version number `{s}`"));
    }
    if s.len() > 1 && s.starts_with('0') {
        return Err(format!("invalid {label} version number `{s}`: leading zeros are not allowed"));
    }
    s.parse::<u64>().map_err(|_| format!("invalid {label} version number `{s}`: out of range"))
}

fn parse_prerelease(s: &str) -> Result<Vec<PrereleaseId>, String> {
    if s.is_empty() {
        return Err("pre-release tag cannot be empty".to_string());
    }
    let mut ids = Vec::new();
    for seg in s.split('.') {
        if seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(format!("invalid pre-release identifier `{seg}`"));
        }
        if seg.bytes().all(|b| b.is_ascii_digit()) {
            if seg.len() > 1 && seg.starts_with('0') {
                return Err(format!("invalid numeric pre-release identifier `{seg}`: leading zeros are not allowed"));
            }
            let n = seg.parse::<u64>().map_err(|_| format!("pre-release number `{seg}` out of range"))?;
            ids.push(PrereleaseId::Numeric(n));
        } else {
            ids.push(PrereleaseId::AlphaNumeric(seg.to_string()));
        }
    }
    Ok(ids)
}

fn parse_build(s: &str) -> Result<Vec<String>, String> {
    if s.is_empty() {
        return Err("build metadata cannot be empty".to_string());
    }
    let mut ids = Vec::new();
    for seg in s.split('.') {
        if seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(format!("invalid build metadata identifier `{seg}`"));
        }
        ids.push(seg.to_string());
    }
    Ok(ids)
}

fn cmp_pre(a: &[PrereleaseId], b: &[PrereleaseId]) -> Ordering {
    match (a.is_empty(), b.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => a.cmp(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_orders_semver_versions() {
        let v1 = Version::parse("1.0.0-alpha").unwrap();
        let v2 = Version::parse("1.0.0-alpha.1").unwrap();
        let v3 = Version::parse("1.0.0-alpha.beta").unwrap();
        let v4 = Version::parse("1.0.0-beta").unwrap();
        let v5 = Version::parse("1.0.0-beta.2").unwrap();
        let v6 = Version::parse("1.0.0-beta.11").unwrap();
        let v7 = Version::parse("1.0.0-rc.1").unwrap();
        let v8 = Version::parse("1.0.0").unwrap();
        let v9 = Version::parse("1.0.0+build.123").unwrap();
        let ordered = [&v1, &v2, &v3, &v4, &v5, &v6, &v7, &v8];
        for pair in ordered.windows(2) {
            assert!(pair[0] < pair[1], "{} should be < {}", pair[0], pair[1]);
        }
        assert_eq!(v8, v9);
        assert_eq!(v9.to_string(), "1.0.0+build.123");
    }

    #[test]
    fn rejects_invalid_versions() {
        for bad in ["", "1", "1.2", "01.2.3", "1.2.3.4", "1.2.3-", "1.2.3+", "1.2.3-01", "1.2.3-a..b"] {
            assert!(Version::parse(bad).is_err(), "`{bad}` should fail");
        }
    }

    #[test]
    fn caret_requirements_match_cargo_rules() {
        let req = VersionReq::parse("^1.2.3").unwrap();
        assert!(req.matches(&Version::parse("1.2.3").unwrap()));
        assert!(req.matches(&Version::parse("1.9.9").unwrap()));
        assert!(!req.matches(&Version::parse("1.2.2").unwrap()));
        assert!(!req.matches(&Version::parse("2.0.0").unwrap()));

        // Bare version is caret.
        let bare = VersionReq::parse("0.2.3").unwrap();
        assert!(bare.matches(&Version::parse("0.2.3").unwrap()));
        assert!(bare.matches(&Version::parse("0.2.9").unwrap()));
        assert!(!bare.matches(&Version::parse("0.3.0").unwrap()));

        let zero_zero = VersionReq::parse("^0.0.3").unwrap();
        assert!(zero_zero.matches(&Version::parse("0.0.3").unwrap()));
        assert!(!zero_zero.matches(&Version::parse("0.0.4").unwrap()));

        let partial = VersionReq::parse("^0.0").unwrap();
        assert!(partial.matches(&Version::parse("0.0.9").unwrap()));
        assert!(!partial.matches(&Version::parse("0.1.0").unwrap()));
    }

    #[test]
    fn tilde_exact_wildcard_and_compound_requirements() {
        let tilde = VersionReq::parse("~1.2.3").unwrap();
        assert!(tilde.matches(&Version::parse("1.2.3").unwrap()));
        assert!(tilde.matches(&Version::parse("1.2.9").unwrap()));
        assert!(!tilde.matches(&Version::parse("1.3.0").unwrap()));

        let exact = VersionReq::parse("=1.2.3").unwrap();
        assert!(exact.matches(&Version::parse("1.2.3").unwrap()));
        assert!(!exact.matches(&Version::parse("1.2.4").unwrap()));

        let wild = VersionReq::parse("1.2.*").unwrap();
        assert!(wild.matches(&Version::parse("1.2.0").unwrap()));
        assert!(wild.matches(&Version::parse("1.2.99").unwrap()));
        assert!(!wild.matches(&Version::parse("1.3.0").unwrap()));

        let compound = VersionReq::parse(">=1.2.0, <1.5.0").unwrap();
        assert!(compound.matches(&Version::parse("1.2.0").unwrap()));
        assert!(compound.matches(&Version::parse("1.4.9").unwrap()));
        assert!(!compound.matches(&Version::parse("1.5.0").unwrap()));
        assert!(!compound.matches(&Version::parse("1.1.9").unwrap()));
    }

    #[test]
    fn prerelease_matching_requires_explicit_opt_in() {
        let req = VersionReq::parse("^1.2.3").unwrap();
        assert!(!req.matches(&Version::parse("1.2.3-alpha.1").unwrap()));
        assert!(!req.matches(&Version::parse("1.3.0-alpha.1").unwrap()));

        let pre_req = VersionReq::parse(">=1.2.3-alpha.1, <2.0.0").unwrap();
        assert!(pre_req.matches(&Version::parse("1.2.3-alpha.2").unwrap()));
        assert!(pre_req.matches(&Version::parse("1.2.3").unwrap()));
        assert!(!pre_req.matches(&Version::parse("1.2.4-alpha.1").unwrap()));
    }

    #[test]
    fn or_requirements_match_any_alternative() {
        let req = VersionReq::parse("^1.2.3 || ~2.0.1").unwrap();
        assert!(req.matches(&Version::parse("1.9.0").unwrap()));
        assert!(req.matches(&Version::parse("2.0.9").unwrap()));
        assert!(!req.matches(&Version::parse("2.1.0").unwrap()));
        assert_eq!(req.to_string(), "^1.2.3 || ~2.0.1");

        // A comma group stays AND inside its alternative.
        let mixed = VersionReq::parse(">=1.2.0, <2.0.0 || =3.0.0").unwrap();
        assert!(mixed.matches(&Version::parse("1.5.0").unwrap()));
        assert!(mixed.matches(&Version::parse("3.0.0").unwrap()));
        assert!(!mixed.matches(&Version::parse("2.5.0").unwrap()));
        assert!(!mixed.matches(&Version::parse("3.0.1").unwrap()));

        // The pre-release opt-in is per alternative.
        let pre = VersionReq::parse(">=1.2.3-alpha.1, <2.0.0 || =3.0.0").unwrap();
        assert!(pre.matches(&Version::parse("1.2.3-alpha.2").unwrap()));
        assert!(!pre.matches(&Version::parse("1.2.4-alpha.1").unwrap()));
    }

    #[test]
    fn rejects_malformed_requirements() {
        for bad in [
            "",
            ">=",
            "^1.2.*",
            "1.2.3, ",
            "1.2-alpha",
            "1.*.3",
            "==1.0.0",
            "1.2.3 ||",
            "|| 1.2.3",
            "1.2.3 || || 2.0.0",
            "1.2.3,,2.0.0",
        ] {
            assert!(VersionReq::parse(bad).is_err(), "`{bad}` should fail");
        }
    }

    fn fixture_rows(name: &str) -> Vec<(usize, Vec<String>)> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/semver").join(name);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        text.lines()
            .enumerate()
            .filter_map(|(i, line)| {
                let cols: Vec<String> = line.split('\t').map(str::to_string).collect();
                if cols[0].trim().is_empty() || cols[0].starts_with('#') { None } else { Some((i + 1, cols)) }
            })
            .collect()
    }

    /// The fixture files under `tests/semver` are shared with the `semver` official package and the driver check, so
    /// the build tool's resolver and the package keep one meaning (PKG38, issue #575).
    #[test]
    fn the_shared_fixtures_agree_with_the_carrot_package() {
        let versions = fixture_rows("versions.tsv");
        assert!(versions.len() >= 20, "versions.tsv has {} rows", versions.len());
        for (line, cols) in &versions {
            let v = Version::parse(&cols[0]).unwrap_or_else(|e| panic!("versions.tsv:{line}: {e}"));
            assert_eq!(v.to_string(), cols[1], "versions.tsv:{line}");
            assert_eq!(v.major, cols[2].parse::<u64>().unwrap(), "versions.tsv:{line}");
            assert_eq!(v.minor, cols[3].parse::<u64>().unwrap(), "versions.tsv:{line}");
            assert_eq!(v.patch, cols[4].parse::<u64>().unwrap(), "versions.tsv:{line}");
            assert_eq!(v.is_prerelease(), cols[5] == "1", "versions.tsv:{line}");
        }

        let order = fixture_rows("order.tsv");
        assert!(order.len() >= 20, "order.tsv has {} rows", order.len());
        for (line, cols) in &order {
            let left = Version::parse(&cols[0]).unwrap();
            let right = Version::parse(&cols[2]).unwrap();
            let ok = match cols[1].as_str() {
                "<" => left < right && left != right && !(right < left),
                "=" => left == right && !(left < right) && !(right < left),
                ">" => right < left && left != right && !(left < right),
                other => panic!("order.tsv:{line}: unknown operator `{other}`"),
            };
            assert!(ok, "order.tsv:{line}: {} {} {}", cols[0], cols[1], cols[2]);
        }

        let requirements = fixture_rows("requirements.tsv");
        assert!(requirements.len() >= 40, "requirements.tsv has {} rows", requirements.len());
        for (line, cols) in &requirements {
            let req = VersionReq::parse(&cols[0]).unwrap_or_else(|e| panic!("requirements.tsv:{line}: {e}"));
            let v = Version::parse(&cols[1]).unwrap_or_else(|e| panic!("requirements.tsv:{line}: {e}"));
            assert_eq!(req.matches(&v), cols[2] == "1", "requirements.tsv:{line}: `{}` with `{}`", cols[0], cols[1]);
        }

        let invalid = fixture_rows("invalid.tsv");
        assert!(invalid.len() >= 20, "invalid.tsv has {} rows", invalid.len());
        for (line, cols) in &invalid {
            let parsed = match cols[0].as_str() {
                "version" => Version::parse(&cols[1]).is_ok(),
                "requirement" => VersionReq::parse(&cols[1]).is_ok(),
                other => panic!("invalid.tsv:{line}: unknown kind `{other}`"),
            };
            assert!(!parsed, "invalid.tsv:{line}: `{}` should not parse", cols[1]);
        }
    }
}
