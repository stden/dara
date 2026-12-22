#![forbid(unsafe_code)]
//! Typed async client for the Google Sheets v4 REST API.
//!
//! Service-account authentication is provided by `dara-google-auth`.

pub mod auth;
pub mod client;
pub mod models;

pub use auth::{
    AccessToken, AssertionKey, AuthConfig, GoogleAuthError, OAuthScope, ServiceAccountKey,
    DEFAULT_GOOGLE_TOKEN_URI, SHEETS_READONLY_SCOPE, SHEETS_SCOPE,
};
pub use client::{SheetsClient, SheetsError, DEFAULT_SHEETS_BASE_URL};
pub use models::{
    A1Range, BatchGetValuesResponse, BatchUpdateSpreadsheetResponse, BatchUpdateValuesResponse,
    ClearValuesResponse, MajorDimension, SheetProperties, SheetTab, SpreadsheetId,
    SpreadsheetMetadata, SpreadsheetProperties, UpdateValuesResponse, ValueInputOption, ValueRange,
};
