//! JSON-LD block parsing and node/type flattening.

use std::collections::HashSet;

use serde_json::{Map, Value};

/// Arrays and `@graph` levels followed by [`json_ld_nodes`].
const MAX_NESTING: usize = 32;

/// Parses the text of one `<script type="application/ld+json">` element.
///
/// An HTML comment wrapper (`<!-- ... -->`) is tolerated. Returns `None` for
/// empty or invalid JSON.
#[must_use]
pub fn parse_block(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    let unwrapped = trimmed
        .strip_prefix("<!--")
        .and_then(|inner| inner.strip_suffix("-->"))
        .unwrap_or(trimmed);
    serde_json::from_str(unwrapped.trim()).ok()
}

/// Returns the JSON-LD nodes of `value`: objects found directly, inside
/// arrays, or inside `@graph`. An object holding only a `@graph` (no `@type`)
/// is a wrapper, not a node. Property values are not traversed.
///
/// ```
/// use dara_seo::json_ld::{json_ld_nodes, node_types};
///
/// let value = serde_json::json!({
///     "@context": "https://schema.org",
///     "@graph": [{"@type": "Organization"}, {"@type": "WebSite"}]
/// });
/// let types: Vec<Vec<&str>> = json_ld_nodes(&value).into_iter().map(node_types).collect();
/// assert_eq!(types, [["Organization"], ["WebSite"]]);
/// ```
#[must_use]
pub fn json_ld_nodes(value: &Value) -> Vec<&Map<String, Value>> {
    let mut nodes = Vec::new();
    collect_nodes(value, 0, &mut nodes);
    nodes
}

fn collect_nodes<'a>(value: &'a Value, depth: usize, nodes: &mut Vec<&'a Map<String, Value>>) {
    if depth > MAX_NESTING {
        return;
    }
    match value {
        Value::Array(items) => {
            for item in items {
                collect_nodes(item, depth + 1, nodes);
            }
        }
        Value::Object(map) => {
            let graph = map.get("@graph");
            if graph.is_none() || map.contains_key("@type") {
                nodes.push(map);
            }
            if let Some(graph) = graph {
                collect_nodes(graph, depth + 1, nodes);
            }
        }
        _ => {}
    }
}

/// Returns the trimmed, non-empty `@type` names of one node.
#[must_use]
pub fn node_types(node: &Map<String, Value>) -> Vec<&str> {
    match node.get("@type") {
        Some(Value::String(name)) => non_empty(name).into_iter().collect(),
        Some(Value::Array(names)) => names
            .iter()
            .filter_map(Value::as_str)
            .filter_map(non_empty)
            .collect(),
        _ => Vec::new(),
    }
}

fn non_empty(name: &str) -> Option<&str> {
    let trimmed = name.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// Returns the distinct `@type` names of every node of every block, in
/// first-seen order.
#[must_use]
pub fn json_ld_types(blocks: &[Value]) -> Vec<String> {
    let mut seen = HashSet::new();
    blocks
        .iter()
        .flat_map(json_ld_nodes)
        .flat_map(node_types)
        .filter(|name| seen.insert(*name))
        .map(str::to_string)
        .collect()
}
