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
