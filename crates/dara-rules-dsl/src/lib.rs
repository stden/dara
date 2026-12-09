#![forbid(unsafe_code)]
//! Deterministic JSON formula and lookup-table DSL with static type validation,
//! built-in example verification, and Rust / JavaScript (ESM) / Kotlin codegen.

pub mod codegen;
pub mod eval;
pub mod model;
pub mod validate;

pub use codegen::{generate_js_esm, generate_kotlin, generate_rust};
pub use model::{
    Expr, InputSpec, RuleDef, RuleExample, RuleSet, RuleValue, RulesError, TableTier, ValueType,
    MAX_ARRAY_ITEMS, MAX_JSON_BYTES, MAX_SAFE_INTEGER, MIN_SAFE_INTEGER,
};
