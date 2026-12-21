# dara-linear

Typed async GraphQL client for the [Linear](https://linear.app) API with validated `LinearApiKey`, typed domain models (`LinearUser`, `LinearTeam`, `WorkflowState`, `LinearIssue`, `LinearComment`), and `429` retry handling.

## Example

```rust,no_run
use dara_linear::{IssueCreateInput, LinearApiKey, LinearClient};

#[tokio::main]
async fn main() -> Result<(), dara_linear::LinearError> {
    let key = LinearApiKey::from_env()?;
    let client = LinearClient::try_new(key)?;
    let me = client.viewer().await?;
    let created = client
        .create_issue(&IssueCreateInput::new("team-uuid", "Add OAuth 2.1 metadata endpoint"))
        .await?;
    println!("{} created {}", me.name, created.identifier);
    Ok(())
}
```
