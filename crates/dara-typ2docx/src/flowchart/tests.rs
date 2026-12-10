use super::*;

fn rect(id: &str, col: f64, row: f64) -> FlowchartNode {
    FlowchartNode {
        id: id.into(),
        label: id.to_uppercase(),
        shape: FlowchartShape::Rect,
        col,
        row,
        w: 1.0,
        h: 1.0,
    }
}

#[test]
fn emit_minimal_two_nodes_one_edge() {
    let spec = FlowchartSpec {
        nodes: vec![rect("a", 0.0, 0.0), rect("b", 0.0, 1.0)],
        edges: vec![FlowchartEdge {
            from: "a".into(),
            to: "b".into(),
            label: None,
        }],
        cell_w_cm: 4.0,
        cell_h_cm: 1.6,
    };
    let (xml, used) = emit_flowchart_paragraph(&spec, 100);
    assert_eq!(used, 4);
    assert!(xml.contains("Flowchart 100"));
    assert!(xml.contains("Node 101"));
    assert!(xml.contains("Node 102"));
    assert!(xml.contains("Edge 103"));
    assert!(xml.contains("straightConnector1"));
    assert!(xml.contains("prst=\"rect\""));
}

#[test]
fn endpoints_pick_vertical_when_dy_dominant() {
    let from = NodeBox {
        id: "a".into(),
        label: String::new(),
        shape: FlowchartShape::Rect,
        x: 0,
        y: 0,
        cx: 1_440_000,
        cy: 576_000,
    };
    let to = NodeBox {
        id: "b".into(),
        label: String::new(),
        shape: FlowchartShape::Rect,
        x: 0,
        y: 1_440_000,
        cx: 1_440_000,
        cy: 576_000,
    };
    let (x1, y1, x2, y2) = edge_endpoints(&from, &to);
    assert_eq!(y1, 576_000);
    assert_eq!(y2, 1_440_000);
    assert_eq!(x1, 720_000);
    assert_eq!(x2, 720_000);
}

#[test]
fn endpoints_pick_horizontal_when_dx_dominant() {
    let from = NodeBox {
        id: "a".into(),
        label: String::new(),
        shape: FlowchartShape::Rect,
        x: 0,
        y: 0,
        cx: 1_440_000,
        cy: 576_000,
    };
    let to = NodeBox {
        id: "b".into(),
        label: String::new(),
        shape: FlowchartShape::Rect,
        x: 5_000_000,
        y: 0,
        cx: 1_440_000,
        cy: 576_000,
    };
    let (x1, _, x2, _) = edge_endpoints(&from, &to);
    assert_eq!(x1, 1_440_000);
    assert_eq!(x2, 5_000_000);
}

#[test]
fn shape_aliases_resolve() {
    assert_eq!(
        FlowchartShape::parse_alias("ромб"),
        Some(FlowchartShape::Rhombus)
    );
    assert_eq!(
        FlowchartShape::parse_alias("ELLIPSE"),
        Some(FlowchartShape::Ellipse)
    );
    assert_eq!(FlowchartShape::parse_alias("foo"), None);
}

#[test]
fn metadata_parser_handles_english_keys_errors_edges_and_xml_escaping() {
    use typst::foundations::{Array, Dict, Label, Value};
    use typst::utils::PicoStr;

    // Non-dict returns None
    assert!(flowchart_from_metadata_value(&Value::Int(1)).is_none());

    // Wrong kind returns None
    let mut wrong_kind = Dict::new();
    wrong_kind.insert("kind".into(), Value::Str("other".into()));
    assert!(flowchart_from_metadata_value(&Value::Dict(wrong_kind)).is_none());

    // Non-array nodes returns None
    let mut bad_nodes = Dict::new();
    bad_nodes.insert("kind".into(), Value::Str(KIND_FLOWCHART.into()));
    bad_nodes.insert("nodes".into(), Value::Int(5));
    assert!(flowchart_from_metadata_value(&Value::Dict(bad_nodes)).is_none());

    // Full English schema with label, float coords, Label id, non-dict entries, invalid edge endpoints, and non-array edges
    let mut node_a = Dict::new();
    node_a.insert(
        "id".into(),
        Value::Label(Label::new(PicoStr::intern("n1")).expect("label")),
    );
    node_a.insert("label".into(), Value::Str("A & <B> \"C\" 'D'".into()));
    node_a.insert("shape".into(), Value::Str("diamond".into()));
    node_a.insert("col".into(), Value::Float(2.0));
    node_a.insert("row".into(), Value::Float(2.0));
    node_a.insert("w".into(), Value::Int(2));
    node_a.insert("h".into(), Value::Int(1));

    let mut node_b = Dict::new();
    node_b.insert("id".into(), Value::Str("n2".into()));
    node_b.insert("label".into(), Value::Int(123)); // triggers non-str/non-label branch
    node_b.insert("col".into(), Value::Str("bad".into())); // triggers non-num branch
    node_b.insert("row".into(), Value::Float(0.0));

    let mut edge_ok = Dict::new();
    edge_ok.insert("from".into(), Value::Str("n1".into()));
    edge_ok.insert("to".into(), Value::Str("n2".into()));
    edge_ok.insert("label".into(), Value::Str("Yes".into()));

    let mut edge_no_from = Dict::new();
    edge_no_from.insert("to".into(), Value::Str("n2".into()));

    let mut edge_no_to = Dict::new();
    edge_no_to.insert("from".into(), Value::Str("n1".into()));

    let mut edge_missing_src = Dict::new();
    edge_missing_src.insert("from".into(), Value::Str("ghost1".into()));
    edge_missing_src.insert("to".into(), Value::Str("n2".into()));

    let mut edge_missing_dst = Dict::new();
    edge_missing_dst.insert("from".into(), Value::Str("n1".into()));
    edge_missing_dst.insert("to".into(), Value::Str("ghost2".into()));

    let mut node_missing_id = Dict::new();
    node_missing_id.insert("label".into(), Value::Str("NoId".into()));
    let mut bad_nodes_root = Dict::new();
    bad_nodes_root.insert("kind".into(), Value::Str(KIND_FLOWCHART.into()));
    bad_nodes_root.insert(
        "nodes".into(),
        Value::Array(Array::from_iter([Value::Dict(node_missing_id)])),
    );
    assert!(flowchart_from_metadata_value(&Value::Dict(bad_nodes_root)).is_none());

    let mut root = Dict::new();
    root.insert("kind".into(), Value::Str(KIND_FLOWCHART.into()));
    root.insert(
        "nodes".into(),
        Value::Array(Array::from_iter([
            Value::Int(0), // non-dict skipped
            Value::Dict(node_a),
            Value::Dict(node_b),
        ])),
    );
    root.insert(
        "edges".into(),
        Value::Array(Array::from_iter([
            Value::Int(0), // non-dict skipped
            Value::Dict(edge_no_from),
            Value::Dict(edge_no_to),
            Value::Dict(edge_missing_src),
            Value::Dict(edge_missing_dst),
            Value::Dict(edge_ok),
        ])),
    );
    let spec = flowchart_from_metadata_value(&Value::Dict(root)).expect("spec");
    let (xml, _) = emit_flowchart_paragraph(&spec, 1);
    assert!(xml.contains("&amp; &lt;B&gt; &quot;C&quot; &apos;D&apos;"));
    assert!(xml.contains("Yes"));

    // Upward vertical edge (dy < 0) and leftward horizontal edge (dx < 0)
    let box_right = NodeBox {
        id: "r".into(),
        label: String::new(),
        shape: FlowchartShape::Rect,
        x: 5_000_000,
        y: 2_000_000,
        cx: 1_000_000,
        cy: 500_000,
    };
    let box_top = NodeBox {
        id: "t".into(),
        label: String::new(),
        shape: FlowchartShape::Rect,
        x: 5_000_000,
        y: 0,
        cx: 1_000_000,
        cy: 500_000,
    };
    let box_left = NodeBox {
        id: "l".into(),
        label: String::new(),
        shape: FlowchartShape::Rect,
        x: 0,
        y: 2_000_000,
        cx: 1_000_000,
        cy: 500_000,
    };
    assert_eq!(edge_endpoints(&box_right, &box_top).1, 2_000_000);
    assert_eq!(edge_endpoints(&box_right, &box_left).0, 5_000_000);

    // Non-array edges returns empty edges
    assert!(parse_edges(&Value::Int(42)).is_empty());

    // Missing `nodes` returns None (line 68)
    let mut missing_nodes = Dict::new();
    missing_nodes.insert("kind".into(), Value::Str(KIND_FLOWCHART.into()));
    assert!(flowchart_from_metadata_value(&Value::Dict(missing_nodes)).is_none());

    // Fallback coordinate key `"y"` instead of localized / `"row"` key (line 114)
    let mut node_y = Dict::new();
    node_y.insert("id".into(), Value::Str("ny".into()));
    node_y.insert("y".into(), Value::Float(3.5));
    let mut root_y = Dict::new();
    root_y.insert("kind".into(), Value::Str(KIND_FLOWCHART.into()));
    root_y.insert(
        "nodes".into(),
        Value::Array(Array::from_iter([Value::Dict(node_y)])),
    );
    let spec_y = flowchart_from_metadata_value(&Value::Dict(root_y)).expect("spec_y");
    assert!((spec_y.nodes[0].row - 3.5).abs() < f64::EPSILON);
}
