#![forbid(unsafe_code)]
//! Typed async client for the Google Sheets v4 REST API.

pub mod auth;
pub mod client;
pub mod models;

pub use auth::{
    AssertionKey, AuthConfig, ServiceAccountKey, DEFAULT_GOOGLE_TOKEN_URI, SHEETS_READONLY_SCOPE,
    SHEETS_SCOPE,
};
pub use client::{SheetsClient, SheetsError, DEFAULT_SHEETS_BASE_URL};
pub use models::{
    BatchGetValuesResponse, BatchUpdateSpreadsheetResponse, BatchUpdateValuesResponse,
    ClearValuesResponse, MajorDimension, SheetProperties, SheetTab, SpreadsheetMetadata,
    SpreadsheetProperties, UpdateValuesResponse, ValueInputOption, ValueRange,
};
