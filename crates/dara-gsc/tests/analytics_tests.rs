#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use dara_gsc::{
    AggregationType, DataState, Dimension, DimensionFilter, DimensionFilterGroup, FilterOperator,
    GscError, SearchAnalyticsQuery, SearchType, MAX_ROW_LIMIT,
};
use serde_json::{json, Value};
use wiremock::{
    matchers::{body_json, body_partial_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

fn query_path() -> String {
    format!(
        "/webmasters/v3/sites/{}/searchAnalytics/query",
        common::DOMAIN_SEGMENT
    )
}

fn rows(keys: &[&str]) -> Value {
    let rows: Vec<Value> = keys
        .iter()
        .map(|key| json!({ "keys": [key], "clicks": 1, "impressions": 10, "ctr": 0.1, "position": 2.5 }))
        .collect();
    json!({ "rows": rows, "responseAggregationType": "byProperty" })
}

#[tokio::test]
async fn query_serializes_every_option() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(query_path()))
        .and(header("authorization", common::bearer().as_str()))
        .and(body_json(json!({
            "startDate": "2026-11-01",
            "endDate": "2026-11-28",
            "dimensions": ["query", "page", "country", "device", "date", "searchAppearance", "hour"],
            "type": "googleNews",
            "dimensionFilterGroups": [{
                "groupType": "and",
                "filters": [
                    { "dimension": "country", "operator": "equals", "expression": "est" },
                    { "dimension": "query", "operator": "notEquals", "expression": "acme" },
                    { "dimension": "page", "operator": "contains", "expression": "/blog/" },
                    { "dimension": "page", "operator": "notContains", "expression": "/tag/" },
                    { "dimension": "query", "operator": "includingRegex", "expression": "^acme" },
                    { "dimension": "device", "operator": "excludingRegex", "expression": "TABLET" }
                ]
            }],
            "aggregationType": "byPage",
            "rowLimit": 500,
            "startRow": 1000,
            "dataState": "hourly_all"
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "rows": [{ "keys": ["acme widgets", "https://example.com/"], "clicks": 12,
                       "impressions": 340, "ctr": 0.035, "position": 4.2 }],
            "responseAggregationType": "byPage",
            "metadata": { "firstIncompleteDate": "2026-11-27", "firstIncompleteHour": "2026-11-27T10:00:00-08:00" }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let query = SearchAnalyticsQuery::new("2026-11-01", "2026-11-28")
        .dimensions(&[
            Dimension::Query,
            Dimension::Page,
            Dimension::Country,
            Dimension::Device,
            Dimension::Date,
            Dimension::SearchAppearance,
            Dimension::Hour,
        ])
        .search_type(SearchType::GoogleNews)
        .filter_group(DimensionFilterGroup::all_of(vec![
            DimensionFilter::new(Dimension::Country, FilterOperator::Equals, "est"),
            DimensionFilter::new(Dimension::Query, FilterOperator::NotEquals, "acme"),
            DimensionFilter::new(Dimension::Page, FilterOperator::Contains, "/blog/"),
            DimensionFilter::new(Dimension::Page, FilterOperator::NotContains, "/tag/"),
            DimensionFilter::new(Dimension::Query, FilterOperator::IncludingRegex, "^acme"),
            DimensionFilter::new(Dimension::Device, FilterOperator::ExcludingRegex, "TABLET"),
        ]))
        .aggregation_type(AggregationType::ByPage)
        .row_limit(500)
        .start_row(1000)
        .data_state(DataState::HourlyAll);

    let response = common::client(&server)
        .query_search_analytics(&common::site(), &query)
        .await
        .unwrap();
    assert_eq!(response.rows.len(), 1);
    let row = &response.rows[0];
    assert_eq!(row.keys, ["acme widgets", "https://example.com/"]);
    assert_eq!((row.clicks, row.impressions), (12.0, 340.0));
    assert!((row.ctr - 0.035).abs() < f64::EPSILON && (row.position - 4.2).abs() < f64::EPSILON);
    assert_eq!(
        response.response_aggregation_type,
        Some(AggregationType::ByPage)
    );
    let metadata = response.metadata.unwrap();
    assert_eq!(
        metadata.first_incomplete_date.as_deref(),
        Some("2026-11-27")
    );
    assert!(metadata.first_incomplete_hour.is_some());
}

#[tokio::test]
async fn minimal_query_omits_optional_fields_and_tolerates_empty_results() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(query_path()))
        .and(body_json(
            json!({ "startDate": "2026-11-01", "endDate": "2026-11-28" }),
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "responseAggregationType": "byNewsShowcasePanel" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let response = common::client(&server)
        .query_search_analytics(
            &common::site(),
            &SearchAnalyticsQuery::new("2026-11-01", "2026-11-28"),
        )
        .await
        .unwrap();
    assert!(response.rows.is_empty() && response.metadata.is_none());
    assert_eq!(
        response.response_aggregation_type,
        Some(AggregationType::ByNewsShowcasePanel)
    );
}

#[test]
fn query_enums_serialize_to_api_names() {
    let pairs = [
        (serde_json::to_value(SearchType::Web).unwrap(), "web"),
        (serde_json::to_value(SearchType::Image).unwrap(), "image"),
        (serde_json::to_value(SearchType::Video).unwrap(), "video"),
        (serde_json::to_value(SearchType::News).unwrap(), "news"),
        (
            serde_json::to_value(SearchType::Discover).unwrap(),
            "discover",
        ),
        (serde_json::to_value(DataState::Final).unwrap(), "final"),
        (serde_json::to_value(DataState::All).unwrap(), "all"),
        (serde_json::to_value(AggregationType::Auto).unwrap(), "auto"),
        (
            serde_json::to_value(AggregationType::ByProperty).unwrap(),
            "byProperty",
        ),
    ];
    for (value, expected) in pairs {
        assert_eq!(value, json!(expected));
    }
    let unknown: AggregationType = serde_json::from_value(json!("byFutureUnit")).unwrap();
    assert_eq!(unknown, AggregationType::Unknown);
}

#[tokio::test]
async fn query_all_pages_until_a_short_page() {
    let server = MockServer::start().await;
    for (start_row, keys) in [(10, vec!["a", "b"]), (12, vec!["c", "d"]), (14, vec!["e"])] {
        Mock::given(method("POST"))
            .and(path(query_path()))
            .and(body_partial_json(
                json!({ "rowLimit": 2, "startRow": start_row, "dataState": "all" }),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(rows(&keys)))
            .expect(1)
            .mount(&server)
            .await;
    }

    let query = SearchAnalyticsQuery::new("2026-11-01", "2026-11-28")
        .dimensions(&[Dimension::Query])
        .row_limit(2)
        .start_row(10)
        .data_state(DataState::All);
    let all = common::client(&server)
        .query_search_analytics_all(&common::site(), &query)
        .await
        .unwrap();
    let keys: Vec<&str> = all.iter().map(|row| row.keys[0].as_str()).collect();
    assert_eq!(keys, ["a", "b", "c", "d", "e"]);
}

#[tokio::test]
async fn query_all_defaults_to_the_maximum_page_and_stops_on_an_empty_page() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(query_path()))
        .and(body_partial_json(
            json!({ "rowLimit": MAX_ROW_LIMIT, "startRow": 0 }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(1)
        .mount(&server)
        .await;

    let all = common::client(&server)
        .query_search_analytics_all(
            &common::site(),
            &SearchAnalyticsQuery::new("2026-11-01", "2026-11-28"),
        )
        .await
        .unwrap();
    assert!(all.is_empty());
}

#[tokio::test]
async fn query_all_propagates_page_errors() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(query_path()))
        .and(body_partial_json(json!({ "startRow": 0 })))
        .respond_with(ResponseTemplate::new(200).set_body_json(rows(&["a"])))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(query_path()))
        .and(body_partial_json(json!({ "startRow": 1 })))
        .respond_with(ResponseTemplate::new(503).set_body_string("backend unavailable"))
        .mount(&server)
        .await;

    let query = SearchAnalyticsQuery::new("2026-11-01", "2026-11-28").row_limit(1);
    let err = common::client(&server)
        .query_search_analytics_all(&common::site(), &query)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        GscError::Api {
            http_status: 503,
            ..
        }
    ));
}
