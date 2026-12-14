#![forbid(unsafe_code)]
//! Typed async client for the Google Sheets v4 REST API.

pub mod auth;
pub mod client;
pub mod models;

pub use auth::{
    AccessToken, AssertionKey, AuthConfig, OAuthScope, ServiceAccountKey, DEFAULT_GOOGLE_TOKEN_URI,
    SHEETS_READONLY_SCOPE, SHEETS_SCOPE,
};
pub use client::{SheetsClient, SheetsError, DEFAULT_SHEETS_BASE_URL};
pub use models::{
    A1Range, BatchGetValuesResponse, BatchUpdateSpreadsheetResponse, BatchUpdateValuesResponse,
    ClearValuesResponse, MajorDimension, SheetProperties, SheetTab, SpreadsheetId,
    SpreadsheetMetadata, SpreadsheetProperties, UpdateValuesResponse, ValueInputOption, ValueRange,
};
