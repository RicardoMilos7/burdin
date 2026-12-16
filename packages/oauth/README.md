# `oauth`

Official OAuth 2.0 and OpenID Connect 1.0 client package for Carrot (RFC 6749, RFC 7009, RFC 7636, RFC 8252, RFC 8628).

## Features

- **OAuth 2.0 flows**: Authorization Code with PKCE (`S256` / `plain`), Client Credentials, Refresh Token, Device Authorization Grant (RFC 8628), and Token Revocation (RFC 7009).
- **OpenID Connect 1.0**: Provider discovery (`.well-known/openid-configuration`), JWKS-backed ID token validation via `jwt`, and the UserInfo endpoint.
- **Native / CLI apps**: One-shot `LoopbackListener` bound to `127.0.0.1:0` (RFC 8252 Section 7.3).

## Example

```carrot
use oauth

fn main(): Result<(), oauth.OAuthError> {
    let listener = oauth.LoopbackListener.bind("/callback")?
    let client = oauth.OAuthClient.new("my-cli", "https://idp.example.test/token")
        .auth_url("https://idp.example.test/authorize")
        .redirect_uri(listener.redirect_uri().as_str())
    let scopes = List<String>.from(["openid".to_string(), "profile".to_string()])
    let auth_req = client.authorize_url(&scopes, true)?
    println("Open in browser: {}", auth_req.url)
    Result.Ok(())
}
```
