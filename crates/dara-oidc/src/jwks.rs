//! JWKS caching and OIDC `id_token` verification.

use std::time::{Duration, Instant};

use jsonwebtoken::{decode, decode_header, jwk::JwkSet, DecodingKey, Validation};
use serde::Deserialize;
use tokio::sync::RwLock;

use crate::{
    config::{OidcConfig, OidcError, OidcUser, SubjectId},
    cookies::ct_eq,
};

const JWKS_TTL: Duration = Duration::from_secs(3600);
const JWKS_REFRESH_COOLDOWN: Duration = Duration::from_secs(15);

struct CachedJwks {
    fetched_at: Instant,
    jwks: JwkSet,
}

/// Async JWKS fetcher and cache bound to an [`reqwest::Client`].
pub struct JwksVerifier {
    http: reqwest::Client,
    cache: RwLock<Option<CachedJwks>>,
}

impl JwksVerifier {
    /// Construct a [`JwksVerifier`].
    #[must_use]
    pub fn new(http: reqwest::Client) -> Self {
        Self {
            http,
            cache: RwLock::new(None),
        }
    }

    async fn resolve_key(
        &self,
        jwks_url: &str,
        kid: Option<&str>,
    ) -> Result<DecodingKey, OidcError> {
        let can_refresh = {
            let guard = self.cache.read().await;
            if let Some(entry) = guard.as_ref() {
                if let Some(key) = Some(entry)
                    .filter(|e| e.fetched_at.elapsed() < JWKS_TTL)
                    .and_then(|e| find_jwk_key(&e.jwks, kid))
                {
                    return Ok(key);
                }
                entry.fetched_at.elapsed() >= JWKS_REFRESH_COOLDOWN
            } else {
                true
            }
        };

        if !can_refresh {
            return Err(OidcError::InvalidIdToken("unknown JWK kid during cooldown"));
        }

        let jwks: JwkSet = self
            .http
            .get(jwks_url)
            .send()
            .await
            .map_err(|e| OidcError::Http(e.to_string()))?
            .error_for_status()
            .map_err(|e| OidcError::Http(e.to_string()))?
            .json()
            .await
            .map_err(|e| OidcError::Http(e.to_string()))?;

        let key = find_jwk_key(&jwks, kid)
            .ok_or(OidcError::InvalidIdToken("matching JWK key not found"))?;
        let mut guard = self.cache.write().await;
        *guard = Some(CachedJwks {
            fetched_at: Instant::now(),
            jwks,
        });
        Ok(key)
    }

    /// Verify an OIDC `id_token` against `config` and expected `nonce`.
    pub async fn verify_id_token(
        &self,
        config: &OidcConfig,
        id_token: &str,
        expected_nonce: &str,
    ) -> Result<OidcUser, OidcError> {
        let header = decode_header(id_token)
            .map_err(|_| OidcError::InvalidIdToken("malformed JWT header"))?;
        if !config.allowed_id_token_algs.contains(&header.alg) {
            return Err(OidcError::InvalidIdToken("disallowed signing algorithm"));
        }

        let decoding_key = self
            .resolve_key(&config.endpoints.jwks_url, header.kid.as_deref())
            .await?;

        let mut validation = Validation::new(header.alg);
        validation.set_audience(&[config.client_id.as_str()]);
        validation.set_issuer(&[&config.issuer]);

        let token_data = decode::<IdTokenClaims>(id_token, &decoding_key, &validation)
            .map_err(|_| OidcError::InvalidIdToken("signature or claim validation failed"))?;
        let claims = token_data.claims;

        let Some(ref nonce) = claims.nonce else {
            return Err(OidcError::InvalidIdToken("missing nonce claim"));
        };
        if !ct_eq(nonce, expected_nonce) {
            return Err(OidcError::InvalidIdToken("nonce mismatch"));
        }
        let email_verified = claims.email_verified.unwrap_or(false);
        if config.require_verified_email && !email_verified {
            return Err(OidcError::InvalidIdToken("email is not verified"));
        }

        Ok(OidcUser {
            sub: SubjectId::from(claims.sub),
            email: claims.email.unwrap_or_default(),
            email_verified,
            name: claims.name,
            picture: claims.picture,
        })
    }
}

fn find_jwk_key(jwks: &JwkSet, kid: Option<&str>) -> Option<DecodingKey> {
    let jwk = match kid {
        Some(id) => jwks.find(id)?,
        None => jwks.keys.first()?,
    };
    DecodingKey::from_jwk(jwk).ok()
}

#[derive(Debug, Deserialize)]
struct IdTokenClaims {
    sub: String,
    email: Option<String>,
    email_verified: Option<bool>,
    name: Option<String>,
    picture: Option<String>,
    nonce: Option<String>,
}
