# dara-rules-dsl

Bounded, deterministic JSON formula and tier-table DSL with static type checking, embedded test-vector verification, and pure function code generation for **Rust**, **JavaScript (ESM)**, and **Kotlin**.

## Example

```rust
use std::collections::BTreeMap;
use dara_rules_dsl::{RuleSet, RuleValue};

let raw = include_str!("examples/pricing-rules.json");
let ruleset = RuleSet::from_json_str(raw)?;
assert!(ruleset.verify_examples()? >= 4);

let mut inputs = BTreeMap::new();
inputs.insert("seats".to_string(), RuleValue::Integer(25));
inputs.insert("unit_cents".to_string(), RuleValue::Integer(2000));
inputs.insert("annual_plan".to_string(), RuleValue::Boolean(true));

let total = ruleset.evaluate_integer("net_subscription_cents", &inputs)?;
assert_eq!(total, 40000);

let js_module = ruleset.generate_js_esm()?;
assert!(js_module.contains("export function netSubscriptionCents"));
# Ok::<(), dara_rules_dsl::RulesError>(())
```
