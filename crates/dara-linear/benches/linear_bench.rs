#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_linear::{
    IssueConnection, IssueCreateInput, IssuePriority, IssueUpdateInput, StateId, TeamId,
};

fn bench_linear(c: &mut Criterion) {
    let nodes: Vec<serde_json::Value> = (0..50)
        .map(|i| {
            serde_json::json!({
                "id": format!("issue-{i}"),
                "identifier": format!("ACME-{i}"),
                "title": format!("Benchmark task #{i}"),
                "description": "Synthetic issue body for JSON deserialization benchmarking.",
                "priority": 2,
                "url": format!("https://linear.app/acme/issue/ACME-{i}"),
                "state": {
                    "id": "state-1",
                    "name": "In Progress",
                    "type": "started"
                },
                "assignee": {
                    "id": "user-1",
                    "name": "Ada Lovelace",
                    "email": "ada@example.test"
                },
                "team": {
                    "id": "team-1",
                    "key": "ACME",
                    "name": "Acme Core"
                }
            })
        })
        .collect();
    let payload = serde_json::json!({
        "nodes": nodes,
        "pageInfo": {
            "hasNextPage": true,
            "endCursor": "cursor-50"
        }
    })
    .to_string();

    c.bench_function("linear_deserialize_issue_connection_50", |b| {
        b.iter(|| serde_json::from_str::<IssueConnection>(black_box(&payload)).unwrap())
    });

    let create = IssueCreateInput::new(TeamId::from("team-1"), "Benchmark issue creation")
        .with_description("Synthetic description")
        .with_priority(IssuePriority::Urgent);
    c.bench_function("linear_serialize_issue_create_input", |b| {
        b.iter(|| serde_json::to_string(black_box(&create)).unwrap())
    });

    let update = IssueUpdateInput {
        title: Some("Updated benchmark title".to_string()),
        description: Some("Updated synthetic body".to_string()),
        state_id: Some(StateId::from("state-2")),
        priority: Some(IssuePriority::High),
    };
    c.bench_function("linear_serialize_issue_update_input", |b| {
        b.iter(|| serde_json::to_string(black_box(&update)).unwrap())
    });
}

criterion_group!(benches, bench_linear);
criterion_main!(benches);
