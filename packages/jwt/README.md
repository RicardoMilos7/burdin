# jwt

JSON Web Tokens, Signatures, Encryption, and Keys (RFC 7515–7519, RFC 7638) in pure Carrot on top of `crypto`,
`x509`, and `json` (issue #558; the behavior is `spec/jwt.md`). Use it with `use jwt`; no `carrot.toml` entry is needed.

```carrot
use jwt
use jwt.{Algorithm, JwsHeader, RegisteredClaims, SigningKey, Validation, VerifyingKey, decode, encode}

let sk = SigningKey.from_hmac_secret("my-secret-key".as_bytes())
let vk = VerifyingKey.from_hmac_secret("my-secret-key".as_bytes())

let mut claims = RegisteredClaims.new()
claims.sub = Option.Some("user-1".to_string())
claims.iss = Option.Some("https://auth.example.com".to_string())

let token = encode(&JwsHeader.jwt(Algorithm.HS256), &claims, &sk)?
let mut val = Validation.new(Algorithm.HS256)
val.iss = Option.Some("https://auth.example.com".to_string())
let decoded = decode<RegisteredClaims>(token.as_str(), &vk, &val)?
println("sub: {}", decoded.claims.sub.unwrap())
```

> **This is an experiment, not a security claim.** Carrot is a personal, AI-assisted language experiment. This package
> has had no audit. Use a reviewed library for real secrets.

## Features

- **JWS (RFC 7515):** Compact serialization (`jws_sign_compact` / `jws_verify_compact`), General JSON serialization
  (`jws_sign_json` / `jws_verify_json`), and Flattened JSON serialization (`jws_sign_flattened` / `jws_verify_json`).
  Algorithms: `HS256`, `HS384`, `HS512`, `RS256`, `PS256`, `ES256`, `ES384`, and `EdDSA` (Ed25519).
- **Security defaults:** `alg: "none"` is always rejected; verification requires an explicit algorithm allow-list and
  enforces strict key-type/curve matching to prevent algorithm confusion.
- **JWT (RFC 7519):** `encode<T: Serialize>` and `decode<T: Deserialize>` / `decode_with_jwks<T: Deserialize>` with
  registered claims validation (`exp`, `nbf`, `iat` with leeway, `iss`, `aud` string or array, `sub`).
- **JWK & JWKS (RFC 7517, RFC 7638):** `Jwk` (`oct`, `RSA`, `EC` P-256/P-384, `OKP` Ed25519), `JwkSet`,
  `thumbprint_sha256()`, and `JwksCache` with `Cache-Control: max-age` / TTL caching and `JwksFetcher` interface
  (plus built-in `HttpJwksFetcher` for `http://` endpoints).
- **JWE (RFC 7516):** Compact serialization (`jwe_encrypt` / `jwe_decrypt`) with `alg` in `{dir, A128KW, A192KW, A256KW}`
  and `enc` in `{A128GCM, A192GCM, A256GCM, A128CBC-HS256, A256CBC-HS512}`.

## Testing

`target/carrot_test_driver check_jwt` runs the package tests in debug and release and checks the RFC 7515/7516/7520/7638
known-answer vectors in `tests/jwt/vectors.tsv`.
