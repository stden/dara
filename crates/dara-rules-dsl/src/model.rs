//! AST, schema, value types, and safe-integer bounds for `dara-rules-dsl`.

use std::{borrow::Borrow, collections::BTreeMap, fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum JSON document size accepted by [`RuleSet::from_json_str`] (`1 MiB`).
pub const MAX_JSON_BYTES: usize = 1024 * 1024;
/// Maximum number of items permitted in an `integers` array value.
pub const MAX_ARRAY_ITEMS: usize = 1000;
/// IEEE-754 / ECMAScript `Number.MAX_SAFE_INTEGER` (`2^53 - 1`).
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
/// IEEE-754 / ECMAScript `Number.MIN_SAFE_INTEGER` (`-(2^53 - 1)`).
pub const MIN_SAFE_INTEGER: i64 = -MAX_SAFE_INTEGER;

macro_rules! ident_newtype {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Borrow the underlying identifier string.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                Self(s.to_string())
            }
        }

        impl From<String> for $name {
            fn from(s: String) -> Self {
                Self(s)
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl Borrow<str> for $name {
            fn borrow(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

ident_newtype!(
    RuleId,
    "Validated ruleset or rule identifier (`#[serde(transparent)]`)."
);
ident_newtype!(
    TableName,
    "Validated lookup-table name (`#[serde(transparent)]`)."
);
ident_newtype!(
    VarName,
    "Validated input variable identifier (`#[serde(transparent)]`)."
);

/// Supported pure DSL operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpCode {
    Add,
    Subtract,
    Multiply,
    FloorDivide,
    Negate,
    Min,
    Max,
    Clamp,
    Lt,
    Lte,
    Gt,
    Gte,
    Eq,
    And,
    Or,
    Not,
    If,
    Sum,
    Count,
}

impl OpCode {
    /// Canonical lowercase DSL operator token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Subtract => "subtract",
            Self::Multiply => "multiply",
            Self::FloorDivide => "floor_divide",
            Self::Negate => "negate",
            Self::Min => "min",
            Self::Max => "max",
            Self::Clamp => "clamp",
            Self::Lt => "lt",
            Self::Lte => "lte",
            Self::Gt => "gt",
            Self::Gte => "gte",
            Self::Eq => "eq",
            Self::And => "and",
            Self::Or => "or",
            Self::Not => "not",
            Self::If => "if",
            Self::Sum => "sum",
            Self::Count => "count",
        }
    }
}

impl fmt::Display for OpCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for OpCode {
    type Err = RulesError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "add" => Ok(Self::Add),
            "subtract" => Ok(Self::Subtract),
            "multiply" => Ok(Self::Multiply),
            "floor_divide" => Ok(Self::FloorDivide),
            "negate" => Ok(Self::Negate),
            "min" => Ok(Self::Min),
            "max" => Ok(Self::Max),
            "clamp" => Ok(Self::Clamp),
            "lt" => Ok(Self::Lt),
            "lte" => Ok(Self::Lte),
            "gt" => Ok(Self::Gt),
            "gte" => Ok(Self::Gte),
            "eq" => Ok(Self::Eq),
            "and" => Ok(Self::And),
            "or" => Ok(Self::Or),
            "not" => Ok(Self::Not),
            "if" => Ok(Self::If),
            "sum" => Ok(Self::Sum),
            "count" => Ok(Self::Count),
            _ => Err(RulesError::Validation(format!("unknown operator '{s}'"))),
        }
    }
}

/// Target language for deterministic code generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodegenTarget {
    Rust,
    JsEsm,
    Kotlin { package_name: String },
}

/// Errors returned during parsing, validation, evaluation, or code generation.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RulesError {
    #[error("JSON error: {0}")]
    Json(String),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("unknown rule '{0}'")]
    RuleNotFound(String),
    #[error("input error: {0}")]
    Input(String),
    #[error("type mismatch: {0}")]
    TypeMismatch(String),
    #[error("arithmetic error: {0}")]
    Arithmetic(String),
    #[error("example mismatch in rule '{rule}' (#{index}): expected {expected:?}, got {actual:?}")]
    ExampleFailed {
        rule: String,
        index: usize,
        expected: RuleValue,
        actual: RuleValue,
    },
}

/// Static value types supported by the DSL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValueType {
    Integer,
    Boolean,
    Integers,
}

/// Runtime value accepted as rule input or produced as output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RuleValue {
    Boolean(bool),
    Integer(i64),
    Integers(Vec<i64>),
}

impl RuleValue {
    /// Return the [`ValueType`] of this value.
    #[must_use]
    pub const fn value_type(&self) -> ValueType {
        match self {
            Self::Integer(_) => ValueType::Integer,
            Self::Boolean(_) => ValueType::Boolean,
            Self::Integers(_) => ValueType::Integers,
        }
    }
}

/// Input parameter specification with optional numeric/length bounds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputSpec {
    #[serde(rename = "type")]
    pub value_type: ValueType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_items: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_items: Option<usize>,
}

/// Single threshold row in a deterministic tier lookup table (`input >= min_input -> value`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableTier {
    pub min_input: i64,
    pub value: i64,
}

/// Expression node in a pure deterministic formula.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Expr {
    Variable {
        var: VarName,
    },
    TableLookup {
        op: String,
        table: TableName,
        args: Vec<Expr>,
    },
    Operation {
        op: String,
        args: Vec<Expr>,
    },
    Literal(RuleValue),
}

/// Embedded golden test vector attached to a [`RuleDef`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleExample {
    pub inputs: BTreeMap<String, RuleValue>,
    pub expected: RuleValue,
}

/// Named pure rule definition with typed inputs, expression AST, and golden examples.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleDef {
    pub id: RuleId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub inputs: BTreeMap<VarName, InputSpec>,
    pub expression: Expr,
    #[serde(default)]
    pub examples: Vec<RuleExample>,
}

/// Top-level validated ruleset document (`dsl_version = 1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSet {
    pub dsl_version: u32,
    pub id: RuleId,
    #[serde(default)]
    pub tables: BTreeMap<TableName, Vec<TableTier>>,
    pub rules: Vec<RuleDef>,
}

impl RuleSet {
    /// Parse and statically validate a [`RuleSet`] from a JSON string.
    pub fn from_json_str(raw: &str) -> Result<Self, RulesError> {
        if raw.len() > MAX_JSON_BYTES {
            return Err(RulesError::Validation(
                "document exceeds 1 MiB limit".to_string(),
            ));
        }
        let doc: Self = serde_json::from_str(raw).map_err(|e| RulesError::Json(e.to_string()))?;
        crate::validate::validate_ruleset(&doc)?;
        Ok(doc)
    }

    /// Evaluate `rule_id` against `inputs`.
    pub fn evaluate(
        &self,
        rule_id: &str,
        inputs: &BTreeMap<String, RuleValue>,
    ) -> Result<RuleValue, RulesError> {
        let rule = self
            .rules
            .iter()
            .find(|r| r.id.as_str() == rule_id)
            .ok_or_else(|| RulesError::RuleNotFound(rule_id.to_string()))?;
        crate::validate::validate_inputs(rule, inputs)?;
        crate::eval::eval_expr(&rule.expression, inputs, &self.tables)
    }

    /// Evaluate `rule_id` and unwrap an integer result.
    pub fn evaluate_integer(
        &self,
        rule_id: &str,
        inputs: &BTreeMap<String, RuleValue>,
    ) -> Result<i64, RulesError> {
        match self.evaluate(rule_id, inputs)? {
            RuleValue::Integer(n) => Ok(n),
            other => Err(RulesError::TypeMismatch(format!(
                "expected integer result, got {:?}",
                other.value_type()
            ))),
        }
    }

    /// Run every embedded golden example across all rules, returning the total verified count.
    pub fn verify_examples(&self) -> Result<usize, RulesError> {
        let mut verified = 0usize;
        for rule in &self.rules {
            for (idx, ex) in rule.examples.iter().enumerate() {
                let actual = self.evaluate(rule.id.as_str(), &ex.inputs)?;
                if actual != ex.expected {
                    return Err(RulesError::ExampleFailed {
                        rule: rule.id.to_string(),
                        index: idx + 1,
                        expected: ex.expected.clone(),
                        actual,
                    });
                }
                verified += 1;
            }
        }
        Ok(verified)
    }

    /// Generate standalone pure source code for `target`.
    pub fn generate(&self, target: &CodegenTarget) -> Result<String, RulesError> {
        match target {
            CodegenTarget::Rust => self.generate_rust(),
            CodegenTarget::JsEsm => self.generate_js_esm(),
            CodegenTarget::Kotlin { package_name } => self.generate_kotlin(package_name),
        }
    }

    /// Generate standalone pure Rust functions for this ruleset.
    pub fn generate_rust(&self) -> Result<String, RulesError> {
        crate::codegen::generate_rust(self)
    }

    /// Generate a standalone JavaScript ES Module (`export function ...`) for this ruleset.
    pub fn generate_js_esm(&self) -> Result<String, RulesError> {
        crate::codegen::generate_js_esm(self)
    }

    /// Generate a standalone Kotlin file (`package <pkg>`) for this ruleset.
    pub fn generate_kotlin(&self, package_name: &str) -> Result<String, RulesError> {
        crate::codegen::generate_kotlin(self, package_name)
    }
}
