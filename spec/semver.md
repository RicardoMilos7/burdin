# Semantic versions (`semver`)

The official `semver` package parses, compares, and formats SemVer 2.0.0 versions and matches Cargo-compatible
version requirements (issue #575). It is the Carrot-language counterpart of the build tool's resolver
(`crates/carrot_query/src/semver.rs`, `spec/packages.md` PKG38): the two implement one grammar and one set of matching
rules, and the fixtures in `tests/semver` are checked against both.

Load it with `use semver` (no `[dependencies]` entry):

```carrot
use semver.{Version, VersionReq}

fn main() {
    let version = Version.parse("1.4.2-beta.1+build.7").unwrap()
    assert(version < Version.parse("1.4.2").unwrap())

    let req = VersionReq.parse("^1.2.3 || ~2.4").unwrap()
    assert(req.matches(&Version.parse("1.9.0").unwrap()))
    assert(req.matches(&Version.parse("2.4.7").unwrap()))
}
```

## SV1. The types

```
enum PrereleaseId : Clone, Eq, Debug {
    Numeric(u64),
    AlphaNumeric(String),
}

struct Version : Clone {
    major: u64,
    minor: u64,
    patch: u64,
    pre: List<PrereleaseId>,
    build: List<String>,
}

enum Op : Copy, Clone, Eq, Debug { Exact, Greater, GreaterEq, Less, LessEq, Tilde, Caret, Wildcard }

struct Comparator : Clone, Eq {
    op: Op,
    major: Option<u64>,
    minor: Option<u64>,
    patch: Option<u64>,
    pre: List<PrereleaseId>,
}

struct VersionReq : Clone, Eq {
    alternatives: List<List<Comparator>>,
}
```

`Version` has `Version.new(major, minor, patch)`, `Version.parse(text): Result<Version, SemverError>`, and
`is_prerelease(&self): bool`. `VersionReq` has `VersionReq.any()` (`*`), `VersionReq.parse(text):
Result<VersionReq, SemverError>`, and `matches(&self, version: &Version): bool`. `Comparator.matches(&self, version:
&Version)` applies the pre-release rule of SV7 to a single comparator.

`Version` implements `Eq`, `Ord`, `Display`, and `Debug`; `VersionReq` and `Comparator` implement `Display`. Fields are
public, so a caller can read `version.major` or walk `req.alternatives` without a getter.

## SV2. Parsing a version

`Version.parse` trims surrounding whitespace and accepts exactly `major.minor.patch[-pre][+build]` (SemVer 2.0.0
section 9):

- The three numeric components are required and are decimal digits only. A leading zero is rejected unless the number
  is `0`, and a value above `u64.max_value()` is rejected with an out-of-range reason.
- The pre-release tag is one or more dot-separated identifiers of ASCII letters, digits, or `-`. An all-digit
  identifier is a `PrereleaseId.Numeric` and may not have a leading zero; any other identifier is
  `PrereleaseId.AlphaNumeric`. An empty identifier or an empty tag is rejected.
- The build metadata after `+` is one or more dot-separated identifiers of ASCII letters, digits, or `-`. Leading
  zeros are allowed and the identifiers stay `String`s.
- An empty string, a missing component, a fourth component, `v`-prefixes, and a space inside are rejected.

A failure is `SemverError.InvalidVersion { input, reason }`, where `input` is the trimmed text and `reason` is the
specific fault (SV9).

## SV3. Precedence

`a < b` and `a == b` follow SemVer 2.0.0 sections 10 and 11:

1. Compare `major`, then `minor`, then `patch` numerically.
2. A version without a pre-release tag sorts after every version that has one on the same `major.minor.patch`.
3. Two pre-release tags compare identifier by identifier: a numeric identifier sorts before an alphanumeric one, two
   numeric identifiers compare numerically, two alphanumeric identifiers compare byte by byte.
4. If all shared identifiers are equal, the shorter list sorts first (`1.0.0-alpha < 1.0.0-alpha.1`).
5. Build metadata is ignored by both equality and ordering (`1.0.0+build.1 == 1.0.0`).

## SV4. Formatting

`Display` writes `major.minor.patch`, then `-` and the dot-joined pre-release identifiers, then `+` and the dot-joined
build identifiers, exactly as parsed. `Debug` writes the same text. `Display` on a `Comparator` writes its operator
(`=`, `>`, `>=`, `<`, `<=`, `~`, `^`, or the wildcard form) and the version parts it names; `Display` on a
`VersionReq` joins comparators with `", "` and alternatives with `" || "`.

## SV5. Requirement grammar

`VersionReq.parse` trims the text and reads `alternative ("||" alternative)*`, where each alternative is
`comparator ("," comparator)*`:

| Form | Example | Meaning |
| --- | --- | --- |
| caret, or bare | `^1.2.3`, `1.2.3`, `^1.2`, `^1`, `^0.0.3` | from the named version to the next incompatible one |
| tilde | `~1.2.3`, `~1.2`, `~1` | from the named version to the next minor (or major) release |
| wildcard | `*`, `1.*`, `1.2.*`, `1.x`, `1.X` | any version with the named prefix |
| exact | `=1.2.3`, `=1.2`, `=1` | exactly the named version (or prefix, for a partial one) |
| comparison | `>1.2.3`, `>=1.2`, `<2.0.0`, `<=1.2` | the operator against the named version, missing parts read as zero |

Whitespace is allowed around operators and separators, so `>= 1.2.0 , < 2.0.0` is one alternative of two comparators. An optional `+build` after a comparator is validated and ignored. Wildcards may not
be combined with an operator or a pre-release tag, and a pre-release tag requires all three numeric components.
An empty requirement, an empty alternative (`1.2.3 ||`), an empty comparator (`1.2.0, , <2`), an unknown or doubled
operator (`==1.0.0`), a leading zero, and more than three components are rejected.

A failure is `SemverError.InvalidRequirement { input, reason }`.

## SV6. Matching comparators

A release version matches a comparator when the operator test holds:

- **Caret.** At least the named version. With `major > 0`, the major must stay; with `major == 0` and `minor > 0`,
  the minor must stay; with `0.0`, the patch must stay. So `^1.2.3` accepts `1.9.9` but not `2.0.0`, `^0.2.3`
  accepts `0.2.9` but not `0.3.0`, and `^0.0.3` accepts only `0.0.3`.
- **Tilde.** At least the named version, and the major stays; when the comparator names a minor, that minor stays too.
- **Wildcard.** Any version with the named major (and minor).
- **Exact.** The named components are equal; a partial exact form (`=1.2`) accepts any patch under that prefix.
- **Comparison.** `>=` and `<` compare against a version built from the named parts (missing parts are `0`);
  `>` and `<=` compare part by part, where a missing named part means the comparison cannot hold.

## SV7. Pre-releases

A pre-release version matches a requirement only when, within the alternative it satisfies, at least one comparator
explicitly names a pre-release tag on the same `major.minor.patch`. The remaining comparators of that alternative then
apply ignoring the pre-release rule.

So `>=1.2.0` does not match `1.5.0-beta.1`, while `>=1.2.3-alpha.1, <2.0.0` matches `1.2.3-alpha.2` and `1.2.3` but not
`1.2.4-alpha.1`. `^1.2.3-alpha` matches `1.2.3-beta` but not `1.2.4-beta`. A release version is never subject to this
rule.

## SV8. Alternatives

A version matches a `VersionReq` when it satisfies every comparator of at least one `||` alternative. The alternatives
are independent: `>=1.2.0, <2.0.0 || =3.0.0` accepts `1.5.0` and `3.0.0` but neither `2.5.0` nor `3.0.1`. The
pre-release opt-in of SV7 is evaluated per alternative, so `^1.2.3 || >=2.0.0-rc.1` accepts `2.0.0-rc.2` even though
the first alternative names no pre-release.

## SV9. Errors

```
error enum SemverError : Clone, Eq, Debug {
    InvalidVersion { input: String, reason: String } "invalid version `{input}`: {reason}",
    InvalidRequirement { input: String, reason: String } "invalid version requirement `{input}`: {reason}",
}
```

Both variants carry the trimmed input and a specific reason such as `expected \`major.minor.patch\``, `leading zeros
are not allowed`, `empty alternative`, or `missing a version after the operator`. Printing the error prints the whole
message.

## Verification

- Unit tests and doc tests live in `packages/semver/src/tests.ct` and the package's `///` examples.
- The fixtures in `tests/semver` are shared with the build tool's resolver: `versions.tsv` (input, display, parts),
  `order.tsv` (precedence), `requirements.tsv` (requirement, version, expected match), and `invalid.tsv` (inputs that
  must not parse).
- `target/carrot_test_driver check_semver` runs the package's unit tests in debug and release, builds a fixture
  program with `use semver`, checks the `carrot.lock` official pin, and runs every fixture row. It runs on Linux,
  macOS, and Windows.
- `cargo test -p carrot_query --lib semver` checks the same fixtures against the build tool's resolver
  (`the_shared_fixtures_agree_with_the_carrot_package`).
