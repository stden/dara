use std::collections::HashMap;

use dara_config::{
    bool_var_from, optional_var_from, port_from, required_var_from, u64_var_from, ConfigError,
    HttpServerConfig, Port,
};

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
        ("FEATURE_BAD", "maybe"),
        ("TIMEOUT_SECS", "45"),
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
        port_from("PORT_ZERO", 3000, &mut env),
        Err(ConfigError::InvalidPort { .. })
    ));
    assert!(matches!(
        port_from("PORT_BAD", 3000, &mut env),
        Err(ConfigError::InvalidPort { .. })
    ));
    assert_eq!(bool_var_from("FEATURE_ENABLED", false, &mut env), Ok(true));
    assert!(matches!(
        bool_var_from("FEATURE_BAD", false, &mut env),
        Err(ConfigError::InvalidValue { .. })
    ));
    assert_eq!(u64_var_from("TIMEOUT_SECS", 10, &mut env), Ok(45));
}

#[test]
fn http_server_config_precedence_and_ipv6() {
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

    let cfg_zero = HttpServerConfig::from_provider(map_provider(&[("SERVER_ADDR", "127.0.0.1:0")]));
    assert!(matches!(cfg_zero, Err(ConfigError::InvalidAddress { .. })));
}
