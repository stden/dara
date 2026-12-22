#![allow(clippy::unwrap_used, clippy::expect_used)]

use dara_seo::json_ld::{json_ld_nodes, json_ld_types, node_types, parse_block};
use serde_json::{json, Value};

#[test]
fn parse_block_accepts_comment_wrapped_json() {
    let value = parse_block("  <!-- {\"@type\": \"Thing\"} -->  ").unwrap();
    assert_eq!(value, json!({"@type": "Thing"}));
}

#[test]
fn parse_block_rejects_empty_and_invalid_text() {
    assert_eq!(parse_block("   "), None);
    assert_eq!(parse_block("<!-- -->"), None);
    assert_eq!(parse_block("{ broken"), None);
}

#[test]
fn nodes_flatten_arrays_and_graphs() {
    let value = json!([
        {"@type": "Organization"},
        {"@context": "https://schema.org", "@graph": [
            {"@type": "WebSite"},
            {"@graph": [{"@type": "Person", "name": "Alice"}]}
        ]},
        {"@type": "Event", "@graph": [{"@type": "Place"}]},
        "not a node",
        42
    ]);
    let types: Vec<Vec<&str>> = json_ld_nodes(&value).into_iter().map(node_types).collect();
    assert_eq!(
        types,
        [
            vec!["Organization"],
            vec!["WebSite"],
            vec!["Person"],
            vec!["Event"],
            vec!["Place"],
        ]
    );
}

#[test]
fn nodes_stop_at_excessive_nesting() {
    let mut value = json!({"@type": "Thing"});
    for _ in 0..100 {
        value = Value::Array(vec![value]);
    }
    assert!(json_ld_nodes(&value).is_empty());
}

#[test]
fn node_types_accept_strings_and_arrays_only() {
    let types = |value: Value| -> Vec<String> {
        let map = value.as_object().unwrap().clone();
        node_types(&map).into_iter().map(str::to_string).collect()
    };
    assert_eq!(types(json!({"@type": " Product "})), ["Product"]);
    assert!(types(json!({"@type": "  "})).is_empty());
    assert_eq!(
        types(json!({"@type": ["LocalBusiness", "", 7, "Store"]})),
        ["LocalBusiness", "Store"]
    );
    assert!(types(json!({"@type": 7})).is_empty());
    assert!(types(json!({"name": "Acme"})).is_empty());
}

#[test]
fn types_are_distinct_in_first_seen_order() {
    let blocks = [
        json!({"@type": ["Organization", "Brand"]}),
        json!({"@graph": [{"@type": "Organization"}, {"@type": "WebPage"}]}),
    ];
    assert_eq!(json_ld_types(&blocks), ["Organization", "Brand", "WebPage"]);
}
