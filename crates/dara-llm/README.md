# dara-llm

Unified async chat client for local **Ollama** and **OpenAI-compatible** APIs (OpenAI, DeepSeek, vLLM, OpenRouter) with token usage tracking and ordered fallback routing.

## Example

```rust,no_run
use dara_llm::{ChatMessage, ChatRequest, LlmProvider, OllamaClient, OllamaConfig};

# async fn demo() -> Result<(), Box<dyn std::error::Error>> {
let client = OllamaClient::try_new(OllamaConfig::try_new("http://127.0.0.1:11434")?)?;
let req = ChatRequest::new("qwen3:8b", vec![ChatMessage::user("Summarize SEO basics.")]);
let reply = client.chat(&req).await?;
println!("{} ({} tokens)", reply.content, reply.usage.total_tokens);
# Ok(())
# }
```
