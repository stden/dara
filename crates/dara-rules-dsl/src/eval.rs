//! Bounded safe53 deterministic expression evaluator.

use std::collections::BTreeMap;

use crate::{
    model::{Expr, RuleValue, RulesError, TableTier},
    validate::is_safe_int,
};

fn checked_int(value: Option<i64>) -> Result<i64, RulesError> {
    value
        .filter(|&v| is_safe_int(v))
        .ok_or_else(|| RulesError::Arithmetic("integer overflow outside safe53 range".to_string()))
}

fn as_int(val: &RuleValue) -> Result<i64, RulesError> {
    match val {
        RuleValue::Integer(n) => Ok(*n),
        _ => Err(RulesError::TypeMismatch("expected integer".to_string())),
    }
}

fn as_bool(val: &RuleValue) -> Result<bool, RulesError> {
    match val {
        RuleValue::Boolean(b) => Ok(*b),
        _ => Err(RulesError::TypeMismatch("expected boolean".to_string())),
    }
}

fn as_ints(val: &RuleValue) -> Result<&[i64], RulesError> {
    match val {
        RuleValue::Integers(items) => Ok(items),
        _ => Err(RulesError::TypeMismatch(
            "expected integers list".to_string(),
        )),
    }
}

/// Mathematical floor division (`floor(a / b)`) matching Python / Kotlin `floorDiv`.
pub(crate) fn floor_div(lhs: i64, rhs: i64) -> Result<i64, RulesError> {
    if rhs == 0 {
        return Err(RulesError::Arithmetic("division by zero".to_string()));
    }
    let quot = checked_int(lhs.checked_div(rhs))?;
    let rem = lhs % rhs;
    if rem != 0 && (rem < 0) != (rhs < 0) {
        checked_int(quot.checked_sub(1))
    } else {
        Ok(quot)
    }
}

pub(crate) fn eval_expr(
    expr: &Expr,
    inputs: &BTreeMap<String, RuleValue>,
    tables: &BTreeMap<String, Vec<TableTier>>,
) -> Result<RuleValue, RulesError> {
    match expr {
        Expr::Literal(val) => Ok(val.clone()),
        Expr::Variable { var } => inputs
            .get(var)
            .cloned()
            .ok_or_else(|| RulesError::Input(format!("missing variable '{var}'"))),
        Expr::TableLookup { table, args, .. } => {
            let tiers = tables
                .get(table)
                .ok_or_else(|| RulesError::Validation(format!("unknown table '{table}'")))?;
            let probe = as_int(&eval_expr(&args[0], inputs, tables)?)?;
            let matched = tiers
                .iter()
                .rev()
                .find(|tier| probe >= tier.min_input)
                .map_or(0, |tier| tier.value);
            Ok(RuleValue::Integer(matched))
        }
        Expr::Operation { op, args } => eval_op(op, args, inputs, tables),
    }
}

fn eval_op(
    op: &str,
    args: &[Expr],
    inputs: &BTreeMap<String, RuleValue>,
    tables: &BTreeMap<String, Vec<TableTier>>,
) -> Result<RuleValue, RulesError> {
    match op {
        "if" => {
            let cond = as_bool(&eval_expr(&args[0], inputs, tables)?)?;
            if cond {
                eval_expr(&args[1], inputs, tables)
            } else {
                eval_expr(&args[2], inputs, tables)
            }
        }
        "and" => {
            for arg in args {
                if !as_bool(&eval_expr(arg, inputs, tables)?)? {
                    return Ok(RuleValue::Boolean(false));
                }
            }
            Ok(RuleValue::Boolean(true))
        }
        "or" => {
            for arg in args {
                if as_bool(&eval_expr(arg, inputs, tables)?)? {
                    return Ok(RuleValue::Boolean(true));
                }
            }
            Ok(RuleValue::Boolean(false))
        }
        "not" => Ok(RuleValue::Boolean(!as_bool(&eval_expr(
            &args[0], inputs, tables,
        )?)?)),
        "eq" => {
            let left = eval_expr(&args[0], inputs, tables)?;
            let right = eval_expr(&args[1], inputs, tables)?;
            Ok(RuleValue::Boolean(left == right))
        }
        "sum" => {
            let val = eval_expr(&args[0], inputs, tables)?;
            let items = as_ints(&val)?;
            let mut acc = 0i64;
            for &n in items {
                acc = checked_int(acc.checked_add(n))?;
            }
            Ok(RuleValue::Integer(acc))
        }
        "count" => {
            let list_val = eval_expr(&args[0], inputs, tables)?;
            let needle = as_int(&eval_expr(&args[1], inputs, tables)?)?;
            let cnt = as_ints(&list_val)?.iter().filter(|&&x| x == needle).count();
            let cnt_i64 = i64::try_from(cnt)
                .map_err(|_| RulesError::Arithmetic("count overflow".to_string()))?;
            Ok(RuleValue::Integer(cnt_i64))
        }
        _ => {
            let mut nums = Vec::with_capacity(args.len());
            for arg in args {
                nums.push(as_int(&eval_expr(arg, inputs, tables)?)?);
            }
            eval_numeric_op(op, &nums)
        }
    }
}

fn eval_numeric_op(op: &str, nums: &[i64]) -> Result<RuleValue, RulesError> {
    match op {
        "add" => {
            let mut acc = 0i64;
            for &n in nums {
                acc = checked_int(acc.checked_add(n))?;
            }
            Ok(RuleValue::Integer(acc))
        }
        "subtract" => Ok(RuleValue::Integer(checked_int(
            nums[0].checked_sub(nums[1]),
        )?)),
        "multiply" => {
            let mut acc = 1i64;
            for &n in nums {
                acc = checked_int(acc.checked_mul(n))?;
            }
            Ok(RuleValue::Integer(acc))
        }
        "floor_divide" => Ok(RuleValue::Integer(floor_div(nums[0], nums[1])?)),
        "negate" => Ok(RuleValue::Integer(checked_int(nums[0].checked_neg())?)),
        "min" => Ok(RuleValue::Integer(nums.iter().copied().min().unwrap_or(0))),
        "max" => Ok(RuleValue::Integer(nums.iter().copied().max().unwrap_or(0))),
        "clamp" => {
            if nums[1] > nums[2] {
                return Err(RulesError::Arithmetic(
                    "clamp lower bound exceeds upper bound".to_string(),
                ));
            }
            Ok(RuleValue::Integer(nums[0].clamp(nums[1], nums[2])))
        }
        "lt" => Ok(RuleValue::Boolean(nums[0] < nums[1])),
        "lte" => Ok(RuleValue::Boolean(nums[0] <= nums[1])),
        "gt" => Ok(RuleValue::Boolean(nums[0] > nums[1])),
        "gte" => Ok(RuleValue::Boolean(nums[0] >= nums[1])),
        _ => Err(RulesError::Validation(format!("unknown operator '{op}'"))),
    }
}
