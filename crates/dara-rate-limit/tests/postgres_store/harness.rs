//! Isolated PostgreSQL for store tests.
//!
//! With `TEST_DATABASE_URL` set, each test gets a fresh schema on that server. Without it, an
//! ephemeral cluster is started from the local `initdb` / `pg_ctl` binaries, so the default run
//! never touches a shared database. This mirrors the `dara-mcp-oauth` Postgres test harness;
//! extract a shared dev-only crate if a third copy is ever needed.

use std::{
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
};

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, PgPool};
use uuid::Uuid;

struct EphemeralCluster {
    pg_ctl: PathBuf,
    dir: PathBuf,
    run_as_postgres: bool,
}

impl Drop for EphemeralCluster {
    fn drop(&mut self) {
        let data_dir = self.dir.join("data");
        let _ = postgres_command(&self.pg_ctl, self.run_as_postgres)
            .arg("-D")
            .arg(&data_dir)
            .args(["-m", "immediate", "stop"])
            .output();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub struct TestPg {
    pub pool: PgPool,
    admin_pool: Option<PgPool>,
    schema: Option<String>,
    _cluster: Option<EphemeralCluster>,
}

impl TestPg {
    pub async fn start() -> Self {
        match std::env::var("TEST_DATABASE_URL") {
            Ok(url) if !url.trim().is_empty() => Self::isolated_schema(url.trim()).await,
            _ => Self::ephemeral_cluster().await,
        }
    }

    /// Open another pool on the same database and schema (a second "replica").
    pub async fn second_pool(&self) -> PgPool {
        let options = self.pool.connect_options();
        let schema = self.schema.clone();
        PgPoolOptions::new()
            .max_connections(4)
            .after_connect(move |conn, _meta| {
                let schema = schema.clone();
                Box::pin(async move {
                    if let Some(schema) = schema {
                        sqlx::query(sqlx::AssertSqlSafe(format!("SET search_path TO {schema}")))
                            .execute(conn)
                            .await?;
                    }
                    Ok(())
                })
            })
            .connect_with((*options).clone())
            .await
            .expect("connect second pool")
    }

    pub async fn cleanup(self) {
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

    async fn isolated_schema(url: &str) -> Self {
        let admin_pool = PgPoolOptions::new()
            .max_connections(2)
            .connect(url)
            .await
            .expect("connect to TEST_DATABASE_URL");
        let schema = format!("dara_rate_limit_test_{}", Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&admin_pool)
            .await
            .expect("create isolated test schema");
        let schema_for_hook = schema.clone();
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .after_connect(move |conn, _meta| {
                let schema = schema_for_hook.clone();
                Box::pin(async move {
                    sqlx::query(sqlx::AssertSqlSafe(format!("SET search_path TO {schema}")))
                        .execute(conn)
                        .await?;
                    Ok(())
                })
            })
            .connect(url)
            .await
            .expect("connect schema-scoped pool");
        Self {
            pool,
            admin_pool: Some(admin_pool),
            schema: Some(schema),
            _cluster: None,
        }
    }

    async fn ephemeral_cluster() -> Self {
        let (initdb, pg_ctl) = find_postgres_binaries();
        let dir = std::env::temp_dir().join(format!("dara-pg-rate-{}", Uuid::new_v4().simple()));
        let data_dir = dir.join("data");
        std::fs::create_dir_all(&dir).expect("create temp pg dir");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
                .expect("chmod 700 temp pg dir");
        }

        let run_as_postgres = Command::new("id")
            .arg("-u")
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim() == "0")
            .unwrap_or(false);
        if run_as_postgres {
            let status = Command::new("chown")
                .args(["-R", "postgres:postgres"])
                .arg(&dir)
                .status()
                .expect("chown temp pg dir to postgres");
            assert!(status.success(), "chown failed");
        }

        let run = |bin: &Path, args: &[String]| {
            let out = postgres_command(bin, run_as_postgres)
                .args(args)
                .output()
                .expect("spawn postgres tool");
            assert!(
                out.status.success(),
                "{} failed: {}",
                bin.display(),
                String::from_utf8_lossy(&out.stderr)
            );
        };
        let data = data_dir.display().to_string();
        run(
            &initdb,
            &[
                "-D".into(),
                data.clone(),
                "-A".into(),
                "trust".into(),
                "-U".into(),
                "postgres".into(),
                "--no-sync".into(),
            ],
        );
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .expect("pick ephemeral port")
            .port();
        run(
            &pg_ctl,
            &[
                "-D".into(),
                data,
                "-l".into(),
                dir.join("pg.log").display().to_string(),
                "-o".into(),
                format!("-F -k {} -h 127.0.0.1 -p {port}", dir.display()),
                "-w".into(),
                "start".into(),
            ],
        );
        let cluster = EphemeralCluster {
            pg_ctl,
            dir,
            run_as_postgres,
        };

        let options = format!("postgres://postgres@127.0.0.1:{port}/postgres")
            .parse::<PgConnectOptions>()
            .expect("parse pg url")
            .disable_statement_logging();
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect_with(options)
            .await
            .expect("connect to ephemeral postgres");
        Self {
            pool,
            admin_pool: None,
            schema: None,
            _cluster: Some(cluster),
        }
    }
}

fn postgres_command(bin: &Path, run_as_postgres: bool) -> Command {
    if !run_as_postgres {
        return Command::new(bin);
    }
    let mut cmd = Command::new("runuser");
    cmd.args(["-u", "postgres", "--"]).arg(bin);
    cmd
}

fn find_postgres_binaries() -> (PathBuf, PathBuf) {
    if let (Some(initdb), Some(pg_ctl)) = (which("initdb"), which("pg_ctl")) {
        return (initdb, pg_ctl);
    }
    let mut versions: Vec<PathBuf> = std::fs::read_dir("/usr/lib/postgresql")
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("bin"))
        .filter(|bin| bin.join("initdb").is_file() && bin.join("pg_ctl").is_file())
        .collect();
    versions.sort();
    let best = versions
        .pop()
        .expect("PostgreSQL initdb/pg_ctl not found in PATH or /usr/lib/postgresql/*/bin");
    (best.join("initdb"), best.join("pg_ctl"))
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}
