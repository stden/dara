#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{collections::BTreeMap, hint::black_box};

use criterion::{criterion_group, criterion_main, Criterion};
use dara_rules_dsl::{CodegenTarget, RuleSet, RuleValue};

const PRICING_JSON: &str = include_str!("../examples/pricing-rules.json");

fn bench_rules(c: &mut Criterion) {
    let ruleset = RuleSet::from_json_str(PRICING_JSON).unwrap();
    let inputs = BTreeMap::from([
        ("seats".to_string(), RuleValue::Integer(25)),
        ("unit_cents".to_string(), RuleValue::Integer(1000)),
        ("annual_plan".to_string(), RuleValue::Boolean(true)),
    ]);

    c.bench_function("evaluate_pricing_rule", |b| {
        b.iter(|| {
            ruleset
                .evaluate(black_box("net_subscription_cents"), black_box(&inputs))
                .unwrap()
        })
    });
    c.bench_function("codegen_rust_js_kotlin", |b| {
        b.iter(|| {
            let _ = ruleset.generate(&CodegenTarget::Rust).unwrap();
            let _ = ruleset.generate(&CodegenTarget::JsEsm).unwrap();
            ruleset
                .generate(&CodegenTarget::Kotlin {
                    package_name: "com.example.acme".to_string(),
                })
                .unwrap()
        })
    });
}

criterion_group!(benches, bench_rules);
criterion_main!(benches);
