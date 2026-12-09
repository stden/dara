#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use dara_rules_dsl::{RuleSet, RuleValue, RulesError};

const PRICING_JSON: &str = include_str!("../examples/pricing-rules.json");

#[test]
fn pricing_rules_validate_examples_and_bounds() {
    let ruleset = RuleSet::from_json_str(PRICING_JSON).unwrap();
    let count = ruleset.verify_examples().unwrap();
    assert_eq!(count, 8);

    let mut bad_inputs = BTreeMap::new();
    bad_inputs.insert("seats".to_string(), RuleValue::Integer(0));
    bad_inputs.insert("annual_plan".to_string(), RuleValue::Boolean(true));
    let err = ruleset
        .evaluate("effective_discount_bps", &bad_inputs)
        .unwrap_err();
    assert!(matches!(err, RulesError::Input(_)));
}

#[test]
fn codegen_produces_valid_rust_js_esm_and_kotlin() {
    let ruleset = RuleSet::from_json_str(PRICING_JSON).unwrap();

    let rust_src = ruleset.generate_rust().unwrap();
    assert!(rust_src.contains("pub fn net_subscription_cents("));
    assert!(rust_src.contains("fn lookup_volume_discount_bps(probe: i64) -> i64"));

    let js_src = ruleset.generate_js_esm().unwrap();
    assert!(js_src.contains("export function netSubscriptionCents("));
    assert!(js_src.contains("export function enterpriseSlaEligible("));

    let kt_src = ruleset.generate_kotlin("com.example.acme.pricing").unwrap();
    assert!(kt_src.contains("package com.example.acme.pricing"));
    assert!(kt_src.contains("object AcmePricingRules"));
    assert!(kt_src.contains("fun netSubscriptionCents("));
}

#[test]
fn rejects_ill_typed_or_non_ascending_rulesets() {
    let bad_types = r#"{
        "dsl_version": 1,
        "id": "broken",
        "rules": [{
            "id": "bad_add",
            "inputs": { "flag": { "type": "boolean" } },
            "expression": { "op": "add", "args": [{ "var": "flag" }, 1] }
        }]
    }"#;
    assert!(matches!(
        RuleSet::from_json_str(bad_types),
        Err(RulesError::TypeMismatch(_))
    ));

    let bad_table = r#"{
        "dsl_version": 1,
        "id": "broken_tiers",
        "tables": {
            "tiers": [
                { "min_input": 10, "value": 1 },
                { "min_input": 5, "value": 2 }
            ]
        },
        "rules": [{
            "id": "r",
            "inputs": { "x": { "type": "integer" } },
            "expression": { "op": "lookup_tier", "table": "tiers", "args": [{ "var": "x" }] }
        }]
    }"#;
    assert!(matches!(
        RuleSet::from_json_str(bad_table),
        Err(RulesError::Validation(_))
    ));
}
