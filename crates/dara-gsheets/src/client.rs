//! Async Google Sheets v4 HTTP client with OAuth token caching and range/batch methods.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use reqwest::Method;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use thiserror::Error;
use tokio::sync::Mutex;

use crate::{
    auth::AuthConfig,
    models::{
        BatchGetValuesResponse, BatchUpdateSpreadsheetResponse, BatchUpdateValuesResponse,
        ClearValuesResponse, SpreadsheetMetadata, UpdateValuesResponse, ValueInputOption,
        ValueRange,
    },
};

/// Default Google Sheets v4 REST base URL.
pub const DEFAULT_SHEETS_BASE_URL: &str = "https://sheets.googleapis.com/v4";

/// Errors returned by [`SheetsClient`].
#[derive(Debug, Error)]
pub enum SheetsError {
    #[error("authentication error: {0}")]
    Auth(String),
    #[error("HTTP transport error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Google Sheets API error (HTTP {status}): {message}")]
    Api { status: u16, message: String },
}

struct CachedToken {
    access_token: String,
    refresh_after: Instant,
}

/// Async Google Sheets v4 API client.
#[derive(Clone)]
pub struct SheetsClient {
    http: reqwest::Client,
    base_url: String,
    auth: AuthConfig,
    token_cache: Arc<Mutex<Option<CachedToken>>>,
}

impl SheetsClient {
    /// Construct a [`SheetsClient`] targeting [`DEFAULT_SHEETS_BASE_URL`].
    pub fn try_new(auth: AuthConfig) -> Result<Self, SheetsError> {
        Self::with_base_url(auth, DEFAULT_SHEETS_BASE_URL)
    }

    /// Construct a [`SheetsClient`] targeting a custom base URL (useful for `wiremock`).
    pub fn with_base_url(
        auth: AuthConfig,
        base_url: impl Into<String>,
    ) -> Result<Self, SheetsError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            auth,
            token_cache: Arc::new(Mutex::new(None)),
        })
    }

    async fn resolve_bearer_token(&self) -> Result<String, SheetsError> {
        match &self.auth {
            AuthConfig::AccessToken(tok) => Ok(tok.clone()),
            AuthConfig::ServiceAccount { key, scopes } => {
                let mut guard = self.token_cache.lock().await;
                if let Some(ref cached) = *guard {
                    if Instant::now() < cached.refresh_after {
                        return Ok(cached.access_token.clone());
                    }
                }
                let exchanged = key.exchange_token(&self.http, scopes).await?;
                let safety_window = exchanged.expires_in.saturating_sub(60).max(1);
                let token = exchanged.access_token.clone();
                *guard = Some(CachedToken {
                    access_token: exchanged.access_token,
                    refresh_after: Instant::now() + Duration::from_secs(safety_window),
                });
                Ok(token)
            }
        }
    }

    async fn request_json<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<Value>,
    ) -> Result<T, SheetsError> {
        let token = self.resolve_bearer_token().await?;
        let url = format!("{}/{path}", self.base_url);
        let mut builder = self.http.request(method, &url).bearer_auth(token);
        if !query.is_empty() {
            builder = builder.query(query);
        }
        if let Some(payload) = body {
            builder = builder.json(&payload);
        }
        let resp = builder.send().await?;
        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let message = resp.text().await.unwrap_or_default();
            return Err(SheetsError::Api { status, message });
        }
        Ok(resp.json::<T>().await?)
    }

    /// Fetch spreadsheet metadata (`spreadsheets.get`).
    pub async fn get_spreadsheet(
        &self,
        spreadsheet_id: &str,
    ) -> Result<SpreadsheetMetadata, SheetsError> {
        let encoded_id = encode_segment(spreadsheet_id);
        self.request_json(
            Method::GET,
            &format!("spreadsheets/{encoded_id}"),
            &[],
            None,
        )
        .await
    }

    /// Read a single A1 range (`spreadsheets.values.get`).
    pub async fn get_values(
        &self,
        spreadsheet_id: &str,
        range: &str,
    ) -> Result<ValueRange, SheetsError> {
        let path = format!(
            "spreadsheets/{}/values/{}",
            encode_segment(spreadsheet_id),
            encode_segment(range)
        );
        self.request_json(Method::GET, &path, &[], None).await
    }

    /// Read multiple A1 ranges in one call (`spreadsheets.values.batchGet`).
    pub async fn batch_get_values(
        &self,
        spreadsheet_id: &str,
        ranges: &[&str],
    ) -> Result<BatchGetValuesResponse, SheetsError> {
        let path = format!(
            "spreadsheets/{}/values:batchGet",
            encode_segment(spreadsheet_id)
        );
        let query: Vec<(&str, &str)> = ranges.iter().map(|r| ("ranges", *r)).collect();
        self.request_json(Method::GET, &path, &query, None).await
    }

    /// Write values to a single A1 range (`spreadsheets.values.update`).
    pub async fn update_values(
        &self,
        spreadsheet_id: &str,
        range: &str,
        input_option: ValueInputOption,
        values: &ValueRange,
    ) -> Result<UpdateValuesResponse, SheetsError> {
        let path = format!(
            "spreadsheets/{}/values/{}",
            encode_segment(spreadsheet_id),
            encode_segment(range)
        );
        let body = serde_json::to_value(values).map_err(|e| SheetsError::Api {
            status: 400,
            message: e.to_string(),
        })?;
        self.request_json(
            Method::PUT,
            &path,
            &[("valueInputOption", input_option.as_str())],
            Some(body),
        )
        .await
    }

    /// Append rows to a table range (`spreadsheets.values.append`).
    pub async fn append_values(
        &self,
        spreadsheet_id: &str,
        range: &str,
        input_option: ValueInputOption,
        values: &ValueRange,
    ) -> Result<Value, SheetsError> {
        let path = format!(
            "spreadsheets/{}/values/{}:append",
            encode_segment(spreadsheet_id),
            encode_segment(range)
        );
        let body = serde_json::to_value(values).map_err(|e| SheetsError::Api {
            status: 400,
            message: e.to_string(),
        })?;
        self.request_json(
            Method::POST,
            &path,
            &[("valueInputOption", input_option.as_str())],
            Some(body),
        )
        .await
    }

    /// Update multiple A1 value ranges atomically (`spreadsheets.values.batchUpdate`).
    pub async fn batch_update_values(
        &self,
        spreadsheet_id: &str,
        input_option: ValueInputOption,
        data: &[ValueRange],
    ) -> Result<BatchUpdateValuesResponse, SheetsError> {
        let path = format!(
            "spreadsheets/{}/values:batchUpdate",
            encode_segment(spreadsheet_id)
        );
        self.request_json(
            Method::POST,
            &path,
            &[],
            Some(json!({
                "valueInputOption": input_option.as_str(),
                "data": data,
            })),
        )
        .await
    }

    /// Clear values in an A1 range (`spreadsheets.values.clear`).
    pub async fn clear_values(
        &self,
        spreadsheet_id: &str,
        range: &str,
    ) -> Result<ClearValuesResponse, SheetsError> {
        let path = format!(
            "spreadsheets/{}/values/{}:clear",
            encode_segment(spreadsheet_id),
            encode_segment(range)
        );
        self.request_json(Method::POST, &path, &[], Some(json!({})))
            .await
    }

    /// Execute structural spreadsheet mutations (`spreadsheets.batchUpdate`).
    pub async fn batch_update(
        &self,
        spreadsheet_id: &str,
        requests: Vec<Value>,
    ) -> Result<BatchUpdateSpreadsheetResponse, SheetsError> {
        let path = format!(
            "spreadsheets/{}:batchUpdate",
            encode_segment(spreadsheet_id)
        );
        self.request_json(
            Method::POST,
            &path,
            &[],
            Some(json!({ "requests": requests })),
        )
        .await
    }
}

fn encode_segment(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes())
        .map(|chunk| if chunk == "+" { "%20" } else { chunk })
        .collect()
}
