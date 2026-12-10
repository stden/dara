//! Async Linear GraphQL transport, rate-limit backoff, and typed operations.

use std::time::Duration;

use reqwest::{
    header::{HeaderMap, HeaderValue, AUTHORIZATION},
    StatusCode,
};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Map, Value};
use thiserror::Error;

use crate::models::{
    IssueConnection, IssueCreateInput, IssueFilter, IssueId, IssueUpdateInput, LinearComment,
    LinearIssue, LinearTeam, LinearUser, TeamId, WorkflowState,
};

/// Default Linear GraphQL endpoint.
pub const DEFAULT_LINEAR_GRAPHQL_URL: &str = "https://api.linear.app/graphql";

/// Errors returned by [`LinearClient`].
#[derive(Debug, Error)]
pub enum LinearError {
    #[error("invalid or missing Linear API key (expected non-empty 'lin_api_' prefix)")]
    InvalidApiKey,
    #[error("HTTP transport error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Linear API HTTP {status}: {body}")]
    HttpStatus { status: u16, body: String },
    #[error("Linear GraphQL error: {0}")]
    GraphQl(String),
    #[error("Linear JSON decode error: {0}")]
    Decode(#[from] serde_json::Error),
    #[error("Linear mutation did not succeed")]
    MutationFailed,
}

/// Validated Linear personal API key (`lin_api_...`).
#[derive(Clone)]
pub struct LinearApiKey {
    raw: String,
    header: HeaderValue,
}

impl std::fmt::Debug for LinearApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LinearApiKey([REDACTED])")
    }
}

impl LinearApiKey {
    /// Validate that `raw` starts with `"lin_api_"`, contains further characters,
    /// and is a valid HTTP `Authorization` header value.
    pub fn try_new(raw: impl Into<String>) -> Result<Self, LinearError> {
        Self::try_new_inner(raw.into())
    }

    fn try_new_inner(raw: String) -> Result<Self, LinearError> {
        let trimmed = raw.trim().to_string();
        if trimmed.len() <= 8 || !trimmed.starts_with("lin_api_") {
            return Err(LinearError::InvalidApiKey);
        }
        let header = HeaderValue::from_str(&trimmed).map_err(|_| LinearError::InvalidApiKey)?;
        Ok(Self {
            raw: trimmed,
            header,
        })
    }

    /// Load `LINEAR_API_KEY` from the process environment.
    pub fn from_env() -> Result<Self, LinearError> {
        let raw = std::env::var("LINEAR_API_KEY").map_err(|_| LinearError::InvalidApiKey)?;
        Self::try_new(raw)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.raw
    }
}

/// Typed async GraphQL client for Linear.
#[derive(Clone)]
pub struct LinearClient {
    http: reqwest::Client,
    endpoint: String,
    max_retries: u32,
    retry_delay: Duration,
}

impl LinearClient {
    /// Create a [`LinearClient`] targeting [`DEFAULT_LINEAR_GRAPHQL_URL`].
    pub fn try_new(api_key: LinearApiKey) -> Result<Self, LinearError> {
        Self::with_endpoint(api_key, DEFAULT_LINEAR_GRAPHQL_URL)
    }

    /// Create a [`LinearClient`] targeting a custom GraphQL endpoint (useful for `wiremock`).
    pub fn with_endpoint(
        api_key: LinearApiKey,
        endpoint: impl Into<String>,
    ) -> Result<Self, LinearError> {
        Self::with_endpoint_inner(api_key, endpoint.into())
    }

    fn with_endpoint_inner(api_key: LinearApiKey, endpoint: String) -> Result<Self, LinearError> {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, api_key.header);
        reqwest::Client::builder()
            .default_headers(headers)
            .timeout(Duration::from_secs(30))
            .build()
            .map(|http| Self {
                http,
                endpoint,
                max_retries: 2,
                retry_delay: Duration::from_millis(50),
            })
            .map_err(LinearError::from)
    }

    /// Override the base delay applied before retrying HTTP 429 responses.
    ///
    /// Defaults to `50 ms` (multiplied linearly by attempt number).
    #[must_use]
    pub fn with_retry_delay(mut self, retry_delay: Duration) -> Self {
        self.retry_delay = retry_delay;
        self
    }

    async fn graphql_raw(&self, query: &str, variables: Value) -> Result<Value, LinearError> {
        let payload = json!({ "query": query, "variables": variables });
        let mut attempt = 0u32;

        loop {
            let resp = self.http.post(&self.endpoint).json(&payload).send().await?;
            if resp.status() == StatusCode::TOO_MANY_REQUESTS && attempt < self.max_retries {
                attempt += 1;
                tokio::time::sleep(self.retry_delay * attempt).await;
                continue;
            }
            if !resp.status().is_success() {
                let status = resp.status().as_u16();
                let body = resp.text().await.unwrap_or_default();
                return Err(LinearError::HttpStatus { status, body });
            }
            let env: GraphQlEnvelope<Value> = resp.json().await?;
            if let Some(errs) = env.errors.filter(|e| !e.is_empty()) {
                let joined = errs
                    .into_iter()
                    .map(|e| e.message)
                    .collect::<Vec<_>>()
                    .join("; ");
                return Err(LinearError::GraphQl(joined));
            }
            return env.data.ok_or_else(|| {
                LinearError::GraphQl("missing data object in response".to_string())
            });
        }
    }

    /// Execute a raw GraphQL query or mutation and deserialize the `data` field.
    pub async fn graphql<T: DeserializeOwned>(
        &self,
        query: &str,
        variables: Value,
    ) -> Result<T, LinearError> {
        let data = self.graphql_raw(query, variables).await?;
        serde_json::from_value(data).map_err(LinearError::from)
    }

    /// Query the currently authenticated Linear `viewer`.
    pub async fn viewer(&self) -> Result<LinearUser, LinearError> {
        #[derive(Deserialize)]
        struct Resp {
            viewer: LinearUser,
        }
        let r: Resp = self
            .graphql(
                "query Viewer { viewer { id name email active } }",
                json!({}),
            )
            .await?;
        Ok(r.viewer)
    }

    /// List teams visible to the API key.
    pub async fn teams(&self) -> Result<Vec<LinearTeam>, LinearError> {
        #[derive(Deserialize)]
        struct Nodes {
            nodes: Vec<LinearTeam>,
        }
        #[derive(Deserialize)]
        struct Resp {
            teams: Nodes,
        }
        let r: Resp = self
            .graphql("query Teams { teams { nodes { id key name } } }", json!({}))
            .await?;
        Ok(r.teams.nodes)
    }

    /// List workflow states for `team_id`.
    pub async fn workflow_states(
        &self,
        team_id: &TeamId,
    ) -> Result<Vec<WorkflowState>, LinearError> {
        #[derive(Deserialize)]
        struct Nodes {
            nodes: Vec<WorkflowState>,
        }
        #[derive(Deserialize)]
        struct TeamWrap {
            states: Nodes,
        }
        #[derive(Deserialize)]
        struct Resp {
            team: TeamWrap,
        }
        let r: Resp = self
            .graphql(
                "query States($id: String!) { team(id: $id) { states { nodes { id name type } } } }",
                json!({ "id": team_id.as_str() }),
            )
            .await?;
        Ok(r.team.states.nodes)
    }

    /// List issues matching `filter`.
    pub async fn list_issues(&self, filter: &IssueFilter) -> Result<IssueConnection, LinearError> {
        #[derive(Deserialize)]
        struct Resp {
            issues: IssueConnection,
        }
        let mut gql_filter = Map::new();
        if let Some(ref tid) = filter.team_id {
            gql_filter.insert("team".to_string(), json!({ "id": { "eq": tid.as_str() } }));
        }
        if let Some(ref sname) = filter.state_name {
            gql_filter.insert("state".to_string(), json!({ "name": { "eq": sname } }));
        }
        let r: Resp = self
            .graphql(
                "query Issues($first: Int!, $after: String, $filter: IssueFilter) { \
                   issues(first: $first, after: $after, filter: $filter) { \
                     nodes { id identifier title description priority url state { id name type } assignee { id name email active } } \
                     pageInfo { hasNextPage endCursor } \
                   } \
                 }",
                json!({
                    "first": filter.first.max(1),
                    "after": filter.after,
                    "filter": gql_filter,
                }),
            )
            .await?;
        Ok(r.issues)
    }

    /// Fetch a single issue by ID or identifier (for example `"ACM-42"`).
    pub async fn get_issue(&self, id: &IssueId) -> Result<LinearIssue, LinearError> {
        #[derive(Deserialize)]
        struct Resp {
            issue: LinearIssue,
        }
        let r: Resp = self
            .graphql(
                "query GetIssue($id: String!) { \
                   issue(id: $id) { id identifier title description priority url state { id name type } assignee { id name email active } } \
                 }",
                json!({ "id": id.as_str() }),
            )
            .await?;
        Ok(r.issue)
    }

    /// Create a new Linear issue.
    pub async fn create_issue(&self, input: &IssueCreateInput) -> Result<LinearIssue, LinearError> {
        #[derive(Deserialize)]
        struct Payload {
            success: bool,
            issue: Option<LinearIssue>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Resp {
            issue_create: Payload,
        }
        let r: Resp = self
            .graphql(
                "mutation CreateIssue($input: IssueCreateInput!) { \
                   issueCreate(input: $input) { \
                     success \
                     issue { id identifier title description priority url state { id name type } } \
                   } \
                 }",
                json!({ "input": input }),
            )
            .await?;
        if !r.issue_create.success {
            return Err(LinearError::MutationFailed);
        }
        r.issue_create.issue.ok_or(LinearError::MutationFailed)
    }

    /// Update an existing Linear issue by ID.
    pub async fn update_issue(
        &self,
        id: &IssueId,
        input: &IssueUpdateInput,
    ) -> Result<LinearIssue, LinearError> {
        #[derive(Deserialize)]
        struct Payload {
            success: bool,
            issue: Option<LinearIssue>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Resp {
            issue_update: Payload,
        }
        let r: Resp = self
            .graphql(
                "mutation UpdateIssue($id: String!, $input: IssueUpdateInput!) { \
                   issueUpdate(id: $id, input: $input) { \
                     success \
                     issue { id identifier title description priority url state { id name type } } \
                   } \
                 }",
                json!({ "id": id.as_str(), "input": input }),
            )
            .await?;
        if !r.issue_update.success {
            return Err(LinearError::MutationFailed);
        }
        r.issue_update.issue.ok_or(LinearError::MutationFailed)
    }

    /// Post a Markdown comment on `issue_id`.
    pub async fn add_comment(
        &self,
        issue_id: &IssueId,
        body: &str,
    ) -> Result<LinearComment, LinearError> {
        #[derive(Deserialize)]
        struct Payload {
            success: bool,
            comment: Option<LinearComment>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Resp {
            comment_create: Payload,
        }
        let r: Resp = self
            .graphql(
                "mutation AddComment($issueId: String!, $body: String!) { \
                   commentCreate(input: { issueId: $issueId, body: $body }) { \
                     success comment { id body } \
                   } \
                 }",
                json!({ "issueId": issue_id.as_str(), "body": body }),
            )
            .await?;
        if !r.comment_create.success {
            return Err(LinearError::MutationFailed);
        }
        r.comment_create.comment.ok_or(LinearError::MutationFailed)
    }
}

#[derive(Deserialize)]
struct GraphQlEnvelope<T> {
    data: Option<T>,
    errors: Option<Vec<GraphQlErrorItem>>,
}

#[derive(Deserialize)]
struct GraphQlErrorItem {
    message: String,
}
