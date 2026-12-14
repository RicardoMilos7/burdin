# The `url` package: WHATWG URLs

This file is the behavior of the `url` official package (issue #547). It is an ordinary Carrot package in
`packages/url`, reached with `use url` and no manifest entry (`packages.md`, PKG15). It implements the URL
Standard's parser, serializer, hosts, and `application/x-www-form-urlencoded` format in pure Carrot (the
Standard permits non-browser implementations to provide only the basic URL parser). Its percent-encoding
builds on `std`'s encodings (issue #543) and its text handling on the Unicode helpers (issue #193), through
`std`'s case mapping, `char` classification, and lossy UTF-8 decoding.

```
fn parse(text: str): Result<Url, UrlError>                       // Url.parse
fn parse_with_base(text: str, base: &Url): Result<Url, UrlError>
fn can_parse(text: str): bool
fn domain_to_ascii(domain: str): Result<String, UrlError>
fn domain_to_unicode(domain: str): String
fn punycode_encode(text: str): Result<String, UrlError>
fn punycode_decode(text: str): Result<String, UrlError>
fn parse_form(text: str): List<(String, String)>
fn serialize_form(pairs: &List<(String, String)>): String

struct Url {
    fn parse(text: str): Result<Url, UrlError>; fn parse_with_base(text: str, base: &Url): Result<Url, UrlError>
    fn can_parse(text: str): bool; fn join(&self, reference: str): Result<Url, UrlError>
    fn set_href(&mut self, text: str): Result<(), UrlError>
    fn scheme(&self): str; fn protocol(&self): String; fn set_scheme(&mut self, value: str): bool
    fn username(&self): str; fn password(&self): str; fn includes_credentials(&self): bool
    fn set_username(&mut self, value: str): bool; fn set_password(&mut self, value: str): bool
    fn hostname(&self): String; fn host(&self): String
    fn set_host(&mut self, value: str): bool; fn set_hostname(&mut self, value: str): bool
    fn port(&self): Option<u16>; fn port_text(&self): String; fn set_port(&mut self, value: str): bool
    fn effective_port(&self): Option<u16>; fn default_port(&self): Option<u16>; fn is_special(&self): bool
    fn pathname(&self): String; fn path_segments(&self): Option<List<String>>
    fn set_pathname(&mut self, value: str): bool; fn set_path_segments(&mut self, segments: List<String>): bool
    fn is_opaque_path(&self): bool
    fn query(&self): Option<String>; fn search(&self): String; fn set_search(&mut self, value: str): bool
    fn fragment(&self): Option<String>; fn hash(&self): String; fn set_hash(&mut self, value: str): bool
    fn href(&self): String; fn href_without_fragment(&self): String; fn origin(&self): String
    fn same_origin(&self, other: &Url): bool
    fn query_pairs(&self): List<(String, String)>
    fn get_query(&self, name: str): Option<String>; fn get_all_query(&self, name: str): List<String>
    fn has_query(&self, name: str): bool; fn set_query(&mut self, name: str, value: str)
    fn append_query(&mut self, name: str, value: str); fn delete_query(&mut self, name: str): bool
    fn delete_query_value(&mut self, name: str, value: str): bool; fn sort_query(&mut self)
    fn search_params(&self): SearchParams; fn set_search_params(&mut self, params: &SearchParams)
}

struct SearchParams {
    fn new(): SearchParams; fn parse(text: str): SearchParams; fn from_pairs(pairs: List<(String, String)>): SearchParams
    fn pairs(&self): List<(String, String)>; fn size(&self): usize; fn is_empty(&self): bool
    fn get(&self, name: str): Option<String>; fn get_all(&self, name: str): List<String>
    fn has(&self, name: str): bool; fn has_value(&self, name: str, value: str): bool
    fn append(&mut self, name: str, value: str); fn set(&mut self, name: str, value: str)
    fn delete(&mut self, name: str): bool; fn delete_value(&mut self, name: str, value: str): bool
    fn sort(&mut self); fn to_string(&self): String
}

error enum UrlError {
    InvalidUrl(String); InvalidHost(String); InvalidPort(String); RelativeWithoutBase
}
```

## Decisions

- **URL1. The parser is the Standard's state machine.** `Url.parse` and `Url.parse_with_base` run the basic
  URL parser of URL Standard 4.4 over the input's code points: preprocessing trims leading and trailing C0
  controls and spaces (for a fresh parse) and removes every tab and newline, then the states (scheme, no
  scheme, relative, authority, host, port, the `file` states, path start, path, opaque path, query,
  fragment) run as written, including the Windows drive-letter rules and the special-scheme backslash
  rules. Validation errors are not failures: they are what the conforming input rules describe, and the
  parser records none of them. The parser never panics and never loops: its step count is bounded and a
  bound passed is `InvalidUrl`.
- **URL2. The record.** A `Url` keeps the fields the serializer needs: scheme, username, password, host
  (a domain, an IPv4 `u32`, an IPv6 list of eight pieces, an opaque host, the empty host, or null), port
  (`None` for the scheme's default), path (a segment list, or one opaque string), query, and fragment.
  `Url` is `Clone` and `Eq`; equality is field equality, which agrees with comparing serializations for
  parsed URLs. The fields are private; the accessors below are the API.
- **URL3. Accessors mirror the WebIDL ones.** `href`/`protocol`/`username`/`password`/`host`/`hostname`/
  `port`/`pathname`/`search`/`hash` and `origin` return what the corresponding attributes return in a
  browser (`port_text` is the `port` attribute; `port` returns the numeric port). `query()` and
  `fragment()` additionally expose the null-or-string components `search`/`hash` collapse. `origin()`
  serializes the tuple origin for `ftp`, `http`, `https`, `ws`, and `wss`, delegates through `blob:` by
  parsing the opaque path, and is `"null"` (an opaque origin) for `file:` and every other scheme;
  `same_origin` is false whenever either origin is opaque, as two opaque origins are never the same.
- **URL4. Setters report whether they applied.** The setters take the value forms the WebIDL setters take
  (a trailing colon is felt for the scheme, one leading `?` or `#` is removed) and run the parser with the
  matching state override on a copy, so a failed parse leaves the URL untouched. They return `bool`,
  true when the value was applied. The Standard's silent refusals are `false` here: the scheme swap
  between special and non-special schemes (and `file` over credentials, a port, or an empty file host);
  username, password, and port on a URL that cannot have them (null host, empty host, or `file`); host
  and pathname on an opaque-path URL. `set_href` is the exception: it returns the parse `Result`.
- **URL5. Relative resolution** is parsing with a base: an absolute URL replaces the base, `//host` keeps
  the scheme, `/path` keeps the origin, `?query` keeps the path, `#fragment` keeps everything, and a
  relative path replaces the base's last segment with dot segments (`.`/`%2e`, `..` and its percent forms)
  resolved on the way. Against an opaque-path base only a `#fragment` reference resolves. `Url.join` is
  `parse_with_base`.
- **URL6. Hosts.** A special scheme's host is percent-decoded (leniently), UTF-8-decoded without BOM, run
  through domain-to-ASCII (URL8), and read as IPv4 when it ends in a number (the ends-in-a-number checker
  and the IPv4 parser, with octal and hex parts and one-to-four-part forms). Bracketed hosts are IPv6,
  parsed and serialized by the Standard's algorithms (the serializer compresses the first longest run of
  two or more zero pieces). A non-special scheme's host is opaque: forbidden host code points fail, the
  rest is percent-encoded with the C0 control set. The `file` host state maps `localhost` to the empty
  host.
- **URL7. Errors** are `UrlError`: `InvalidUrl` for a missing or bad scheme, a special URL with no host, or
  a relative reference against an opaque path; `RelativeWithoutBase` when a relative reference is parsed
  with no base; `InvalidHost` for host failures (IPv4/IPv6 syntax, forbidden domain code points, IDNA
  rejection); `InvalidPort` for a port that is not a number from 0 to 65535.
- **URL8. IDNA and normalization.** Domain-to-ASCII is UTS #46 processing in the profile the Standard
  names: non-transitional, STD3 rules off, hyphens unchecked, DNS length unverified, bidi and joiners
  checked, invalid punycode rejected. An all-ASCII domain returns lowercased (the Standard's compatibility
  rule, so `xn--8i7caa` stays as written), subject to the forbidden-domain check. Otherwise each code
  point goes through the Unicode 15.1 IdnaMappingTable (binary tables in `packages/url/src/tables/`, in the
  `charset` package's style: sequential mapping ranges, whole-range mappings with a code-point blob, and
  the merged disallowed ranges), the result is NFC-normalized, and each non-ASCII label is punycode-encoded
  (RFC 3492) behind `xn--`. Normalization composes Hangul syllables algorithmically and starter+mark pairs
  from the canonical two-code-point compositions (Unicode 17); it does not reorder a sequence of several
  combining marks into canonical order first. The bidi check rejects a label mixing right-to-left-range
  letters with left-to-right letters, and the joiner check applies the ZWJ-after-virama rule and an
  approximation of the ZWNJ rule to labels whose neighbors are in the right-to-left ranges; neither is the
  full RFC 5893/5892 context machinery. A label starting with a combining mark (Mn, Me, or Mc) fails.
  Empty labels (a leading dot, `..`, a trailing dot) are kept, as browsers keep them when length is not
  verified. Domain-to-Unicode decodes `xn--` labels and returns the domain unchanged when a label does not
  round-trip.
- **URL9. Forms.** `parse_form` and `serialize_form` are URL Standard section 5 over UTF-8 bytes: split on
  `&`, skip empty fields, split on the first `=`, `+` becomes a space before percent-decoding, bad `%`
  escapes stay literal when parsing, and the decoded bytes are UTF-8-decoded without BOM. Serializing uses
  the form percent-encode set with space as `+` (`std`'s `form_encode`). `SearchParams` is the ordered pair
  list with the `URLSearchParams` operations; on a `Url`, `query_pairs` reads through the form parser and
  the `*_query` methods rewrite `query` from the serialized pairs (an empty list makes the query null),
  which is the live-linkage the browser object has, without a back-reference a Carrot value cannot hold.
  `search_params` returns a snapshot; `set_search_params` writes it back.
- **URL10. Percent-encode sets** are the Standard's, minus `%`: the parser's sets (fragment, query,
  special-query, path, userinfo, C0 control) never encode `%`, so existing escapes survive a parse
  (`std`'s sets all hold `%`, so the parser removes it). The form serializer's set does encode `%`, as
  `std`'s does. Path segment *setting* encodes with the component set, so a `/` inside a segment becomes
  `%2F`.

## Verification

`carrot_test_driver check_url` (issue #547) runs the package's unit and doc tests in debug and release,
builds a program with `use url`, and runs it over `tests/url/urltestdata.json` — the Web Platform Tests
`urltestdata.json` (987 cases at the time of writing), checking each case's `href`, `origin`, `protocol`,
`username`, `password`, `host`, `hostname`, `port`, `pathname`, `search`, and `hash` where the case gives
them, and that every `failure` case fails. All 987 cases pass. Refreshing the fixture is copying a newer
WPT `urltestdata.json` over it; the check counts the cases so a truncated fixture fails.
