//! PostgreSQL [`OAuthStore`] backend (enabled via the `sqlx-postgres` Cargo feature).

use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Row};

use crate::{
    config::{ClientId, GrantId, TokenHash},
    crypto::unix_timestamp_secs,
    store::{
        AuthCodeRecord, ClientRecord, ConsentSession, OAuthStore, OAuthStoreError, RefreshOutcome,
        RefreshRotationRequest, StoreFuture, TokenRecord,
    },
};

/// Embeddable DDL creating the generic `dara_mcp_oauth_state` table and expiry index.
pub const POSTGRES_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS dara_mcp_oauth_state (
    kind TEXT NOT NULL,
    record_key TEXT NOT NULL,
    grant_id TEXT,
    payload JSONB NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (kind, record_key)
);
CREATE INDEX IF NOT EXISTS idx_dara_mcp_oauth_expires_at
    ON dara_mcp_oauth_state (expires_at);
CREATE INDEX IF NOT EXISTS idx_dara_mcp_oauth_grant_id
    ON dara_mcp_oauth_state (grant_id)
    WHERE grant_id IS NOT NULL;
"#;

/// PostgreSQL-backed [`OAuthStore`] using a single JSONB state table.
#[derive(Debug, Clone)]
pub struct PostgresOAuthStore {
    pool: PgPool,
}

impl PostgresOAuthStore {
    /// Wrap an existing [`PgPool`].
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Borrow the underlying [`PgPool`].
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Create the `dara_mcp_oauth_state` table and indexes if they do not exist.
    pub async fn ensure_schema(&self) -> Result<(), OAuthStoreError> {
        for stmt in POSTGRES_SCHEMA_SQL.split(';') {
            let trimmed = stmt.trim();
            if trimmed.is_empty() {
                continue;
            }
            sqlx::query(trimmed)
                .execute(&self.pool)
                .await
                .map_err(map_sqlx_err)?;
        }
        Ok(())
    }

    /// Delete all expired OAuth state rows.
    pub async fn prune_expired(&self) -> Result<u64, OAuthStoreError> {
        let done = sqlx::query("DELETE FROM dara_mcp_oauth_state WHERE expires_at <= now()")
            .execute(&self.pool)
            .await
            .map_err(map_sqlx_err)?;
        Ok(done.rows_affected())
    }
}

fn map_sqlx_err(err: sqlx::Error) -> OAuthStoreError {
    OAuthStoreError::Backend(err.to_string())
}

fn to_json<T: Serialize>(value: &T) -> Result<Value, OAuthStoreError> {
    serde_json::to_value(value).map_err(|e| OAuthStoreError::Backend(e.to_string()))
}

fn from_row_json<T: DeserializeOwned>(row: &sqlx::postgres::PgRow) -> Result<T, OAuthStoreError> {
    let val: sqlx::types::Json<Value> = row.try_get("payload").map_err(map_sqlx_err)?;
    serde_json::from_value(val.0).map_err(|e| OAuthStoreError::Backend(e.to_string()))
}

async fn revoke_lineage_tx(
    tx: &mut sqlx::PgConnection,
    grant_id: &GrantId,
) -> Result<(), OAuthStoreError> {
    sqlx::query("DELETE FROM dara_mcp_oauth_state WHERE kind = 'access' AND grant_id = $1")
        .bind(grant_id.as_str())
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;
    sqlx::query(
        "UPDATE dara_mcp_oauth_state \
         SET payload = jsonb_set(payload, '{consumed}', 'true'::jsonb) \
         WHERE kind = 'refresh' AND grant_id = $1",
    )
    .bind(grant_id.as_str())
    .execute(tx)
    .await
    .map_err(map_sqlx_err)?;
    Ok(())
}

impl OAuthStore for PostgresOAuthStore {
    fn save_client<'a>(
        &'a self,
        client: ClientRecord,
        ttl_secs: i64,
        _max_clients: usize,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>> {
        Box::pin(async move {
            let payload = to_json(&client)?;
            sqlx::query(
                "INSERT INTO dara_mcp_oauth_state (kind, record_key, grant_id, payload, expires_at) \
                 VALUES ('client', $1, NULL, $2, now() + ($3::bigint * interval '1 second')) \
                 ON CONFLICT (kind, record_key) DO UPDATE \
                 SET payload = EXCLUDED.payload, expires_at = EXCLUDED.expires_at",
            )
            .bind(client.client_id.as_str())
            .bind(sqlx::types::Json(payload))
            .bind(ttl_secs)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx_err)?;
            Ok(())
        })
    }

    fn get_client<'a>(
        &'a self,
        client_id: &'a ClientId,
    ) -> StoreFuture<'a, Result<Option<ClientRecord>, OAuthStoreError>> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT payload FROM dara_mcp_oauth_state \
                 WHERE kind = 'client' AND record_key = $1 AND expires_at > now()",
            )
            .bind(client_id.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx_err)?;
            row.as_ref().map(from_row_json).transpose()
        })
    }

    fn save_consent<'a>(
        &'a self,
        nonce_hash: &'a TokenHash,
        session: ConsentSession,
        ttl_secs: i64,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>> {
        Box::pin(async move {
            let payload = to_json(&session)?;
            sqlx::query(
                "INSERT INTO dara_mcp_oauth_state (kind, record_key, grant_id, payload, expires_at) \
                 VALUES ('consent', $1, NULL, $2, now() + ($3::bigint * interval '1 second'))",
            )
            .bind(nonce_hash.as_str())
            .bind(sqlx::types::Json(payload))
            .bind(ttl_secs)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx_err)?;
            Ok(())
        })
    }

    fn get_consent<'a>(
        &'a self,
        nonce_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<ConsentSession>, OAuthStoreError>> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT payload FROM dara_mcp_oauth_state \
                 WHERE kind = 'consent' AND record_key = $1 AND expires_at > now()",
            )
            .bind(nonce_hash.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx_err)?;
            row.as_ref().map(from_row_json).transpose()
        })
    }

    fn take_consent<'a>(
        &'a self,
        nonce_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<ConsentSession>, OAuthStoreError>> {
        Box::pin(async move {
            let row = sqlx::query(
                "DELETE FROM dara_mcp_oauth_state \
                 WHERE kind = 'consent' AND record_key = $1 AND expires_at > now() \
                 RETURNING payload",
            )
            .bind(nonce_hash.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx_err)?;
            row.as_ref().map(from_row_json).transpose()
        })
    }

    fn save_code<'a>(
        &'a self,
        code_hash: &'a TokenHash,
        record: AuthCodeRecord,
        ttl_secs: i64,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>> {
        Box::pin(async move {
            let payload = to_json(&record)?;
            sqlx::query(
                "INSERT INTO dara_mcp_oauth_state (kind, record_key, grant_id, payload, expires_at) \
                 VALUES ('code', $1, $2, $3, now() + ($4::bigint * interval '1 second'))",
            )
            .bind(code_hash.as_str())
            .bind(record.grant_id.as_str())
            .bind(sqlx::types::Json(payload))
            .bind(ttl_secs)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx_err)?;
            Ok(())
        })
    }

    fn consume_code<'a>(
        &'a self,
        code_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<AuthCodeRecord>, OAuthStoreError>> {
        Box::pin(async move {
            let row = sqlx::query(
                "DELETE FROM dara_mcp_oauth_state \
                 WHERE kind = 'code' AND record_key = $1 AND expires_at > now() \
                 RETURNING payload",
            )
            .bind(code_hash.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx_err)?;
            row.as_ref().map(from_row_json).transpose()
        })
    }

    fn save_token_pair<'a>(
        &'a self,
        access_hash: &'a TokenHash,
        access: TokenRecord,
        refresh_hash: &'a TokenHash,
        refresh: TokenRecord,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>> {
        Box::pin(async move {
            let now = unix_timestamp_secs();
            let access_ttl = (access.expires_at - now).max(1);
            let refresh_ttl = (refresh.expires_at - now).max(1);
            let mut tx = self.pool.begin().await.map_err(map_sqlx_err)?;
            for (kind, key, rec, ttl) in [
                ("access", access_hash.as_str(), &access, access_ttl),
                ("refresh", refresh_hash.as_str(), &refresh, refresh_ttl),
            ] {
                let payload = to_json(rec)?;
                sqlx::query(
                    "INSERT INTO dara_mcp_oauth_state (kind, record_key, grant_id, payload, expires_at) \
                     VALUES ($1, $2, $3, $4, now() + ($5::bigint * interval '1 second'))",
                )
                .bind(kind)
                .bind(key)
                .bind(rec.grant_id.as_str())
                .bind(sqlx::types::Json(payload))
                .bind(ttl)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_err)?;
            }
            tx.commit().await.map_err(map_sqlx_err)
        })
    }

    fn rotate_refresh<'a>(
        &'a self,
        req: RefreshRotationRequest<'a>,
    ) -> StoreFuture<'a, Result<RefreshOutcome, OAuthStoreError>> {
        Box::pin(async move {
            let mut tx = self.pool.begin().await.map_err(map_sqlx_err)?;
            let row = sqlx::query(
                "SELECT payload FROM dara_mcp_oauth_state \
                 WHERE kind = 'refresh' AND record_key = $1 AND expires_at > now() \
                 FOR UPDATE",
            )
            .bind(req.refresh_hash.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_err)?;
            let Some(row) = row else {
                return Ok(RefreshOutcome::NotFoundOrExpired);
            };
            let existing: TokenRecord = from_row_json(&row)?;

            if &existing.client_id != req.expected_client_id
                || existing.resource != req.expected_resource
            {
                return Ok(RefreshOutcome::Mismatch);
            }
            if existing.consumed {
                revoke_lineage_tx(&mut tx, &existing.grant_id).await?;
                tx.commit().await.map_err(map_sqlx_err)?;
                return Ok(RefreshOutcome::ReplayDetected);
            }

            let scopes = match req.requested_scopes {
                Some(requested) => {
                    if requested.iter().any(|s| !existing.scopes.contains(s)) {
                        return Ok(RefreshOutcome::ScopeExceeded);
                    }
                    requested
                }
                None => existing.scopes.clone(),
            };

            sqlx::query(
                "UPDATE dara_mcp_oauth_state \
                 SET payload = jsonb_set(payload, '{consumed}', 'true'::jsonb) \
                 WHERE kind = 'refresh' AND record_key = $1",
            )
            .bind(req.refresh_hash.as_str())
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx_err)?;

            sqlx::query("DELETE FROM dara_mcp_oauth_state WHERE kind = 'access' AND grant_id = $1")
                .bind(existing.grant_id.as_str())
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_err)?;

            let now = unix_timestamp_secs();
            let new_access = TokenRecord {
                client_id: existing.client_id.clone(),
                grant_id: existing.grant_id.clone(),
                subject: existing.subject.clone(),
                resource: existing.resource.clone(),
                scopes: scopes.clone(),
                expires_at: now.saturating_add(req.access_ttl_secs),
                consumed: false,
            };
            let new_refresh = TokenRecord {
                client_id: existing.client_id,
                grant_id: existing.grant_id,
                subject: existing.subject,
                resource: existing.resource,
                scopes: scopes.clone(),
                expires_at: now.saturating_add(req.refresh_ttl_secs),
                consumed: false,
            };

            for (kind, key, rec, ttl) in [
                (
                    "access",
                    req.new_access_hash.as_str(),
                    &new_access,
                    req.access_ttl_secs,
                ),
                (
                    "refresh",
                    req.new_refresh_hash.as_str(),
                    &new_refresh,
                    req.refresh_ttl_secs,
                ),
            ] {
                let payload = to_json(rec)?;
                sqlx::query(
                    "INSERT INTO dara_mcp_oauth_state (kind, record_key, grant_id, payload, expires_at) \
                     VALUES ($1, $2, $3, $4, now() + ($5::bigint * interval '1 second'))",
                )
                .bind(kind)
                .bind(key)
                .bind(rec.grant_id.as_str())
                .bind(sqlx::types::Json(payload))
                .bind(ttl)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_err)?;
            }

            tx.commit().await.map_err(map_sqlx_err)?;
            Ok(RefreshOutcome::Rotated(scopes))
        })
    }

    fn get_access_token<'a>(
        &'a self,
        access_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<TokenRecord>, OAuthStoreError>> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT payload FROM dara_mcp_oauth_state \
                 WHERE kind = 'access' AND record_key = $1 AND expires_at > now()",
            )
            .bind(access_hash.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx_err)?;
            let parsed: Option<TokenRecord> = row.as_ref().map(from_row_json).transpose()?;
            Ok(parsed.filter(|t| !t.consumed))
        })
    }

    fn revoke_by_token<'a>(
        &'a self,
        client_id: &'a ClientId,
        token_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<bool, OAuthStoreError>> {
        Box::pin(async move {
            let mut tx = self.pool.begin().await.map_err(map_sqlx_err)?;
            let row = sqlx::query(
                "SELECT payload FROM dara_mcp_oauth_state \
                 WHERE kind IN ('access', 'refresh') AND record_key = $1 AND expires_at > now()",
            )
            .bind(token_hash.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_err)?;
            let Some(row) = row else {
                return Ok(false);
            };
            let tok: TokenRecord = from_row_json(&row)?;
            if &tok.client_id != client_id {
                return Ok(false);
            }
            revoke_lineage_tx(&mut tx, &tok.grant_id).await?;
            tx.commit().await.map_err(map_sqlx_err)?;
            Ok(true)
        })
    }
}
