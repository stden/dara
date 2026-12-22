#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_gsc::{
    Dimension, SearchAnalyticsQuery, SearchAnalyticsResponse, SiteUrl, UrlInspectionRequest,
};

fn bench_gsc(c: &mut Criterion) {
    let query = SearchAnalyticsQuery::new("2026-11-01", "2026-11-30")
        .dimensions(&[Dimension::Query, Dimension::Page, Dimension::Country])
        .row_limit(1000);

    c.bench_function("gsc_serialize_search_analytics_query", |b| {
        b.iter(|| serde_json::to_string(black_box(&query)).unwrap())
    });

    let rows: Vec<serde_json::Value> = (0..100)
        .map(|i| {
            serde_json::json!({
                "keys": [format!("query {i}"), format!("https://acme.example.com/p/{i}"), "est"],
                "clicks": i * 3,
                "impressions": i * 40 + 10,
                "ctr": 0.075,
                "position": 4.2
            })
        })
        .collect();
    let payload = serde_json::json!({
        "rows": rows,
        "responseAggregationType": "byPage"
    })
    .to_string();

    c.bench_function("gsc_deserialize_search_analytics_100_rows", |b| {
        b.iter(|| serde_json::from_str::<SearchAnalyticsResponse>(black_box(&payload)).unwrap())
    });

    let inspect_req = UrlInspectionRequest::new(
        SiteUrl::from("sc-domain:acme.example.com"),
        "https://acme.example.com/docs",
    );
    c.bench_function("gsc_serialize_url_inspection_request", |b| {
        b.iter(|| serde_json::to_string(black_box(&inspect_req)).unwrap())
    });
}

criterion_group!(benches, bench_gsc);
criterion_main!(benches);
