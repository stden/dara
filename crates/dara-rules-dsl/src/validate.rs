//! Static identifier, bound, tier-table, and expression type checker.

use std::collections::{BTreeMap, HashSet};

use crate::model::{
    Expr, InputSpec, OpCode, RuleDef, RuleSet, RuleValue, RulesError, TableName, TableTier,
    ValueType, VarName, MAX_ARRAY_ITEMS, MAX_SAFE_INTEGER, MIN_SAFE_INTEGER,
};

pub(crate) fn is_valid_ident(name: &str) -> bool {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && name.len() <= 64
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub(crate) fn is_safe_int(value: i64) -> bool {
    (MIN_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&value)
}

pub(crate) fn validate_value(val: &RuleValue) -> Result<(), RulesError> {
    match val {
        RuleValue::Boolean(_) => Ok(()),
        RuleValue::Integer(n) => {
            if is_safe_int(*n) {
                Ok(())
            } else {
                Err(RulesError::Validation(format!(
                    "integer {n} exceeds safe53 range"
                )))
            }
        }
        RuleValue::Integers(items) => {
            if items.len() > MAX_ARRAY_ITEMS {
                return Err(RulesError::Validation(
                    "integer array exceeds MAX_ARRAY_ITEMS".to_string(),
                ));
            }
            if items.iter().all(|&n| is_safe_int(n)) {
                Ok(())
            } else {
                Err(RulesError::Validation(
                    "array item exceeds safe53 range".to_string(),
                ))
            }
        }
    }
}

pub(crate) fn validate_ruleset(doc: &RuleSet) -> Result<(), RulesError> {
    if doc.dsl_version != 1 {
        return Err(RulesError::Validation(format!(
            "unsupported dsl_version {}",
            doc.dsl_version
        )));
    }
    if !is_valid_ident(doc.id.as_str()) {
        return Err(RulesError::Validation(format!(
            "invalid ruleset id '{}'",
            doc.id
        )));
    }
    if doc.rules.is_empty() {
        return Err(RulesError::Validation(
            "ruleset must define at least one rule".to_string(),
        ));
    }

    for (tname, tiers) in &doc.tables {
        if !is_valid_ident(tname.as_str()) {
            return Err(RulesError::Validation(format!(
                "invalid table name '{tname}'"
            )));
        }
        validate_table(tname.as_str(), tiers)?;
    }

    let mut seen_rules = HashSet::new();
    for rule in &doc.rules {
        if !is_valid_ident(rule.id.as_str()) {
            return Err(RulesError::Validation(format!(
                "invalid rule id '{}'",
                rule.id
            )));
        }
        if !seen_rules.insert(rule.id.clone()) {
            return Err(RulesError::Validation(format!(
                "duplicate rule id '{}'",
                rule.id
            )));
        }
        for (iname, spec) in &rule.inputs {
            if !is_valid_ident(iname.as_str()) {
                return Err(RulesError::Validation(format!(
                    "invalid input identifier '{iname}'"
                )));
            }
            validate_input_spec(iname.as_str(), spec)?;
        }
        let _ = infer_expr_type(&rule.expression, &rule.inputs, &doc.tables)?;
    }

    Ok(())
}

fn validate_table(name: &str, tiers: &[TableTier]) -> Result<(), RulesError> {
    if tiers.is_empty() {
        return Err(RulesError::Validation(format!(
            "table '{name}' cannot be empty"
        )));
    }
    let mut prev_min: Option<i64> = None;
    for tier in tiers {
        if !is_safe_int(tier.min_input) || !is_safe_int(tier.value) {
            return Err(RulesError::Validation(format!(
                "table '{name}' tier exceeds safe53 range"
            )));
        }
        if let Some(prev) = prev_min {
            if tier.min_input <= prev {
                return Err(RulesError::Validation(format!(
                    "table '{name}' tiers must be strictly ascending by min_input"
                )));
            }
        }
        prev_min = Some(tier.min_input);
    }
    Ok(())
}

fn validate_input_spec(name: &str, spec: &InputSpec) -> Result<(), RulesError> {
    if let (Some(lo), Some(hi)) = (spec.min, spec.max) {
        if !is_safe_int(lo) || !is_safe_int(hi) || lo > hi {
            return Err(RulesError::Validation(format!(
                "invalid min/max bounds on input '{name}'"
            )));
        }
    }
    if let (Some(lo), Some(hi)) = (spec.min_items, spec.max_items) {
        if lo > hi || hi > MAX_ARRAY_ITEMS {
            return Err(RulesError::Validation(format!(
                "invalid min_items/max_items bounds on input '{name}'"
            )));
        }
    }
    Ok(())
}

pub(crate) fn validate_inputs(
    rule: &RuleDef,
    provided: &BTreeMap<String, RuleValue>,
) -> Result<(), RulesError> {
    if provided.len() != rule.inputs.len() {
        for key in provided.keys() {
            if !rule.inputs.contains_key(key.as_str()) {
                return Err(RulesError::Input(format!("unexpected input '{key}'")));
            }
        }
    }

    for (name, spec) in &rule.inputs {
        let Some(val) = provided.get(name.as_str()) else {
            return Err(RulesError::Input(format!(
                "missing required input '{name}'"
            )));
        };
        validate_value(val)?;
        if val.value_type() != spec.value_type {
            return Err(RulesError::TypeMismatch(format!(
                "input '{name}' expected {:?}, got {:?}",
                spec.value_type,
                val.value_type()
            )));
        }
        match val {
            RuleValue::Integer(n) => {
                if spec.min.is_some_and(|lo| *n < lo) || spec.max.is_some_and(|hi| *n > hi) {
                    return Err(RulesError::Input(format!(
                        "input '{name}' value {n} is out of bounds"
                    )));
                }
            }
            RuleValue::Integers(items) => {
                if spec.min_items.is_some_and(|lo| items.len() < lo)
                    || spec.max_items.is_some_and(|hi| items.len() > hi)
                {
                    return Err(RulesError::Input(format!(
                        "input '{name}' item count {} is out of bounds",
                        items.len()
                    )));
                }
                for &item in items {
                    if spec.min.is_some_and(|lo| item < lo) || spec.max.is_some_and(|hi| item > hi)
                    {
                        return Err(RulesError::Input(format!(
                            "input '{name}' element {item} is out of bounds"
                        )));
                    }
                }
            }
            RuleValue::Boolean(_) => {}
        }
    }
    Ok(())
}

pub(crate) fn infer_expr_type(
    expr: &Expr,
    inputs: &BTreeMap<VarName, InputSpec>,
    tables: &BTreeMap<TableName, Vec<TableTier>>,
) -> Result<ValueType, RulesError> {
    match expr {
        Expr::Literal(val) => {
            validate_value(val)?;
            Ok(val.value_type())
        }
        Expr::Variable { var } => inputs
            .get(var.as_str())
            .map(|s| s.value_type)
            .ok_or_else(|| RulesError::Validation(format!("unknown variable '{var}'"))),
        Expr::TableLookup { op, table, args } => {
            if op != "lookup_tier" {
                return Err(RulesError::Validation(format!(
                    "unsupported table op '{op}'"
                )));
            }
            if !tables.contains_key(table.as_str()) {
                return Err(RulesError::Validation(format!("unknown table '{table}'")));
            }
            if args.len() != 1 {
                return Err(RulesError::Validation(
                    "lookup_tier requires exactly 1 integer argument".to_string(),
                ));
            }
            let arg_ty = infer_expr_type(&args[0], inputs, tables)?;
            if arg_ty != ValueType::Integer {
                return Err(RulesError::TypeMismatch(
                    "lookup_tier argument must be an integer".to_string(),
                ));
            }
            Ok(ValueType::Integer)
        }
        Expr::Operation { op, args } => infer_op_type(op, args, inputs, tables),
    }
}

fn infer_op_type(
    op: &str,
    args: &[Expr],
    inputs: &BTreeMap<VarName, InputSpec>,
    tables: &BTreeMap<TableName, Vec<TableTier>>,
) -> Result<ValueType, RulesError> {
    let tys: Vec<ValueType> = args
        .iter()
        .map(|a| infer_expr_type(a, inputs, tables))
        .collect::<Result<_, _>>()?;

    let parsed: OpCode = op.parse()?;
    match parsed {
        OpCode::Add | OpCode::Multiply | OpCode::Min | OpCode::Max => {
            if !(2..=32).contains(&tys.len()) || tys.iter().any(|&t| t != ValueType::Integer) {
                return Err(RulesError::TypeMismatch(format!(
                    "'{parsed}' requires 2..=32 integer arguments"
                )));
            }
            Ok(ValueType::Integer)
        }
        OpCode::Subtract | OpCode::FloorDivide => {
            if tys != [ValueType::Integer, ValueType::Integer] {
                return Err(RulesError::TypeMismatch(format!(
                    "'{parsed}' requires 2 integer arguments"
                )));
            }
            Ok(ValueType::Integer)
        }
        OpCode::Negate => {
            if tys != [ValueType::Integer] {
                return Err(RulesError::TypeMismatch(
                    "'negate' requires 1 integer argument".to_string(),
                ));
            }
            Ok(ValueType::Integer)
        }
        OpCode::Clamp => {
            if tys != [ValueType::Integer, ValueType::Integer, ValueType::Integer] {
                return Err(RulesError::TypeMismatch(
                    "'clamp' requires 3 integer arguments".to_string(),
                ));
            }
            Ok(ValueType::Integer)
        }
        OpCode::Lt | OpCode::Lte | OpCode::Gt | OpCode::Gte => {
            if tys != [ValueType::Integer, ValueType::Integer] {
                return Err(RulesError::TypeMismatch(format!(
                    "'{parsed}' requires 2 integer arguments"
                )));
            }
            Ok(ValueType::Boolean)
        }
        OpCode::Eq => {
            if tys.len() != 2 || tys[0] != tys[1] {
                return Err(RulesError::TypeMismatch(
                    "'eq' requires 2 arguments of identical type".to_string(),
                ));
            }
            Ok(ValueType::Boolean)
        }
        OpCode::And | OpCode::Or => {
            if !(2..=32).contains(&tys.len()) || tys.iter().any(|&t| t != ValueType::Boolean) {
                return Err(RulesError::TypeMismatch(format!(
                    "'{parsed}' requires 2..=32 boolean arguments"
                )));
            }
            Ok(ValueType::Boolean)
        }
        OpCode::Not => {
            if tys != [ValueType::Boolean] {
                return Err(RulesError::TypeMismatch(
                    "'not' requires 1 boolean argument".to_string(),
                ));
            }
            Ok(ValueType::Boolean)
        }
        OpCode::If => {
            if tys.len() != 3 || tys[0] != ValueType::Boolean || tys[1] != tys[2] {
                return Err(RulesError::TypeMismatch(
                    "'if' requires (boolean, T, T)".to_string(),
                ));
            }
            Ok(tys[1])
        }
        OpCode::Sum => {
            if tys != [ValueType::Integers] {
                return Err(RulesError::TypeMismatch(
                    "'sum' requires 1 integers list argument".to_string(),
                ));
            }
            Ok(ValueType::Integer)
        }
        OpCode::Count => {
            if tys != [ValueType::Integers, ValueType::Integer] {
                return Err(RulesError::TypeMismatch(
                    "'count' requires (integers, integer)".to_string(),
                ));
            }
            Ok(ValueType::Integer)
        }
    }
}
