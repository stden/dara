//! Search Analytics queries (`searchAnalytics.query`).

use serde::{Deserialize, Serialize};

/// Largest `rowLimit` the API accepts; also the page size used when paging without one.
pub const MAX_ROW_LIMIT: u32 = 25_000;

/// Grouping dimension, also usable in a [`DimensionFilter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Dimension {
    Query,
    Page,
    /// ISO 3166-1 alpha-3 country code.
    Country,
    /// `DESKTOP`, `MOBILE`, or `TABLET`.
    Device,
    /// `YYYY-MM-DD` in Pacific Time.
    Date,
    SearchAppearance,
    /// Hourly buckets; requires [`DataState::HourlyAll`].
    Hour,
}

/// Search surface (`type`); Google defaults to [`SearchType::Web`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SearchType {
    Web,
    Image,
    Video,
    News,
    Discover,
    GoogleNews,
}

/// Data freshness; Google defaults to [`DataState::Final`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataState {
    /// Finalized data only.
    Final,
    /// Include fresh, still-changing data.
    All,
    /// Fresh data grouped by hour.
    HourlyAll,
}

/// How rows are aggregated in the request and in the response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AggregationType {
    Auto,
    ByPage,
    ByProperty,
    ByNewsShowcasePanel,
    /// A response value this crate does not know yet.
    #[serde(other)]
    Unknown,
}

/// Comparison applied by a [`DimensionFilter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FilterOperator {
    Equals,
    NotEquals,
    Contains,
    NotContains,
    /// RE2 regular expression that must match.
    IncludingRegex,
    /// RE2 regular expression that must not match.
    ExcludingRegex,
}

/// How filters in a group combine; the API only supports `and`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GroupType {
    #[default]
    And,
}

/// One `dimension operator expression` condition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DimensionFilter {
    pub dimension: Dimension,
    pub operator: FilterOperator,
    pub expression: String,
}

impl DimensionFilter {
    /// Build a filter such as `country equals "est"`.
    #[must_use]
    pub fn new(
        dimension: Dimension,
        operator: FilterOperator,
        expression: impl Into<String>,
    ) -> Self {
        Self {
            dimension,
            operator,
            expression: expression.into(),
        }
    }
}

/// Filters that must all match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DimensionFilterGroup {
    #[serde(default)]
    pub group_type: GroupType,
    pub filters: Vec<DimensionFilter>,
}

impl DimensionFilterGroup {
    /// Group whose `filters` must all match.
    #[must_use]
    pub fn all_of(filters: Vec<DimensionFilter>) -> Self {
        Self {
            group_type: GroupType::And,
            filters,
        }
    }
}

/// Request body for `searchAnalytics.query`; unset options are omitted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchAnalyticsQuery {
    /// Inclusive start date, `YYYY-MM-DD` (Pacific Time).
    pub start_date: String,
    /// Inclusive end date, `YYYY-MM-DD` (Pacific Time).
    pub end_date: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dimensions: Vec<Dimension>,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub search_type: Option<SearchType>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dimension_filter_groups: Vec<DimensionFilterGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aggregation_type: Option<AggregationType>,
    /// Rows per response, `1..=25000` (Google defaults to 1000).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_limit: Option<u32>,
    /// Zero-based offset of the first row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_row: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_state: Option<DataState>,
}

impl SearchAnalyticsQuery {
    /// Query totals for the inclusive date range.
    #[must_use]
    pub fn new(start_date: impl Into<String>, end_date: impl Into<String>) -> Self {
        Self {
            start_date: start_date.into(),
            end_date: end_date.into(),
            dimensions: Vec::new(),
            search_type: None,
            dimension_filter_groups: Vec::new(),
            aggregation_type: None,
            row_limit: None,
            start_row: None,
            data_state: None,
        }
    }

    /// Group rows by `dimensions`, in order; each row's `keys` follow the same order.
    #[must_use]
    pub fn dimensions(mut self, dimensions: &[Dimension]) -> Self {
        self.dimensions = dimensions.to_vec();
        self
    }

    #[must_use]
    pub fn search_type(mut self, search_type: SearchType) -> Self {
        self.search_type = Some(search_type);
        self
    }

    /// Add a filter group; rows must match every group.
    #[must_use]
    pub fn filter_group(mut self, group: DimensionFilterGroup) -> Self {
        self.dimension_filter_groups.push(group);
        self
    }

    #[must_use]
    pub fn aggregation_type(mut self, aggregation_type: AggregationType) -> Self {
        self.aggregation_type = Some(aggregation_type);
        self
    }

    #[must_use]
    pub fn row_limit(mut self, row_limit: u32) -> Self {
        self.row_limit = Some(row_limit);
        self
    }

    #[must_use]
    pub fn start_row(mut self, start_row: u32) -> Self {
        self.start_row = Some(start_row);
        self
    }

    #[must_use]
    pub fn data_state(mut self, data_state: DataState) -> Self {
        self.data_state = Some(data_state);
        self
    }
}

/// One result row; `keys` holds the requested dimension values in request order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchAnalyticsRow {
    #[serde(default)]
    pub keys: Vec<String>,
    #[serde(default)]
    pub clicks: f64,
    #[serde(default)]
    pub impressions: f64,
    /// Click-through rate in `0.0..=1.0`.
    #[serde(default)]
    pub ctr: f64,
    /// Average position; `1.0` is the top result.
    #[serde(default)]
    pub position: f64,
}

/// Freshness markers returned with [`DataState::All`] or [`DataState::HourlyAll`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchAnalyticsMetadata {
    /// First date whose data may still change.
    pub first_incomplete_date: Option<String>,
    /// First hour whose data may still change.
    pub first_incomplete_hour: Option<String>,
}

/// Response of `searchAnalytics.query`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchAnalyticsResponse {
    #[serde(default)]
    pub rows: Vec<SearchAnalyticsRow>,
    pub response_aggregation_type: Option<AggregationType>,
    pub metadata: Option<SearchAnalyticsMetadata>,
}
