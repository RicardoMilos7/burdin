# `semver`

Official Carrot package for Semantic Versioning 2.0.0 and Cargo-compatible version requirements (issue #575;
`spec/semver.md`). It is the Carrot-language counterpart of the build tool's resolver, so a version or requirement
means the same thing in a package manifest and in a program.

Load it with `use semver` (no `[dependencies]` entry needed):

```carrot
use semver.{Version, VersionReq}

fn main() {
    let version = Version.parse("1.4.2-beta.1+build.7").unwrap()
    assert(version < Version.parse("1.4.2").unwrap())
    assert_eq(format!("{}", version).as_str(), "1.4.2-beta.1+build.7")

    let req = VersionReq.parse("^1.2.3 || ~2.4").unwrap()
    assert(req.matches(&Version.parse("1.9.0").unwrap()))
    assert(req.matches(&Version.parse("2.4.7").unwrap()))
    assert(!req.matches(&Version.parse("2.5.0").unwrap()))
}
```

## Versions

- `Version.parse(text): Result<Version, SemverError>` reads `major.minor.patch[-pre][+build]`.
- `Version.new(major, minor, patch)` builds a release version.
- `is_prerelease()`, `major`, `minor`, `patch`, `pre`, and `build` expose the parts.
- `Eq` and `Ord` follow SemVer 2.0.0 sections 10-11: build metadata is ignored by precedence.
- `Display` and `Debug` print the version, build metadata included.

## Requirements

- `VersionReq.parse(text): Result<VersionReq, SemverError>` reads `||`-separated alternatives, each a comma-separated
  list of comparators.
- Caret (`^1.2.3`, or bare `1.2.3`), tilde (`~1.2.3`), wildcard (`*`, `1.*`, `1.2.*`), exact (`=1.2.3`), and
  comparison (`>`, `>=`, `<`, `<=`) comparators, with whitespace allowed around operators and separators.
- `VersionReq.any()` is `*`, and `matches(&version)` applies the whole requirement.
- A pre-release version matches only when, within the alternative it satisfies, a comparator names a pre-release tag on
  the same `major.minor.patch`.
- `VersionReq` and `Comparator` implement `Display`, so a requirement round-trips to its normalized text.
