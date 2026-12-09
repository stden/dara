#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{collections::HashMap, ffi::OsStr, os::unix::ffi::OsStrExt, sync::Mutex};

use dara_config::{
    api_key, bool_var, bool_var_from, database_url, env::env_lookup, load_dotenv, optional_var,
    optional_var_from, optional_var_or, port, port_from, redis_url, required_var,
    required_var_from, u64_var, u64_var_from, BindHost, ConfigError, HttpServerConfig, Port,
};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn map_provider(
    entries: &[(&str, &str)],
) -> impl FnMut(&str) -> Result<Option<String>, ConfigError> {
    let map: HashMap<String, String> = entries
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    move |key: &str| Ok(map.get(key).cloned())
}

#[test]
fn required_and_optional_vars_validate_cleanly() {
    let mut env = map_provider(&[
        ("DATABASE_URL", "postgres://alice@localhost:5432/acme"),
        ("EMPTY_VAR", ""),
    ]);

    assert_eq!(
        required_var_from("DATABASE_URL", &mut env),
        Ok("postgres://alice@localhost:5432/acme".to_string())
    );
    assert_eq!(
        required_var_from("MISSING", &mut env),
        Err(ConfigError::MissingVar("MISSING".to_string()))
    );
    assert_eq!(
        required_var_from("EMPTY_VAR", &mut env),
        Err(ConfigError::MissingVar("EMPTY_VAR".to_string()))
    );
    assert_eq!(optional_var_from("EMPTY_VAR", &mut env), Ok(None));
}

#[test]
fn port_and_typed_parsers_reject_invalid_inputs() {
    let mut env = map_provider(&[
        ("PORT_OK", "8080"),
        ("PORT_ZERO", "0"),
        ("PORT_BAD", "99999"),
        ("FEATURE_ENABLED", "true"),
        ("FEATURE_DISABLED", "off"),
        ("FEATURE_BAD", "maybe"),
        ("TIMEOUT_SECS", "45"),
        ("TIMEOUT_BAD", "abc"),
    ]);

    assert_eq!(
        port_from("PORT_OK", 3000, &mut env).map(Port::get),
        Ok(8080)
    );
    assert_eq!(
        port_from("PORT_UNSET", 3000, &mut env).map(Port::get),
        Ok(3000)
    );
    assert!(matches!(
        port_from("PORT_UNSET", 0, &mut env),
        Err(ConfigError::InvalidPort { .. })
    ));
    assert!(matches!(
        port_from("PORT_ZERO", 3000, &mut env),
        Err(ConfigError::InvalidPort { .. })
    ));
    assert!(matches!(
        port_from("PORT_BAD", 3000, &mut env),
        Err(ConfigError::InvalidPort { .. })
    ));
    assert_eq!(bool_var_from("FEATURE_ENABLED", false, &mut env), Ok(true));
    assert_eq!(bool_var_from("FEATURE_DISABLED", true, &mut env), Ok(false));
    assert!(bool_var_from("FEATURE_UNSET", true, &mut env).unwrap());
    assert!(matches!(
        bool_var_from("FEATURE_BAD", false, &mut env),
        Err(ConfigError::InvalidValue { .. })
    ));
    assert_eq!(u64_var_from("TIMEOUT_SECS", 10, &mut env), Ok(45));
    assert_eq!(u64_var_from("TIMEOUT_UNSET", 10, &mut env), Ok(10));
    assert!(matches!(
        u64_var_from("TIMEOUT_BAD", 10, &mut env),
        Err(ConfigError::InvalidValue { .. })
    ));
}

#[test]
fn http_server_config_precedence_ipv6_and_errors() {
    let default_port = Port::default();
    assert_eq!(default_port.to_string(), "3000");
    assert_eq!(u16::from(default_port), 3000);
    assert_eq!(HttpServerConfig::default().address(), "0.0.0.0:3000");
    assert_eq!(
        HttpServerConfig::try_new("127.0.0.1", 8081)
            .unwrap()
            .address(),
        "127.0.0.1:8081"
    );

    let cfg_default = HttpServerConfig::from_provider(map_provider(&[]));
    assert_eq!(
        cfg_default.as_ref().map(HttpServerConfig::address),
        Ok("0.0.0.0:3000".to_string())
    );

    let cfg_server_addr = HttpServerConfig::from_provider(map_provider(&[
        ("SERVER_ADDR", "127.0.0.1:9090"),
        ("LISTEN_ADDR", "127.0.0.1:7070"),
        ("PORT", "4000"),
    ]));
    assert_eq!(
        cfg_server_addr.as_ref().map(HttpServerConfig::address),
        Ok("127.0.0.1:9090".to_string())
    );

    let cfg_ipv6 = HttpServerConfig::from_provider(map_provider(&[("LISTEN_ADDR", "[::1]:8443")]));
    assert_eq!(
        cfg_ipv6.as_ref().map(HttpServerConfig::address),
        Ok("[::1]:8443".to_string())
    );

    let cfg_bare_ipv6 = HttpServerConfig::try_new("::1", 8443).unwrap();
    assert_eq!(cfg_bare_ipv6.address(), "[::1]:8443");

    let cfg_hostname =
        HttpServerConfig::from_provider(map_provider(&[("SERVER_ADDR", "api.example.test:9000")]));
    assert_eq!(
        cfg_hostname.as_ref().map(HttpServerConfig::address),
        Ok("api.example.test:9000".to_string())
    );

    let parsed_host: BindHost = "[::1]".parse().unwrap();
    assert_eq!(parsed_host.as_str(), "::1");
    assert_eq!(parsed_host.as_ref(), "::1");
    assert!(parsed_host.is_ipv6());
    assert!(matches!(
        BindHost::try_new("   "),
        Err(ConfigError::InvalidValue { .. })
    ));
    let cfg_explicit_host = HttpServerConfig::from_provider(map_provider(&[("HOST", "127.0.0.1")]));
    assert_eq!(cfg_explicit_host.unwrap().address(), "127.0.0.1:3000");

    for bad in [
        "127.0.0.1:0",
        "no_colon_here",
        ":8080",
        "api.example.test:notaport",
        "api.example.test:0",
    ] {
        let res = HttpServerConfig::from_provider(map_provider(&[("SERVER_ADDR", bad)]));
        assert!(matches!(res, Err(ConfigError::InvalidAddress { .. })));
    }
}

#[test]
fn real_env_wrappers_and_invalid_unicode_behave_cleanly() {
    let _guard = ENV_LOCK.lock().unwrap();
    load_dotenv();

    std::env::set_var("DATABASE_URL", "postgres://alice@127.0.0.1:5432/acme");
    std::env::set_var("REDIS_URL", "redis://127.0.0.1:6379");
    std::env::set_var("DARA_CFG_TEST_KEY", "synthetic-secret");
    std::env::set_var("DARA_CFG_TEST_PORT", "4321");
    std::env::set_var("DARA_CFG_TEST_BOOL", "yes");
    std::env::set_var("DARA_CFG_TEST_U64", "99");
    std::env::set_var("SERVER_ADDR", "127.0.0.1:8088");
    std::env::set_var("DARA_CFG_BAD_UTF8", OsStr::from_bytes(&[0xff, 0xfe]));

    assert_eq!(
        database_url().unwrap(),
        "postgres://alice@127.0.0.1:5432/acme"
    );
    assert_eq!(
        redis_url().unwrap().as_deref(),
        Some("redis://127.0.0.1:6379")
    );
    assert_eq!(api_key("DARA_CFG_TEST_KEY").unwrap(), "synthetic-secret");
    assert_eq!(
        required_var("DARA_CFG_TEST_KEY").unwrap(),
        "synthetic-secret"
    );
    assert_eq!(
        optional_var("DARA_CFG_TEST_KEY").unwrap().as_deref(),
        Some("synthetic-secret")
    );
    assert_eq!(
        optional_var_or("DARA_CFG_MISSING_OR", "fallback").unwrap(),
        "fallback"
    );
    assert_eq!(port("DARA_CFG_TEST_PORT", 3000).unwrap().get(), 4321);
    assert!(bool_var("DARA_CFG_TEST_BOOL", false).unwrap());
    assert_eq!(u64_var("DARA_CFG_TEST_U64", 1).unwrap(), 99);
    assert_eq!(
        HttpServerConfig::from_env().unwrap().address(),
        "127.0.0.1:8088"
    );
    assert_eq!(
        env_lookup("DARA_CFG_BAD_UTF8"),
        Err(ConfigError::InvalidUnicode("DARA_CFG_BAD_UTF8".to_string()))
    );

    assert_eq!(
        optional_var_or("DARA_CFG_BAD_UTF8", "fallback"),
        Err(ConfigError::InvalidUnicode("DARA_CFG_BAD_UTF8".to_string()))
    );

    for k in [
        "DATABASE_URL",
        "REDIS_URL",
        "DARA_CFG_TEST_KEY",
        "DARA_CFG_TEST_PORT",
        "DARA_CFG_TEST_BOOL",
        "DARA_CFG_TEST_U64",
        "SERVER_ADDR",
        "DARA_CFG_BAD_UTF8",
    ] {
        std::env::remove_var(k);
    }
}

#[test]
fn env_and_http_config_propagate_provider_errors_and_invalid_try_new() {
    let err_on = |target: &'static str| {
        move |key: &str| -> Result<Option<String>, ConfigError> {
            if key == target {
                Err(ConfigError::InvalidUnicode(key.to_string()))
            } else {
                Ok(None)
            }
        }
    };

    assert!(required_var_from("K", err_on("K")).is_err());
    assert!(optional_var_from("K", err_on("K")).is_err());
    assert!(port_from("K", 8080, err_on("K")).is_err());
    assert!(bool_var_from("K", true, err_on("K")).is_err());
    assert!(u64_var_from("K", 1, err_on("K")).is_err());

    assert!(HttpServerConfig::try_new("", 8080).is_err());
    assert!(HttpServerConfig::try_new("127.0.0.1", 0).is_err());

    for bad_key in ["SERVER_ADDR", "LISTEN_ADDR", "HOST", "PORT"] {
        assert!(HttpServerConfig::from_provider(err_on(bad_key)).is_err());
    }
    assert!(HttpServerConfig::from_provider(map_provider(&[("HOST", "   ")])).is_err());
}
