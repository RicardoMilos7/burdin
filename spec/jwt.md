# JWT and JOSE (`jwt`)

The `jwt` official package implements JSON Web Signature (RFC 7515), JSON Web Encryption (RFC 7516), JSON Web Key and
JWK Set (RFC 7517), JSON Web Algorithms (RFC 7518), JSON Web Token (RFC 7519), and JWK Thumbprint (RFC 7638) in pure
Carrot on top of `crypto`, `x509`, and `json` (issue #558).

## Rules

- **JWT1 (JWS algorithms):** Supports `HS256`, `HS384`, `HS512`, `RS256`, `PS256`, `ES256`, `ES384`, and `EdDSA`
  (Ed25519) in compact, flattened JSON, and general JSON serializations.
- **JWT2 (Security defaults):** `alg: "none"` (case-insensitive) is rejected with `JwtError.AlgorithmMismatch`.
  Verification requires a non-empty `allowed_algs` list and rejects any key whose type or curve does not match the
  token's `alg` (preventing HMAC/asymmetric and cross-curve algorithm confusion). When verifying through a `JwkSet`, if
  the matched JWK carries an `alg` field, it must match the token header's `alg`.
- **JWT3 (Claims validation):** `decode<T: Deserialize>` and `validate_registered_claims` validate `exp`, `nbf`, `iat`
  with configurable `leeway` (in seconds), `iss`, `aud` (matching either a JSON string or an array of strings), and
  `sub`. Custom claims serialize and deserialize through Carrot's `Serialize`/`Deserialize` framework.
- **JWT4 (JWK & JWKS):** `Jwk` supports `oct`, `RSA`, `EC` (`P-256`, `P-384`), and `OKP` (`Ed25519`), `to_public()`
  strips private parameters, and `thumbprint_sha256()` computes the RFC 7638 SHA-256 thumbprint. `JwksCache` caches
  remote JWK sets using `Cache-Control: max-age` or a default TTL, refreshes on expiry or `kid` miss, and accepts any
  `JwksFetcher` implementation (with `HttpJwksFetcher` provided for `http://`).
- **JWT5 (JWE algorithm set):** Compact JWE supports key management `dir`, `A128KW`, `A192KW`, `A256KW` (RFC 3394) and
  content encryption `A128GCM`, `A192GCM`, `A256GCM`, `A128CBC-HS256`, `A256CBC-HS512`.

## Tests

- Package unit & integration tests: `packages/jwt/src/tests.ct` (`carrot test packages/jwt`)
- Known-answer fixtures: `tests/jwt/vectors.tsv` (RFC 7515, RFC 7516, RFC 7520, RFC 7638)
- Conformance check: `target/carrot_test_driver check_jwt`
