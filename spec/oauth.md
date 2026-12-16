# `oauth` Official Package Specification

Status: implemented (issue #557).

## Scope

The `oauth` official package provides client-side OAuth 2.0 flows and OpenID Connect 1.0 login for CLIs, native applications, and servers:

- **OAuth 2.0 (RFC 6749)**:
  - Authorization Code grant with PKCE (RFC 7636 `S256` and `plain`), CSRF `state` generation, and redirect callback parsing/validation (`OAuthClient.authorize_url`, `parse_callback`, `OAuthClient.exchange_code`).
  - Client Credentials grant (`OAuthClient.client_credentials`) with configurable `ClientAuth` (`Basic`, `Post`, `None`).
  - Refresh Token grant (`OAuthClient.refresh_token`).
  - Device Authorization Grant (RFC 8628): `OAuthClient.device_authorize`, `OAuthClient.device_poll_once`, and `OAuthClient.device_poll` (automatic `authorization_pending` and `slow_down` handling).
  - Token Revocation (RFC 7009): `OAuthClient.revoke_token` with `TokenTypeHint.AccessToken` / `TokenTypeHint.RefreshToken`.
- **OpenID Connect 1.0**:
  - Discovery (`discover_metadata`, `OidcClient.discover`) fetching `<issuer>/.well-known/openid-configuration` and verifying `metadata.issuer == issuer_url`.
  - JWKS fetching and ID Token validation (`OidcClient.fetch_jwks`, `OidcClient.validate_id_token`) through the `jwt` package, verifying signature, `iss`, `aud`, `exp` (with leeway), and `nonce`.
  - UserInfo endpoint (`OidcClient.userinfo`).
- **Loopback Redirect Listener (RFC 8252 Section 7.3)**:
  - `LoopbackListener.bind` on `127.0.0.1:0` (ephemeral port) and `wait_for_callback` serving an HTML confirmation response and returning the validated `AuthCallback`.

## Verification

- `packages/oauth/src/tests.ct` — PKCE RFC 7636 vectors, callback parsing, loopback listener, and an end-to-end test against an in-process mock OAuth 2.0 / OIDC authorization server.
- `tests/oauth/vectors.tsv` — PKCE and callback known-answer vectors run by `target/carrot_test_driver check_oauth`.
