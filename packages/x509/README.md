# x509

Certificates, keys, CSRs, and CRLs: DER and PEM reading and writing, X.509 path validation (RFC 5280), and
certificate generation for tests and local development, written in pure Burdin on top of `crypto` (issue #559; the
behavior is `spec/x509.md`). Use it with `use x509`; no `burdin.toml` entry is needed.

```burdin
use x509.{CertificateBuilder, Certificate, Curve, Name, PrivateKey, TrustStore, VerifyOptions, verify_chain}

// a root and a server certificate it signs
let root_key = PrivateKey.generate_ed25519()
let mut root = CertificateBuilder.new(Name.parse("CN=Dev Root")?, root_key.public_key())
root.ca(Option.None)
let root = root.self_signed(root_key)?

let key = PrivateKey.generate_ec(Curve.P256)
let mut leaf = CertificateBuilder.new(Name.parse("CN=localhost")?, key.public_key())
leaf.dns_name("localhost")
let leaf = leaf.sign(root, root_key)?

// verify it the way a TLS client would
let mut store = TrustStore.new()
store.add(root)
let mut options = VerifyOptions.new()
options.hostname = Option.Some("localhost".to_string())
let path = verify_chain(leaf, List<Certificate>.new().as_slice(), store, options)?
println("{}", leaf.to_pem())
```

For a quick self-signed certificate, `generate_self_signed(["localhost", "127.0.0.1"], 30)` returns a P-256
certificate valid for 30 days and its key.

> **This is an experiment, not a security claim.** Burdin is a personal, AI-assisted language experiment. This
> package has had no audit, and its RSA and elliptic-curve arithmetic is **not constant time**: it branches on secret
> values, so a program that signs with it can leak its key through timing. It is checked against OpenSSL, which
> proves it reads and writes what OpenSSL does and reaches the same verdicts on the tested paths, not that it is safe
> to protect anything you care about. Use the `tls` package (OpenSSL) or another reviewed library for real secrets.

## What it reads and writes

| Format | Read | Write |
| --- | --- | --- |
| DER (X.690), strict | `DerReader` | `DerWriter` |
| ASN.1 structures | `derive Asn1`, `asn1_decode` | `derive Asn1`, `asn1_encode` |
| PEM (RFC 7468) | `pem_decode`, `pem_decode_label` | `pem_encode` |
| SPKI public keys (`PUBLIC KEY`) | `PublicKey.from_pem`, `from_spki_der` | `to_pem`, `to_spki_der` |
| PKCS#8 private keys (`PRIVATE KEY`) | `PrivateKey.from_pem`, `from_pkcs8_der` | `to_pem`, `to_pkcs8_der` |
| Encrypted PKCS#8 (`ENCRYPTED PRIVATE KEY`, PBES2) | `from_pem_encrypted`, `from_encrypted_pkcs8_der` | `to_pem_encrypted`, `to_encrypted_pkcs8_der` |
| PKCS#1 RSA keys (`RSA PRIVATE KEY`, `RSA PUBLIC KEY`) | `from_pem`, `RsaPrivateKey.from_pkcs1_der` | `to_pkcs1_der` |
| SEC1 EC keys (`EC PRIVATE KEY`) | `from_pem`, `EcPrivateKey.from_sec1_der` | `to_sec1_der` |
| PKCS#12 (`.p12`, `.pfx`) | `pkcs12_import` | no |
| X.509 certificates | `Certificate.from_pem`, `from_der`, `certificates_from_pem` | `CertificateBuilder` |
| CRLs | `Crl.from_pem`, `from_der` | `CrlBuilder` |
| CSRs (PKCS#10) | `Csr.from_pem`, `from_der` | `CsrBuilder` |

Keys: RSA (1024 bits and up; loaded, never generated, because prime generation is out of scope), ECDSA on P-256 and
P-384 (compressed points read too), and Ed25519. Signatures: RSASSA-PKCS1-v1_5 and RSASSA-PSS with SHA-224 to SHA-512
(SHA-1 verified, never made), ECDSA with deterministic nonces (RFC 6979), and Ed25519.

Certificate extensions read and written: basicConstraints, keyUsage, extendedKeyUsage, subjectAltName (DNS, email,
URI, IP, directory names), nameConstraints, subjectKeyIdentifier, and authorityKeyIdentifier. Any other extension is
kept as an `Extension` with its bytes; the builder writes extra ones as given.

## Verification

`verify_chain(leaf, intermediates, store, options)` builds a path from the leaf through any of the intermediates to a
root in the `TrustStore` and validates it by RFC 5280, section 6.1: signatures, validity periods at `options.time`,
basicConstraints and path lengths, keyUsage, name constraints (DNS, IP, email, URI, directory names), and unknown
critical extensions. With `options.crls` it checks revocation against CRLs signed by each issuer; with
`options.hostname` it matches the leaf's subjectAltName (RFC 9525: no common-name fallback, and a wildcard covers one
whole left-most label); with `options.purpose` it checks the leaf's extended key usage. It returns the path, leaf
first. A failure is an `X509Error` naming the certificate: `Expired`, `UnknownIssuer`, `NotCa`, `Revoked`,
`Hostname`, and so on.

## Limits

- Not constant time (see above, #1176), and RSA keys are never generated (#1177).
- No P-521 (#1178), no DSA, no legacy encryption (#1180): an `ENCRYPTED PRIVATE KEY` must use PBES2 (PBKDF2 with HMAC-SHA1 or SHA-2,
  then AES-CBC), and a PKCS#12 file must use PBES2 too (OpenSSL 3's default); the old 3DES and RC2 forms are
  `Unsupported`, and a PEM block with `Proc-Type`/`DEK-Info` headers (OpenSSL's "traditional" encrypted key) is
  rejected.
- Path validation does not process certificate policies (any policy is accepted, #1179), and it does not fetch anything (#1182): no
  AIA chasing, no OCSP, no CRL distribution points. Pass the intermediates and CRLs you have.
- A tag number above 30 (a multi-byte tag) is not supported by the DER reader (#1182).
- The text of a name is compared after folding ASCII case and runs of spaces, not with the full LDAP string
  preparation of RFC 4518 (#1182).

## Testing

`python3 tests/check_x509.py` runs about 160 fixture cases made by OpenSSL (`tests/x509/`) and checks that OpenSSL
accepts what the package generates; `burdin test packages/x509` runs the package's own tests and examples.
