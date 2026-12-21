# dara-notify

Async notification delivery toolkit supporting Telegram Bot API, HMAC-SHA256 signed webhooks, in-memory testing doubles, and bounded-concurrency fan-out with retries.

## Quick Example

```rust,no_run
use std::sync::Arc;
use dara_notify::{
    ChannelName, FanoutDispatcher, Notification, Severity, TelegramBotToken, TelegramChatId,
    TelegramConfig, TelegramNotifier,
};

# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
let channel = ChannelName::try_new("ops-telegram")?;
let token = TelegramBotToken::try_new("123456:synthetic-bot-token")?;
let chat = TelegramChatId::try_new("100001")?;
let tg = Arc::new(TelegramNotifier::try_new(TelegramConfig::try_new(
    channel,
    token,
    vec![chat],
)?)?);

let dispatcher = FanoutDispatcher::new(vec![tg]);
let msg = Notification::new("New Lead", "Alice submitted an inquiry.")
    .with_severity(Severity::Info)
    .with_meta("source", "api.example.test");

let _outcomes = dispatcher.dispatch_all(&msg).await;
# Ok(())
# }
```
