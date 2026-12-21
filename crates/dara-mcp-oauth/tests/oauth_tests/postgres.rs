use std::{
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use dara_mcp_oauth::{
    AuthCodeRecord, ClientId, ClientRecord, ConsentSession, GrantId, OAuthStore, OAuthStoreError,
    PostgresOAuthStore, RefreshOutcome, RefreshRotationRequest, Scope, TokenHash, TokenRecord,
    POSTGRES_SCHEMA_SQL,
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, PgPool};
use uuid::Uuid;

struct EphemeralPgCluster {
    pg_ctl: PathBuf,
    dir: PathBuf,
    run_as_postgres: bool,
}

impl Drop for EphemeralPgCluster {
    fn drop(&mut self) {
        let data_dir = self.dir.join("data");
        let mut cmd = if self.run_as_postgres {
            let mut c = Command::new("runuser");
            c.args(["-u", "postgres", "--"]);
            c.arg(&self.pg_ctl);
            c
        } else {
            Command::new(&self.pg_ctl)
        };
        let _ = cmd
            .arg("-D")
            .arg(&data_dir)
            .args(["-m", "immediate", "stop"])
            .output();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct TestPgHandle {
    pool: PgPool,
    admin_pool: Option<PgPool>,
    schema: Option<String>,
    _cluster: Option<EphemeralPgCluster>,
}

impl TestPgHandle {
    async fn start() -> Self {
        if let Ok(url) = std::env::var("TEST_DATABASE_URL") {
            let trimmed = url.trim().to_string();
            if !trimmed.is_empty() {
                let admin_pool = PgPoolOptions::new()
                    .max_connections(2)
                    .connect(&trimmed)
                    .await
                    .expect("connect to TEST_DATABASE_URL");
                let schema = format!("dara_oauth_test_{}", Uuid::new_v4().simple());
                sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
                    .execute(&admin_pool)
                    .await
                    .expect("create isolated test schema");
                let schema_for_hook = schema.clone();
                let pool = PgPoolOptions::new()
                    .max_connections(4)
                    .after_connect(move |conn, _meta| {
                        let schema_name = schema_for_hook.clone();
                        Box::pin(async move {
                            sqlx::query(sqlx::AssertSqlSafe(format!(
                                "SET search_path TO {schema_name}"
                            )))
                            .execute(conn)
                            .await?;
                            Ok(())
                        })
                    })
                    .connect(&trimmed)
                    .await
                    .expect("connect schema-scoped pool");
                return Self {
                    pool,
                    admin_pool: Some(admin_pool),
                    schema: Some(schema),
                    _cluster: None,
                };
            }
        }

        let (initdb, pg_ctl) = find_postgres_binaries();
        let dir = PathBuf::from(format!("/tmp/dara-pg-oauth-{}", Uuid::new_v4().simple()));
        let data_dir = dir.join("data");
        std::fs::create_dir_all(&dir).expect("create temp pg dir");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
                .expect("chmod 700 temp pg dir");
        }

        let is_root = Command::new("id")
            .arg("-u")
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim() == "0")
            .unwrap_or(false);

        if is_root {
            let status = Command::new("chown")
                .args(["-R", "postgres:postgres"])
                .arg(&dir)
                .status()
                .expect("chown temp pg dir to postgres");
            assert!(status.success(), "chown failed");
        }

        let run_pg_cmd = |bin: &Path, args: &[String]| {
            let mut cmd = if is_root {
                let mut c = Command::new("runuser");
                c.args(["-u", "postgres", "--"]);
                c.arg(bin);
                c
            } else {
                Command::new(bin)
            };
            let out = cmd.args(args).output().expect("spawn postgres tool");
            assert!(
                out.status.success(),
                "{} failed: {}",
                bin.display(),
                String::from_utf8_lossy(&out.stderr)
            );
        };

        run_pg_cmd(
            &initdb,
            &[
                "-D".to_string(),
                data_dir.display().to_string(),
                "-A".to_string(),
                "trust".to_string(),
                "-U".to_string(),
                "postgres".to_string(),
                "--no-sync".to_string(),
            ],
        );

        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
            listener.local_addr().expect("local addr").port()
        };

        let log_file = dir.join("pg.log");
        let pg_opts = format!("-F -k {} -h 127.0.0.1 -p {port}", dir.display());
        run_pg_cmd(
            &pg_ctl,
            &[
                "-D".to_string(),
                data_dir.display().to_string(),
                "-l".to_string(),
                log_file.display().to_string(),
                "-o".to_string(),
                pg_opts,
                "-w".to_string(),
                "start".to_string(),
            ],
        );

        let cluster = EphemeralPgCluster {
            pg_ctl,
            dir,
            run_as_postgres: is_root,
        };

        let opts: PgConnectOptions = format!("postgres://postgres@127.0.0.1:{port}/postgres")
            .parse::<PgConnectOptions>()
            .expect("parse pg url")
            .disable_statement_logging();
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await
            .expect("connect to ephemeral postgres");

        Self {
            pool,
            admin_pool: None,
            schema: None,
            _cluster: Some(cluster),
        }
    }

    async fn cleanup(self) {
        self.pool.close().await;
        if let (Some(admin), Some(schema)) = (self.admin_pool, self.schema) {
            let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                "DROP SCHEMA IF EXISTS {schema} CASCADE"
            )))
            .execute(&admin)
            .await;
            admin.close().await;
        }
    }
}

fn find_postgres_binaries() -> (PathBuf, PathBuf) {
    if let (Ok(initdb), Ok(pg_ctl)) = (which_bin("initdb"), which_bin("pg_ctl")) {
        return (initdb, pg_ctl);
    }

    let mut versions: Vec<PathBuf> = std::fs::read_dir("/usr/lib/postgresql")
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("bin"))
        .filter(|bin_dir| bin_dir.join("initdb").is_file() && bin_dir.join("pg_ctl").is_file())
        .collect();
    versions.sort();
    let best = versions
        .pop()
        .expect("PostgreSQL initdb/pg_ctl binaries not found in PATH or /usr/lib/postgresql/*/bin");
    (best.join("initdb"), best.join("pg_ctl"))
}

fn which_bin(name: &str) -> Result<PathBuf, ()> {
    let path_var = std::env::var_os("PATH").ok_or(())?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(())
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn sample_client(id: &str) -> ClientRecord {
    ClientRecord {
        client_id: ClientId::from(id),
        client_id_issued_at: now_secs(),
        token_endpoint_auth_method: "none".to_string(),
        grant_types: vec![
            "authorization_code".to_string(),
            "refresh_token".to_string(),
        ],
        response_types: vec!["code".to_string()],
        redirect_uris: vec!["https://app.example.test/callback".to_string()],
        scope: "mcp:read mcp:write".to_string(),
        client_name: Some("Acme Client".to_string()),
    }
}

fn sample_consent(client_id: &str) -> ConsentSession {
    ConsentSession {
        client: sample_client(client_id),
        redirect_uri: "https://app.example.test/callback".to_string(),
        code_challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM".to_string(),
        state: Some("state-1".to_string()),
        resource: "https://mcp.example.test/mcp".to_string(),
        scopes: vec![
            Scope::try_new("mcp:read").unwrap(),
            Scope::try_new("mcp:write").unwrap(),
        ],
        cookie_hash: TokenHash::from_hex("consent-cookie-hash"),
    }
}

fn sample_code(client_id: &str, grant_id: &str) -> AuthCodeRecord {
    AuthCodeRecord {
        client_id: ClientId::from(client_id),
        grant_id: GrantId::from(grant_id),
        subject: "alice".to_string(),
        resource: "https://mcp.example.test/mcp".to_string(),
        scopes: vec![
            Scope::try_new("mcp:read").unwrap(),
            Scope::try_new("mcp:write").unwrap(),
        ],
        redirect_uri: "https://app.example.test/callback".to_string(),
        code_challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM".to_string(),
        expires_at: now_secs() + 120,
    }
}

fn sample_token(client_id: &str, grant_id: &str, expires_at: i64) -> TokenRecord {
    TokenRecord {
        client_id: ClientId::from(client_id),
        grant_id: GrantId::from(grant_id),
        subject: "alice".to_string(),
        resource: "https://mcp.example.test/mcp".to_string(),
        scopes: vec![
            Scope::try_new("mcp:read").unwrap(),
            Scope::try_new("mcp:write").unwrap(),
        ],
        expires_at,
        consumed: false,
    }
}

#[tokio::test]
async fn postgres_oauth_store_covers_all_methods_outcomes_and_error_paths() {
    let pg = TestPgHandle::start().await;
    let store = PostgresOAuthStore::new(pg.pool.clone());
    assert!(!store.pool().is_closed());
    assert!(format!("{store:?}").contains("PostgresOAuthStore"));
    let _cloned = store.clone();
    assert!(POSTGRES_SCHEMA_SQL.contains("dara_mcp_oauth_state"));

    // 0. Operations before schema exists cover SQL query error branches in rotate_refresh & revoke_by_token
    let missing_tbl_rot = store
        .rotate_refresh(RefreshRotationRequest {
            refresh_hash: &TokenHash::from_hex("missing"),
            expected_client_id: &ClientId::from("c1"),
            expected_resource: "https://mcp.example.test/mcp",
            requested_scopes: None,
            new_access_hash: &TokenHash::from_hex("na"),
            access_ttl_secs: 60,
            new_refresh_hash: &TokenHash::from_hex("nr"),
            refresh_ttl_secs: 120,
        })
        .await;
    assert!(matches!(missing_tbl_rot, Err(OAuthStoreError::Backend(_))));

    let missing_tbl_rev = store
        .revoke_by_token(&ClientId::from("c1"), &TokenHash::from_hex("missing"))
        .await;
    assert!(matches!(missing_tbl_rev, Err(OAuthStoreError::Backend(_))));

    // 1. ensure_schema (idempotent)
    store.ensure_schema().await.unwrap();
    store.ensure_schema().await.unwrap();

    // 2. Clients: save, get, upsert, missing, expired + prune_expired
    let client_id = ClientId::from("client-1");
    let mut c1 = sample_client("client-1");
    store.save_client(c1.clone(), 300, 100).await.unwrap();
    assert_eq!(
        store.get_client(&client_id).await.unwrap(),
        Some(c1.clone())
    );

    c1.client_name = Some("Acme Updated".to_string());
    store.save_client(c1.clone(), 300, 100).await.unwrap();
    assert_eq!(store.get_client(&client_id).await.unwrap(), Some(c1));
    assert_eq!(
        store.get_client(&ClientId::from("unknown")).await.unwrap(),
        None
    );

    let expired_cid = ClientId::from("client-expired");
    store
        .save_client(sample_client("client-expired"), -5, 100)
        .await
        .unwrap();
    assert_eq!(store.get_client(&expired_cid).await.unwrap(), None);
    assert!(store.prune_expired().await.unwrap() >= 1);

    // 3. Consent: save, get (non-destructive), take (single-use), expired
    let nonce_hash = TokenHash::from_hex("nonce-1");
    let consent = sample_consent("client-1");
    store
        .save_consent(&nonce_hash, consent.clone(), 300)
        .await
        .unwrap();
    assert_eq!(
        store.get_consent(&nonce_hash).await.unwrap(),
        Some(consent.clone())
    );
    assert_eq!(
        store.take_consent(&nonce_hash).await.unwrap(),
        Some(consent)
    );
    assert_eq!(store.take_consent(&nonce_hash).await.unwrap(), None);
    assert_eq!(store.get_consent(&nonce_hash).await.unwrap(), None);

    let expired_nonce = TokenHash::from_hex("nonce-expired");
    store
        .save_consent(&expired_nonce, sample_consent("client-1"), -5)
        .await
        .unwrap();
    assert_eq!(store.get_consent(&expired_nonce).await.unwrap(), None);
    assert_eq!(store.take_consent(&expired_nonce).await.unwrap(), None);

    // 4. Auth codes: save, consume (single-use), expired
    let code_hash = TokenHash::from_hex("code-1");
    let code = sample_code("client-1", "grant-1");
    store
        .save_code(&code_hash, code.clone(), 300)
        .await
        .unwrap();
    assert_eq!(store.consume_code(&code_hash).await.unwrap(), Some(code));
    assert_eq!(store.consume_code(&code_hash).await.unwrap(), None);

    let expired_code = TokenHash::from_hex("code-expired");
    store
        .save_code(&expired_code, sample_code("client-1", "grant-exp"), -5)
        .await
        .unwrap();
    assert_eq!(store.consume_code(&expired_code).await.unwrap(), None);

    // 5. Token pairs & get_access_token
    let now = now_secs();
    let acc1 = TokenHash::from_hex("acc-1");
    let ref1 = TokenHash::from_hex("ref-1");
    let acc_rec1 = sample_token("client-1", "grant-1", now + 300);
    let ref_rec1 = sample_token("client-1", "grant-1", now + 600);
    store
        .save_token_pair(&acc1, acc_rec1.clone(), &ref1, ref_rec1.clone())
        .await
        .unwrap();
    assert_eq!(
        store.get_access_token(&acc1).await.unwrap(),
        Some(acc_rec1.clone())
    );
    assert_eq!(
        store
            .get_access_token(&TokenHash::from_hex("acc-unknown"))
            .await
            .unwrap(),
        None
    );

    // Duplicate primary key in save_token_pair covers loop INSERT error `?`
    let dup_pair = store
        .save_token_pair(&acc1, acc_rec1, &TokenHash::from_hex("ref-dup"), ref_rec1)
        .await;
    assert!(matches!(dup_pair, Err(OAuthStoreError::Backend(_))));

    // Past expires_at clamps TTL to 1s and consumed=true is filtered out by get_access_token
    let acc_past = TokenHash::from_hex("acc-past");
    let ref_past = TokenHash::from_hex("ref-past");
    store
        .save_token_pair(
            &acc_past,
            sample_token("client-1", "grant-past", now - 10),
            &ref_past,
            sample_token("client-1", "grant-past", now - 10),
        )
        .await
        .unwrap();
    assert!(store.get_access_token(&acc_past).await.unwrap().is_some());
    sqlx::query(
        "UPDATE dara_mcp_oauth_state \
         SET payload = jsonb_set(payload, '{consumed}', 'true'::jsonb) \
         WHERE kind = 'access' AND record_key = $1",
    )
    .bind(acc_past.as_str())
    .execute(store.pool())
    .await
    .unwrap();
    assert_eq!(store.get_access_token(&acc_past).await.unwrap(), None);

    // 6. rotate_refresh: all outcomes
    let acc2 = TokenHash::from_hex("acc-2");
    let ref2 = TokenHash::from_hex("ref-2");
    let acc3 = TokenHash::from_hex("acc-3");
    let ref3 = TokenHash::from_hex("ref-3");
    let acc_miss = TokenHash::from_hex("acc-miss");
    let ref_miss = TokenHash::from_hex("ref-miss");

    // NotFoundOrExpired
    assert_eq!(
        store
            .rotate_refresh(RefreshRotationRequest {
                refresh_hash: &TokenHash::from_hex("nonexistent-ref"),
                expected_client_id: &client_id,
                expected_resource: "https://mcp.example.test/mcp",
                requested_scopes: None,
                new_access_hash: &acc_miss,
                access_ttl_secs: 300,
                new_refresh_hash: &ref_miss,
                refresh_ttl_secs: 600,
            })
            .await
            .unwrap(),
        RefreshOutcome::NotFoundOrExpired
    );

    // Mismatch: wrong client_id (left side of ||)
    assert_eq!(
        store
            .rotate_refresh(RefreshRotationRequest {
                refresh_hash: &ref1,
                expected_client_id: &ClientId::from("wrong-client"),
                expected_resource: "https://mcp.example.test/mcp",
                requested_scopes: None,
                new_access_hash: &acc_miss,
                access_ttl_secs: 300,
                new_refresh_hash: &ref_miss,
                refresh_ttl_secs: 600,
            })
            .await
            .unwrap(),
        RefreshOutcome::Mismatch
    );

    // Mismatch: wrong resource (right side of ||)
    assert_eq!(
        store
            .rotate_refresh(RefreshRotationRequest {
                refresh_hash: &ref1,
                expected_client_id: &client_id,
                expected_resource: "https://wrong.example.test/mcp",
                requested_scopes: None,
                new_access_hash: &acc_miss,
                access_ttl_secs: 300,
                new_refresh_hash: &ref_miss,
                refresh_ttl_secs: 600,
            })
            .await
            .unwrap(),
        RefreshOutcome::Mismatch
    );

    // ScopeExceeded
    assert_eq!(
        store
            .rotate_refresh(RefreshRotationRequest {
                refresh_hash: &ref1,
                expected_client_id: &client_id,
                expected_resource: "https://mcp.example.test/mcp",
                requested_scopes: Some(vec![Scope::try_new("mcp:admin").unwrap()]),
                new_access_hash: &acc_miss,
                access_ttl_secs: 300,
                new_refresh_hash: &ref_miss,
                refresh_ttl_secs: 600,
            })
            .await
            .unwrap(),
        RefreshOutcome::ScopeExceeded
    );

    // Rotated with requested_scopes = None
    assert_eq!(
        store
            .rotate_refresh(RefreshRotationRequest {
                refresh_hash: &ref1,
                expected_client_id: &client_id,
                expected_resource: "https://mcp.example.test/mcp",
                requested_scopes: None,
                new_access_hash: &acc2,
                access_ttl_secs: 300,
                new_refresh_hash: &ref2,
                refresh_ttl_secs: 600,
            })
            .await
            .unwrap(),
        RefreshOutcome::Rotated(vec![
            Scope::try_new("mcp:read").unwrap(),
            Scope::try_new("mcp:write").unwrap(),
        ])
    );
    assert_eq!(store.get_access_token(&acc1).await.unwrap(), None);
    assert!(store.get_access_token(&acc2).await.unwrap().is_some());

    // Rotated with requested_scopes = Some(subset)
    assert_eq!(
        store
            .rotate_refresh(RefreshRotationRequest {
                refresh_hash: &ref2,
                expected_client_id: &client_id,
                expected_resource: "https://mcp.example.test/mcp",
                requested_scopes: Some(vec![Scope::try_new("mcp:read").unwrap()]),
                new_access_hash: &acc3,
                access_ttl_secs: 300,
                new_refresh_hash: &ref3,
                refresh_ttl_secs: 600,
            })
            .await
            .unwrap(),
        RefreshOutcome::Rotated(vec![Scope::try_new("mcp:read").unwrap()])
    );
    assert!(store.get_access_token(&acc3).await.unwrap().is_some());

    // Duplicate new_access_hash in rotate_refresh covers INSERT loop `?` error branch
    let acc_g2 = TokenHash::from_hex("acc-g2");
    let ref_g2 = TokenHash::from_hex("ref-g2");
    store
        .save_token_pair(
            &acc_g2,
            sample_token("client-1", "grant-2", now + 300),
            &ref_g2,
            sample_token("client-1", "grant-2", now + 600),
        )
        .await
        .unwrap();
    let dup_rot = store
        .rotate_refresh(RefreshRotationRequest {
            refresh_hash: &ref_g2,
            expected_client_id: &client_id,
            expected_resource: "https://mcp.example.test/mcp",
            requested_scopes: None,
            new_access_hash: &acc3,
            access_ttl_secs: 300,
            new_refresh_hash: &TokenHash::from_hex("ref-g2-next"),
            refresh_ttl_secs: 600,
        })
        .await;
    assert!(matches!(dup_rot, Err(OAuthStoreError::Backend(_))));

    // ReplayDetected on ref1 revokes entire grant-1 lineage (acc3 deleted, ref3 marked consumed)
    assert_eq!(
        store
            .rotate_refresh(RefreshRotationRequest {
                refresh_hash: &ref1,
                expected_client_id: &client_id,
                expected_resource: "https://mcp.example.test/mcp",
                requested_scopes: None,
                new_access_hash: &acc_miss,
                access_ttl_secs: 300,
                new_refresh_hash: &ref_miss,
                refresh_ttl_secs: 600,
            })
            .await
            .unwrap(),
        RefreshOutcome::ReplayDetected
    );
    assert_eq!(store.get_access_token(&acc3).await.unwrap(), None);

    // 7. revoke_by_token: unknown, wrong client, access token, refresh token
    assert!(!store
        .revoke_by_token(&client_id, &TokenHash::from_hex("unknown-tok"))
        .await
        .unwrap());
    assert!(!store
        .revoke_by_token(&ClientId::from("other-client"), &acc_g2)
        .await
        .unwrap());
    assert!(store.revoke_by_token(&client_id, &acc_g2).await.unwrap());
    assert_eq!(store.get_access_token(&acc_g2).await.unwrap(), None);

    let acc_g3 = TokenHash::from_hex("acc-g3");
    let ref_g3 = TokenHash::from_hex("ref-g3");
    store
        .save_token_pair(
            &acc_g3,
            sample_token("client-1", "grant-3", now + 300),
            &ref_g3,
            sample_token("client-1", "grant-3", now + 600),
        )
        .await
        .unwrap();
    assert!(store.revoke_by_token(&client_id, &ref_g3).await.unwrap());
    assert_eq!(store.get_access_token(&acc_g3).await.unwrap(), None);

    // 8. Corrupt JSONB payload error paths for from_row_json across every reader
    for (kind, key) in [
        ("client", "bad-client"),
        ("consent", "bad-consent"),
        ("code", "bad-code"),
        ("access", "bad-access"),
        ("refresh", "bad-refresh"),
    ] {
        sqlx::query(
            "INSERT INTO dara_mcp_oauth_state (kind, record_key, grant_id, payload, expires_at) \
             VALUES ($1, $2, NULL, '123'::jsonb, now() + interval '1 hour')",
        )
        .bind(kind)
        .bind(key)
        .execute(store.pool())
        .await
        .unwrap();
    }
    assert!(store
        .get_client(&ClientId::from("bad-client"))
        .await
        .is_err());
    assert!(store
        .get_consent(&TokenHash::from_hex("bad-consent"))
        .await
        .is_err());
    assert!(store
        .take_consent(&TokenHash::from_hex("bad-consent"))
        .await
        .is_err());
    assert!(store
        .consume_code(&TokenHash::from_hex("bad-code"))
        .await
        .is_err());
    assert!(store
        .get_access_token(&TokenHash::from_hex("bad-access"))
        .await
        .is_err());
    assert!(store
        .rotate_refresh(RefreshRotationRequest {
            refresh_hash: &TokenHash::from_hex("bad-refresh"),
            expected_client_id: &client_id,
            expected_resource: "https://mcp.example.test/mcp",
            requested_scopes: None,
            new_access_hash: &acc_miss,
            access_ttl_secs: 300,
            new_refresh_hash: &ref_miss,
            refresh_ttl_secs: 600,
        })
        .await
        .is_err());
    assert!(store
        .revoke_by_token(&client_id, &TokenHash::from_hex("bad-access"))
        .await
        .is_err());

    // 9. Mid-transaction SQL error paths using temporary PL/pgSQL triggers
    let acc_g4 = TokenHash::from_hex("acc-g4");
    let ref_g4 = TokenHash::from_hex("ref-g4");
    store
        .save_token_pair(
            &acc_g4,
            sample_token("client-1", "grant-4", now + 300),
            &ref_g4,
            sample_token("client-1", "grant-4", now + 600),
        )
        .await
        .unwrap();

    sqlx::query(
        "CREATE OR REPLACE FUNCTION dara_fail_op() RETURNS trigger AS $$ \
         BEGIN RAISE EXCEPTION 'simulated trigger failure'; END; $$ LANGUAGE plpgsql",
    )
    .execute(store.pool())
    .await
    .unwrap();

    // BEFORE UPDATE failure hits rotate_refresh UPDATE error & revoke_lineage_tx UPDATE error
    sqlx::query(
        "CREATE TRIGGER dara_fail_update BEFORE UPDATE ON dara_mcp_oauth_state \
         FOR EACH STATEMENT EXECUTE FUNCTION dara_fail_op()",
    )
    .execute(store.pool())
    .await
    .unwrap();
    assert!(store
        .rotate_refresh(RefreshRotationRequest {
            refresh_hash: &ref_g4,
            expected_client_id: &client_id,
            expected_resource: "https://mcp.example.test/mcp",
            requested_scopes: None,
            new_access_hash: &TokenHash::from_hex("acc-g4-u"),
            access_ttl_secs: 300,
            new_refresh_hash: &TokenHash::from_hex("ref-g4-u"),
            refresh_ttl_secs: 600,
        })
        .await
        .is_err());
    assert!(store.revoke_by_token(&client_id, &acc_g4).await.is_err());
    sqlx::query("DROP TRIGGER dara_fail_update ON dara_mcp_oauth_state")
        .execute(store.pool())
        .await
        .unwrap();

    // BEFORE DELETE failure hits rotate_refresh DELETE, replay revoke_lineage_tx, and revoke_by_token
    sqlx::query(
        "CREATE TRIGGER dara_fail_delete BEFORE DELETE ON dara_mcp_oauth_state \
         FOR EACH STATEMENT EXECUTE FUNCTION dara_fail_op()",
    )
    .execute(store.pool())
    .await
    .unwrap();
    assert!(store
        .rotate_refresh(RefreshRotationRequest {
            refresh_hash: &ref_g4,
            expected_client_id: &client_id,
            expected_resource: "https://mcp.example.test/mcp",
            requested_scopes: None,
            new_access_hash: &TokenHash::from_hex("acc-g4-d"),
            access_ttl_secs: 300,
            new_refresh_hash: &TokenHash::from_hex("ref-g4-d"),
            refresh_ttl_secs: 600,
        })
        .await
        .is_err());
    assert!(store
        .rotate_refresh(RefreshRotationRequest {
            refresh_hash: &ref1,
            expected_client_id: &client_id,
            expected_resource: "https://mcp.example.test/mcp",
            requested_scopes: None,
            new_access_hash: &acc_miss,
            access_ttl_secs: 300,
            new_refresh_hash: &ref_miss,
            refresh_ttl_secs: 600,
        })
        .await
        .is_err());
    assert!(store.revoke_by_token(&client_id, &acc_g4).await.is_err());
    sqlx::query("DROP TRIGGER dara_fail_delete ON dara_mcp_oauth_state")
        .execute(store.pool())
        .await
        .unwrap();
    sqlx::query("DROP FUNCTION dara_fail_op()")
        .execute(store.pool())
        .await
        .unwrap();

    // 10. Closed-pool errors cover all pool-level `?` paths
    let closed_pool = pg.pool.clone();
    pg.cleanup().await;
    let closed_store = PostgresOAuthStore::new(closed_pool);
    assert!(closed_store.ensure_schema().await.is_err());
    assert!(closed_store.prune_expired().await.is_err());
    assert!(closed_store
        .save_client(sample_client("c"), 60, 10)
        .await
        .is_err());
    assert!(closed_store.get_client(&client_id).await.is_err());
    assert!(closed_store
        .save_consent(&nonce_hash, sample_consent("c"), 60)
        .await
        .is_err());
    assert!(closed_store.get_consent(&nonce_hash).await.is_err());
    assert!(closed_store.take_consent(&nonce_hash).await.is_err());
    assert!(closed_store
        .save_code(&code_hash, sample_code("c", "g"), 60)
        .await
        .is_err());
    assert!(closed_store.consume_code(&code_hash).await.is_err());
    assert!(closed_store
        .save_token_pair(
            &acc_g4,
            sample_token("c", "g", now + 60),
            &ref_g4,
            sample_token("c", "g", now + 60),
        )
        .await
        .is_err());
    assert!(closed_store
        .rotate_refresh(RefreshRotationRequest {
            refresh_hash: &ref_g4,
            expected_client_id: &client_id,
            expected_resource: "https://mcp.example.test/mcp",
            requested_scopes: None,
            new_access_hash: &acc_miss,
            access_ttl_secs: 60,
            new_refresh_hash: &ref_miss,
            refresh_ttl_secs: 120,
        })
        .await
        .is_err());
    assert!(closed_store.get_access_token(&acc_g4).await.is_err());
    assert!(closed_store
        .revoke_by_token(&client_id, &acc_g4)
        .await
        .is_err());
}
