#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{borrow::Borrow, collections::BTreeMap, process::Command};

use dara_rules_dsl::{
    CodegenTarget, Expr, InputSpec, OpCode, RuleDef, RuleId, RuleSet, RuleValue, RulesError,
    TableName, TableTier, ValueType, VarName, MAX_ARRAY_ITEMS, MAX_JSON_BYTES, MAX_SAFE_INTEGER,
    MIN_SAFE_INTEGER,
};

const PRICING_JSON: &str = include_str!("../examples/pricing-rules.json");

fn assert_err_display(err: &RulesError) {
    assert!(!err.to_string().is_empty());
    assert!(!format!("{err:?}").is_empty());
}

fn minimal_ruleset(rule_id: &str, inputs: BTreeMap<VarName, InputSpec>, expr: Expr) -> RuleSet {
    RuleSet {
        dsl_version: 1,
        id: RuleId::from("test_suite"),
        tables: BTreeMap::from([(
            TableName::from("discounts"),
            vec![
                TableTier {
                    min_input: 10,
                    value: 100,
                },
                TableTier {
                    min_input: 50,
                    value: 500,
                },
            ],
        )]),
        rules: vec![RuleDef {
            id: RuleId::from(rule_id),
            description: Some("synthetic".to_string()),
            inputs,
            expression: expr,
            examples: vec![],
        }],
    }
}

#[test]
fn newtypes_opcode_enum_and_pricing_examples_work() {
    let rid_a = RuleId::from("alpha");
    let rid_b = RuleId::from("alpha".to_string());
    assert_eq!(rid_a, rid_b);
    assert_eq!(rid_a.as_str(), "alpha");
    assert_eq!(rid_a.as_ref(), "alpha");
    assert_eq!(<RuleId as Borrow<str>>::borrow(&rid_a), "alpha");
    assert_eq!(rid_a.to_string(), "alpha");

    let tn = TableName::from("tiers".to_string());
    assert_eq!(TableName::from("tiers"), tn);
    assert_eq!(tn.as_str(), "tiers");
    assert_eq!(tn.as_ref(), "tiers");
    assert_eq!(<TableName as Borrow<str>>::borrow(&tn), "tiers");
    assert_eq!(tn.to_string(), "tiers");

    let vn = VarName::from("seats".to_string());
    assert_eq!(VarName::from("seats"), vn);
    assert_eq!(vn.as_str(), "seats");
    assert_eq!(vn.as_ref(), "seats");
    assert_eq!(<VarName as Borrow<str>>::borrow(&vn), "seats");
    assert_eq!(vn.to_string(), "seats");

    for token in [
        "add",
        "subtract",
        "multiply",
        "floor_divide",
        "negate",
        "min",
        "max",
        "clamp",
        "lt",
        "lte",
        "gt",
        "gte",
        "eq",
        "and",
        "or",
        "not",
        "if",
        "sum",
        "count",
    ] {
        let parsed: OpCode = token.parse().unwrap();
        assert_eq!(parsed.as_str(), token);
        assert_eq!(parsed.to_string(), token);
    }
    assert_err_display(&"nope".parse::<OpCode>().unwrap_err());

    let ruleset = RuleSet::from_json_str(PRICING_JSON).unwrap();
    assert_eq!(ruleset.verify_examples().unwrap(), 8);
    assert!(ruleset.generate_rust().unwrap().contains("-> bool"));

    // Trigger RuleValue::Integers::value_type() & evaluate_integer success/error
    assert_eq!(
        RuleValue::Integers(vec![1, 2]).value_type(),
        ValueType::Integers
    );
    let mut bad_inputs = BTreeMap::new();
    bad_inputs.insert("seats".to_string(), RuleValue::Integer(0));
    bad_inputs.insert("annual_plan".to_string(), RuleValue::Boolean(true));
    assert_err_display(
        &ruleset
            .evaluate("effective_discount_bps", &bad_inputs)
            .unwrap_err(),
    );
    assert_err_display(
        &ruleset
            .evaluate_integer(
                "enterprise_sla_eligible",
                &BTreeMap::from([
                    ("seats".to_string(), RuleValue::Integer(25)),
                    ("annual_plan".to_string(), RuleValue::Boolean(true)),
                ]),
            )
            .unwrap_err(),
    );
    assert_err_display(
        &ruleset
            .evaluate("missing_rule", &BTreeMap::new())
            .unwrap_err(),
    );
}

#[test]
fn validation_covers_all_document_and_type_error_branches() {
    let huge = "a".repeat(MAX_JSON_BYTES + 1);
    assert_err_display(&RuleSet::from_json_str(&huge).unwrap_err());
    assert_err_display(&RuleSet::from_json_str("{not-json").unwrap_err());

    let invalid_cases = [
        // bad dsl_version
        r#"{"dsl_version":2,"id":"ok","rules":[{"id":"r","inputs":{},"expression":1}]}"#,
        // empty ident & uppercase ident & >64 chars
        r#"{"dsl_version":1,"id":"","rules":[{"id":"r","inputs":{},"expression":1}]}"#,
        r#"{"dsl_version":1,"id":"BadId","rules":[{"id":"r","inputs":{},"expression":1}]}"#,
        // empty rules
        r#"{"dsl_version":1,"id":"ok","rules":[]}"#,
        // invalid table name, empty table, out-of-range table tier, non-ascending table
        r#"{"dsl_version":1,"id":"ok","tables":{"Bad":[]},"rules":[{"id":"r","inputs":{},"expression":1}]}"#,
        r#"{"dsl_version":1,"id":"ok","tables":{"t":[]},"rules":[{"id":"r","inputs":{},"expression":1}]}"#,
        r#"{"dsl_version":1,"id":"ok","tables":{"t":[{"min_input":9999999999999999,"value":1}]},"rules":[{"id":"r","inputs":{},"expression":1}]}"#,
        r#"{"dsl_version":1,"id":"ok","tables":{"t":[{"min_input":10,"value":1},{"min_input":5,"value":2}]},"rules":[{"id":"r","inputs":{},"expression":1}]}"#,
        // invalid rule id, duplicate rule id, invalid input ident
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"1bad","inputs":{},"expression":1}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":1},{"id":"r","inputs":{},"expression":2}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{"Bad":{"type":"integer"}},"expression":1}]}"#,
        // invalid min/max and min_items/max_items
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{"x":{"type":"integer","min":10,"max":5}},"expression":{"var":"x"}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{"x":{"type":"integers","min_items":5,"max_items":2}},"expression":{"op":"sum","args":[{"var":"x"}]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{"x":{"type":"integers","min_items":0,"max_items":9999}},"expression":{"op":"sum","args":[{"var":"x"}]}}]}"#,
        // unknown var, literal unsafe int, huge array literal, unsafe array item literal
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"var":"missing"}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":9007199254740992}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":[1,9007199254740992]}]}"#,
        // table lookup errors: bad table op, unknown table, wrong arg count, wrong arg type
        r#"{"dsl_version":1,"id":"ok","tables":{"t":[{"min_input":1,"value":1}]},"rules":[{"id":"r","inputs":{"x":{"type":"integer"}},"expression":{"op":"other","table":"t","args":[{"var":"x"}]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{"x":{"type":"integer"}},"expression":{"op":"lookup_tier","table":"missing","args":[{"var":"x"}]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","tables":{"t":[{"min_input":1,"value":1}]},"rules":[{"id":"r","inputs":{"x":{"type":"integer"}},"expression":{"op":"lookup_tier","table":"t","args":[{"var":"x"},1]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","tables":{"t":[{"min_input":1,"value":1}]},"rules":[{"id":"r","inputs":{"b":{"type":"boolean"}},"expression":{"op":"lookup_tier","table":"t","args":[{"var":"b"}]}}]}"#,
        // op arity & type mismatches + unknown op
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"op":"add","args":[1]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"op":"subtract","args":[1]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"op":"negate","args":[true]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"op":"clamp","args":[1,2]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"op":"lt","args":[true,false]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"op":"eq","args":[1,true]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"op":"and","args":[true]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"op":"not","args":[1]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"op":"if","args":[true,1,false]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"op":"sum","args":[1]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"op":"count","args":[1,2]}}]}"#,
        r#"{"dsl_version":1,"id":"ok","rules":[{"id":"r","inputs":{},"expression":{"op":"unknown_op","args":[1]}}]}"#,
    ];

    for raw in invalid_cases {
        assert_err_display(&RuleSet::from_json_str(raw).unwrap_err());
    }

    // Valid min_items/max_items + nested op arg validation failure (hits validate.rs lines 147 & 259)
    assert!(RuleSet::from_json_str(
        r#"{"dsl_version":1,"id":"valid_bounds","rules":[{"id":"r","inputs":{"xs":{"type":"integers","min_items":1,"max_items":3}},"expression":{"op":"sum","args":[{"var":"xs"}]}}]}"#
    ).is_ok());
    assert_err_display(&RuleSet::from_json_str(
        r#"{"dsl_version":1,"id":"nested_err","rules":[{"id":"r","inputs":{},"expression":{"op":"add","args":[{"var":"missing"},1]}}]}"#
    ).unwrap_err());

    // Literal array exceeding MAX_ARRAY_ITEMS
    let big_arr: Vec<i64> = vec![1; MAX_ARRAY_ITEMS + 1];
    let big_json = serde_json::json!({
        "dsl_version": 1,
        "id": "big",
        "rules": [{"id": "r", "inputs": {}, "expression": big_arr}]
    })
    .to_string();
    assert_err_display(&RuleSet::from_json_str(&big_json).unwrap_err());
}

#[test]
fn evaluator_covers_all_operators_runtime_errors_and_overflows() {
    let inputs_spec = BTreeMap::from([
        (
            VarName::from("n"),
            InputSpec {
                value_type: ValueType::Integer,
                min: Some(-10_000_000_000_000_000),
                max: Some(10_000_000_000_000_000),
                min_items: None,
                max_items: None,
            },
        ),
        (
            VarName::from("xs"),
            InputSpec {
                value_type: ValueType::Integers,
                min: Some(0),
                max: Some(100),
                min_items: Some(1),
                max_items: Some(3),
            },
        ),
        (
            VarName::from("flag"),
            InputSpec {
                value_type: ValueType::Boolean,
                min: None,
                max: None,
                min_items: None,
                max_items: None,
            },
        ),
    ]);

    // Check validate_inputs edge failures
    let rs_inputs = minimal_ruleset("r", inputs_spec, Expr::Literal(RuleValue::Integer(1)));
    assert_err_display(
        &rs_inputs
            .evaluate(
                "r",
                &BTreeMap::from([("extra".to_string(), RuleValue::Integer(1))]),
            )
            .unwrap_err(),
    );
    assert_err_display(
        &rs_inputs
            .evaluate(
                "r",
                &BTreeMap::from([("n".to_string(), RuleValue::Integer(1))]),
            )
            .unwrap_err(),
    );
    assert_err_display(&rs_inputs.evaluate("r", &BTreeMap::new()).unwrap_err());
    assert_err_display(
        &rs_inputs
            .evaluate(
                "r",
                &BTreeMap::from([
                    ("n".to_string(), RuleValue::Boolean(true)),
                    ("xs".to_string(), RuleValue::Integers(vec![1])),
                    ("flag".to_string(), RuleValue::Boolean(true)),
                ]),
            )
            .unwrap_err(),
    );
    assert_err_display(
        &rs_inputs
            .evaluate(
                "r",
                &BTreeMap::from([
                    ("n".to_string(), RuleValue::Integer(1)),
                    ("xs".to_string(), RuleValue::Integers(vec![])),
                    ("flag".to_string(), RuleValue::Boolean(true)),
                ]),
            )
            .unwrap_err(),
    );
    assert_err_display(
        &rs_inputs
            .evaluate(
                "r",
                &BTreeMap::from([
                    ("n".to_string(), RuleValue::Integer(1)),
                    ("xs".to_string(), RuleValue::Integers(vec![101])),
                    ("flag".to_string(), RuleValue::Boolean(true)),
                ]),
            )
            .unwrap_err(),
    );

    // Build comprehensive ruleset covering EVERY operator and edge branch
    let mega_json = serde_json::json!({
        "dsl_version": 1,
        "id": "mega_suite",
        "tables": {
            "discounts": [
                {"min_input": 10, "value": 100},
                {"min_input": 50, "value": 500}
            ]
        },
        "rules": [
            {
                "id": "compute_all",
                "inputs": {
                    "a": {"type": "integer"},
                    "b": {"type": "integer"},
                    "xs": {"type": "integers"},
                    "flag": {"type": "boolean"}
                },
                "expression": {
                    "op": "if",
                    "args": [
                        {
                            "op": "and",
                            "args": [
                                {"var": "flag"},
                                {"op": "or", "args": [
                                    {"op": "lt", "args": [{"var": "a"}, {"var": "b"}]},
                                    {"op": "lte", "args": [{"var": "a"}, {"var": "b"}]}
                                ]},
                                {"op": "not", "args": [{"op": "gt", "args": [{"var": "a"}, 999999]}]},
                                {"op": "gte", "args": [{"var": "b"}, 0]},
                                {"op": "eq", "args": [{"var": "flag"}, true]}
                            ]
                        },
                        {
                            "op": "add",
                            "args": [
                                {"op": "subtract", "args": [
                                    {"op": "multiply", "args": [{"var": "a"}, 2]},
                                    {"op": "negate", "args": [-3]}
                                ]},
                                {"op": "floor_divide", "args": [-7, 2]},
                                {"op": "clamp", "args": [{"var": "b"}, 0, 100]},
                                {"op": "min", "args": [10, 20, {"var": "a"}]},
                                {"op": "max", "args": [1, 2, {"var": "b"}]},
                                {"op": "sum", "args": [{"var": "xs"}]},
                                {"op": "count", "args": [{"var": "xs"}, 5]},
                                {"op": "lookup_tier", "table": "discounts", "args": [{"var": "a"}]},
                                {"op": "lookup_tier", "table": "discounts", "args": [1]}
                            ]
                        },
                        0
                    ]
                },
                "examples": [
                    {
                        "inputs": {"a": 10, "b": 15, "xs": [5, 5, 2], "flag": true},
                        "expected": 167
                    },
                    {
                        "inputs": {"a": 10, "b": 10, "xs": [1], "flag": true},
                        "expected": 144
                    },
                    {
                        "inputs": {"a": 5, "b": 10, "xs": [1], "flag": false},
                        "expected": 0
                    }
                ]
            },
            {
                "id": "const_literal_list",
                "inputs": {},
                "expression": [1, 2, 3]
            }
        ]
    })
    .to_string();

    let mega = RuleSet::from_json_str(&mega_json).unwrap();
    // Test false branches for `or` / `and` / `sum` / runtime ops
    assert_eq!(mega.verify_examples().unwrap(), 3);
    assert_eq!(
        mega.evaluate_integer(
            "compute_all",
            &BTreeMap::from([
                ("a".to_string(), RuleValue::Integer(10)),
                ("b".to_string(), RuleValue::Integer(15)),
                ("xs".to_string(), RuleValue::Integers(vec![5, 5, 2])),
                ("flag".to_string(), RuleValue::Boolean(true)),
            ]),
        )
        .unwrap(),
        167
    );
    // Cover short-circuit `or` returning false (a > b and !(a <= b)) and positive exact floor_divide
    let or_false_rs = RuleSet::from_json_str(
        &serde_json::json!({
            "dsl_version": 1,
            "id": "logic",
            "rules": [{
                "id": "or_check",
                "inputs": {"x": {"type": "integer"}},
                "expression": {"op": "or", "args": [{"op": "lt", "args": [{"var": "x"}, 0]}, false]}
            }]
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(
        or_false_rs
            .evaluate(
                "or_check",
                &BTreeMap::from([("x".to_string(), RuleValue::Integer(5))])
            )
            .unwrap(),
        RuleValue::Boolean(false)
    );

    // Codegen across Rust, JsEsm, Kotlin via CodegenTarget & execute generated JS ESM in Node
    let rust_src = mega.generate(&CodegenTarget::Rust).unwrap();
    assert!(rust_src.contains("pub fn compute_all("));
    assert!(rust_src.contains("pub fn const_literal_list() -> Vec<i64>"));
    let js_src = mega.generate(&CodegenTarget::JsEsm).unwrap();
    let kt_src = mega
        .generate(&CodegenTarget::Kotlin {
            package_name: "com.example.acme".to_string(),
        })
        .unwrap();
    assert!(kt_src.contains("object MegaSuiteRules"));
    assert!(kt_src.contains("fun computeAll("));

    let node_script = format!(
        "{js_src}\nconst res = computeAll({{ a: 10, b: 15, xs: [5, 5, 2], flag: true }});\nif (res !== 167) process.exit(1);\nif (computeAll({{ a: 15, b: 10, xs: [5], flag: false }}) !== 0) process.exit(2);\n"
    );
    let node_status = Command::new("node")
        .arg("--input-type=module")
        .arg("-e")
        .arg(&node_script)
        .status()
        .unwrap();
    assert!(node_status.success());

    // Example failure branch
    let mut bad_ex = mega.clone();
    bad_ex.rules[1].examples.push(dara_rules_dsl::RuleExample {
        inputs: BTreeMap::new(),
        expected: RuleValue::Integer(99),
    });
    assert_err_display(&bad_ex.verify_examples().unwrap_err());

    // Direct error cases on eval_expr & Arithmetic bounds
    let div_zero = minimal_ruleset(
        "dz",
        BTreeMap::new(),
        Expr::Operation {
            op: "floor_divide".to_string(),
            args: vec![
                Expr::Literal(RuleValue::Integer(10)),
                Expr::Literal(RuleValue::Integer(0)),
            ],
        },
    );
    assert_err_display(&div_zero.evaluate("dz", &BTreeMap::new()).unwrap_err());

    let bad_clamp = minimal_ruleset(
        "cl",
        BTreeMap::new(),
        Expr::Operation {
            op: "clamp".to_string(),
            args: vec![
                Expr::Literal(RuleValue::Integer(5)),
                Expr::Literal(RuleValue::Integer(10)),
                Expr::Literal(RuleValue::Integer(1)),
            ],
        },
    );
    assert_err_display(&bad_clamp.evaluate("cl", &BTreeMap::new()).unwrap_err());

    let overflow_add = minimal_ruleset(
        "ov",
        BTreeMap::new(),
        Expr::Operation {
            op: "add".to_string(),
            args: vec![
                Expr::Literal(RuleValue::Integer(MAX_SAFE_INTEGER)),
                Expr::Literal(RuleValue::Integer(1)),
            ],
        },
    );
    assert_err_display(&overflow_add.evaluate("ov", &BTreeMap::new()).unwrap_err());

    let overflow_sum = minimal_ruleset(
        "ov_sum",
        BTreeMap::new(),
        Expr::Operation {
            op: "sum".to_string(),
            args: vec![Expr::Literal(RuleValue::Integers(vec![
                MAX_SAFE_INTEGER,
                1,
            ]))],
        },
    );
    assert_err_display(
        &overflow_sum
            .evaluate("ov_sum", &BTreeMap::new())
            .unwrap_err(),
    );

    // Direct eval_expr & codegen error paths for unvalidated hand-constructed RuleSet
    let empty_id_rs = RuleSet {
        dsl_version: 1,
        id: RuleId::from(""),
        tables: BTreeMap::new(),
        rules: vec![],
    };
    assert!(empty_id_rs
        .generate_kotlin("com.example")
        .unwrap()
        .contains("object Rules"));

    // Type mismatch during direct unvalidated eval
    let bad_if = minimal_ruleset(
        "bif",
        BTreeMap::new(),
        Expr::Operation {
            op: "if".to_string(),
            args: vec![
                Expr::Literal(RuleValue::Integer(1)),
                Expr::Literal(RuleValue::Integer(2)),
                Expr::Literal(RuleValue::Integer(3)),
            ],
        },
    );
    assert_err_display(&bad_if.evaluate("bif", &BTreeMap::new()).unwrap_err());

    let bad_sum = minimal_ruleset(
        "bsum",
        BTreeMap::new(),
        Expr::Operation {
            op: "sum".to_string(),
            args: vec![Expr::Literal(RuleValue::Integer(1))],
        },
    );
    assert_err_display(&bad_sum.evaluate("bsum", &BTreeMap::new()).unwrap_err());

    let bad_num = minimal_ruleset(
        "bnum",
        BTreeMap::new(),
        Expr::Operation {
            op: "add".to_string(),
            args: vec![
                Expr::Literal(RuleValue::Boolean(true)),
                Expr::Literal(RuleValue::Integer(1)),
            ],
        },
    );
    assert_err_display(&bad_num.evaluate("bnum", &BTreeMap::new()).unwrap_err());

    let missing_var = RuleSet {
        dsl_version: 1,
        id: RuleId::from("mv"),
        tables: BTreeMap::new(),
        rules: vec![RuleDef {
            id: RuleId::from("r"),
            description: None,
            inputs: BTreeMap::new(),
            expression: Expr::Variable {
                var: VarName::from("ghost"),
            },
            examples: vec![],
        }],
    };
    assert_err_display(&missing_var.evaluate("r", &BTreeMap::new()).unwrap_err());

    let missing_tbl = minimal_ruleset(
        "mt",
        BTreeMap::new(),
        Expr::TableLookup {
            op: "lookup_tier".to_string(),
            table: TableName::from("nope"),
            args: vec![Expr::Literal(RuleValue::Integer(1))],
        },
    );
    assert_err_display(&missing_tbl.evaluate("mt", &BTreeMap::new()).unwrap_err());

    // Test MIN_SAFE_INTEGER constant usage cleanly
    assert_eq!(MIN_SAFE_INTEGER, -MAX_SAFE_INTEGER);

    // Codegen error on unknown op (unvalidated hand-built AST)
    let bad_op_rs = minimal_ruleset(
        "bo",
        BTreeMap::new(),
        Expr::Operation {
            op: "bogus".to_string(),
            args: vec![],
        },
    );
    assert_err_display(&bad_op_rs.generate_rust().unwrap_err());
    assert_err_display(&bad_op_rs.generate_js_esm().unwrap_err());
    assert_err_display(&bad_op_rs.generate_kotlin("com.example").unwrap_err());
}

#[test]
fn eval_validate_model_and_codegen_cover_remaining_error_regions() {
    let empty_inputs = BTreeMap::new();
    let ghost = Expr::Variable {
        var: VarName::from("ghost"),
    };

    // Eval helper to run arbitrary hand-built Expr cleanly
    let eval_expr = |expr: Expr| {
        let rs = minimal_ruleset("r", BTreeMap::new(), expr);
        rs.evaluate("r", &empty_inputs)
    };

    // 1. Arithmetic overflows (floor_divide i64::MIN / -1, subtract, multiply, negate)
    assert!(eval_expr(Expr::Operation {
        op: "floor_divide".into(),
        args: vec![
            Expr::Literal(RuleValue::Integer(i64::MIN)),
            Expr::Literal(RuleValue::Integer(-1)),
        ],
    })
    .is_err());
    assert!(eval_expr(Expr::Operation {
        op: "subtract".into(),
        args: vec![
            Expr::Literal(RuleValue::Integer(i64::MIN)),
            Expr::Literal(RuleValue::Integer(1)),
        ],
    })
    .is_err());
    assert!(eval_expr(Expr::Operation {
        op: "multiply".into(),
        args: vec![
            Expr::Literal(RuleValue::Integer(i64::MAX)),
            Expr::Literal(RuleValue::Integer(2)),
        ],
    })
    .is_err());
    assert!(eval_expr(Expr::Operation {
        op: "negate".into(),
        args: vec![Expr::Literal(RuleValue::Integer(i64::MIN))],
    })
    .is_err());

    // 2. Error propagation inside every Expr variant & OpCode
    assert!(eval_expr(Expr::TableLookup {
        op: "lookup_tier".into(),
        table: TableName::from("discounts"),
        args: vec![ghost.clone()],
    })
    .is_err());
    assert!(eval_expr(Expr::TableLookup {
        op: "lookup_tier".into(),
        table: TableName::from("discounts"),
        args: vec![Expr::Literal(RuleValue::Boolean(true))],
    })
    .is_err());

    for (op, args) in [
        ("bogus", vec![]),
        (
            "if",
            vec![
                ghost.clone(),
                Expr::Literal(RuleValue::Integer(1)),
                Expr::Literal(RuleValue::Integer(2)),
            ],
        ),
        ("and", vec![ghost.clone()]),
        (
            "and",
            vec![
                Expr::Literal(RuleValue::Boolean(true)),
                Expr::Literal(RuleValue::Integer(1)),
            ],
        ),
        ("or", vec![ghost.clone()]),
        (
            "or",
            vec![
                Expr::Literal(RuleValue::Boolean(false)),
                Expr::Literal(RuleValue::Integer(1)),
            ],
        ),
        ("not", vec![ghost.clone()]),
        ("not", vec![Expr::Literal(RuleValue::Integer(1))]),
        (
            "eq",
            vec![ghost.clone(), Expr::Literal(RuleValue::Integer(1))],
        ),
        (
            "eq",
            vec![Expr::Literal(RuleValue::Integer(1)), ghost.clone()],
        ),
        ("sum", vec![ghost.clone()]),
        (
            "count",
            vec![ghost.clone(), Expr::Literal(RuleValue::Integer(1))],
        ),
        (
            "count",
            vec![Expr::Literal(RuleValue::Integers(vec![1])), ghost.clone()],
        ),
        (
            "count",
            vec![
                Expr::Literal(RuleValue::Integers(vec![1])),
                Expr::Literal(RuleValue::Boolean(true)),
            ],
        ),
        (
            "count",
            vec![
                Expr::Literal(RuleValue::Integer(1)),
                Expr::Literal(RuleValue::Integer(1)),
            ],
        ),
        (
            "add",
            vec![ghost.clone(), Expr::Literal(RuleValue::Integer(1))],
        ),
        (
            "subtract",
            vec![ghost.clone(), Expr::Literal(RuleValue::Integer(1))],
        ),
        (
            "multiply",
            vec![ghost.clone(), Expr::Literal(RuleValue::Integer(1))],
        ),
        (
            "floor_divide",
            vec![ghost.clone(), Expr::Literal(RuleValue::Integer(1))],
        ),
        ("negate", vec![ghost.clone()]),
        (
            "min",
            vec![ghost.clone(), Expr::Literal(RuleValue::Integer(1))],
        ),
        (
            "max",
            vec![ghost.clone(), Expr::Literal(RuleValue::Integer(1))],
        ),
        (
            "clamp",
            vec![
                ghost.clone(),
                Expr::Literal(RuleValue::Integer(0)),
                Expr::Literal(RuleValue::Integer(10)),
            ],
        ),
        (
            "lt",
            vec![ghost.clone(), Expr::Literal(RuleValue::Integer(1))],
        ),
        (
            "lte",
            vec![ghost.clone(), Expr::Literal(RuleValue::Integer(1))],
        ),
        (
            "gt",
            vec![ghost.clone(), Expr::Literal(RuleValue::Integer(1))],
        ),
        (
            "gte",
            vec![ghost.clone(), Expr::Literal(RuleValue::Integer(1))],
        ),
    ] {
        assert!(eval_expr(Expr::Operation {
            op: op.to_string(),
            args,
        })
        .is_err());
    }

    // 3. model::evaluate_integer & model::verify_examples evaluation failure
    let ghost_rs = minimal_ruleset("r", BTreeMap::new(), ghost.clone());
    assert!(ghost_rs.evaluate_integer("r", &empty_inputs).is_err());

    let mut bad_example_rs = minimal_ruleset("r", BTreeMap::new(), ghost.clone());
    bad_example_rs.rules[0]
        .examples
        .push(dara_rules_dsl::RuleExample {
            inputs: BTreeMap::new(),
            expected: RuleValue::Integer(0),
        });
    assert!(bad_example_rs.verify_examples().is_err());

    // 4. validate::validate_inputs out-of-range integer & validate::infer_expr_type nested lookup error
    let int_inputs = BTreeMap::from([(
        VarName::from("qty"),
        InputSpec {
            value_type: ValueType::Integer,
            min: None,
            max: None,
            min_items: None,
            max_items: None,
        },
    )]);
    let ok_rs = minimal_ruleset(
        "r",
        int_inputs,
        Expr::Variable {
            var: VarName::from("qty"),
        },
    );
    let oversized_input =
        BTreeMap::from([("qty".to_string(), RuleValue::Integer(MAX_SAFE_INTEGER + 1))]);
    assert!(ok_rs.evaluate("r", &oversized_input).is_err());

    let bad_lookup_validate = minimal_ruleset(
        "r",
        BTreeMap::new(),
        Expr::TableLookup {
            op: "lookup_tier".into(),
            table: TableName::from("discounts"),
            args: vec![ghost],
        },
    );
    assert!(bad_lookup_validate.generate_rust().is_err());

    // 5. generate_js_esm nested lookup/op error propagation
    let nested_js_err = minimal_ruleset(
        "r",
        BTreeMap::new(),
        Expr::TableLookup {
            op: "lookup_tier".into(),
            table: TableName::from("discounts"),
            args: vec![Expr::Operation {
                op: "add".into(),
                args: vec![Expr::Operation {
                    op: "bogus".into(),
                    args: vec![],
                }],
            }],
        },
    );
    assert!(nested_js_err.generate_js_esm().is_err());

    // 6. generate_rust & generate_kotlin nested op and unknown var error propagation
    let nested_bogus_expr = Expr::TableLookup {
        op: "lookup_tier".to_string(),
        table: TableName::from("discounts"),
        args: vec![Expr::Operation {
            op: "add".to_string(),
            args: vec![Expr::Operation {
                op: "bogus".to_string(),
                args: vec![Expr::Variable {
                    var: VarName::from("qty"),
                }],
            }],
        }],
    };
    let bogus_rs = minimal_ruleset("bad_op", BTreeMap::new(), nested_bogus_expr);
    assert!(bogus_rs.generate_rust().is_err());
    assert!(bogus_rs.generate_js_esm().is_err());
    assert!(bogus_rs.generate_kotlin("com.example.rules").is_err());

    let unknown_var_rs = minimal_ruleset(
        "bad_var",
        BTreeMap::new(),
        Expr::Variable {
            var: VarName::from("missing"),
        },
    );
    assert!(unknown_var_rs.generate_rust().is_err());
    assert!(unknown_var_rs.generate_kotlin("com.example.rules").is_err());
}
