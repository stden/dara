# dara-gsheets

Typed async client for the Google Sheets v4 REST API:

- **Authentication**: Google Service Account JWT assertion exchange (`urn:ietf:params:oauth:grant-type:jwt-bearer`) with automatic token caching, or pre-issued `AccessToken`; provided by [`dara-google-auth`](../dara-google-auth), whose types `dara_gsheets::auth` re-exports
- **Values API**: `get_values`, `batch_get_values`, `update_values`, `append_values`, `batch_update_values`, and `clear_values`
- **Spreadsheet API**: `get_spreadsheet` metadata and structural `batch_update` requests

## Example

```rust,no_run
use dara_gsheets::{AuthConfig, SheetsClient, ValueInputOption, ValueRange};
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), dara_gsheets::SheetsError> {
    let client = SheetsClient::try_new(AuthConfig::access_token("ya29.synthetic"))?;
    let rows = client.get_values("spreadsheet-id", "Metrics!A1:B10").await?;
    println!("Read {} rows", rows.values.len());

    let update = ValueRange::rows("Metrics!A2:B2", vec![vec![json!("Acme"), json!(1250)]]);
    client
        .update_values("spreadsheet-id", "Metrics!A2:B2", ValueInputOption::UserEntered, &update)
        .await?;
    Ok(())
}
```
