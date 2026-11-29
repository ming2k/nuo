//! The MCP `tools/call` dialect shared by the hosted MCP search backends.
//!
//! Exa and Parallel both expose a streamable-MCP endpoint rather than a REST
//! API: the request is a JSON-RPC `tools/call`, and the answer is either a
//! single JSON document or a Server-Sent-Events stream whose `data:` lines each
//! carry one JSON document. That dialect — not any vendor's field names — is
//! what lives here.
//!
//! The request body is still built by the vendor (`request`), so a vendor's
//! tool name and arguments stay next to the endpoint they describe.

use crate::rest::{Call, Reply};
use serde_json::Value;

/// The JSON-RPC body for one `tools/call`.
pub(super) fn tools_call_body(tool: &str, arguments: Value) -> Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": tool, "arguments": arguments }
    })
}

/// The headers every MCP search endpoint needs on top of the vendor's own.
pub(super) fn streamable_headers() -> http::HeaderMap {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::ACCEPT,
        http::HeaderValue::from_static("application/json, text/event-stream"),
    );
    headers
}

/// Send one `tools/call` and return the model-facing text block.
///
/// `provider` is the label used in error messages (the display name from the
/// capability declaration); `tool` is the MCP tool name used only to make a
/// "returned no content" message specific.
pub(super) async fn call(
    client: &crate::http::WebHttp,
    provider: &str,
    tool: &str,
    request: Call,
) -> Result<String, String> {
    let reply: Reply = request.send(client, provider).await?;
    let body = reply.text(provider)?;
    extract_text(&body).ok_or_else(|| format!("{tool} returned no content"))
}

/// Pull the first `text` block out of an MCP response, trying the whole body as
/// JSON first, then each SSE `data:` line.
fn extract_text(body: &str) -> Option<String> {
    if let Some(text) = parse_payload(body.trim()) {
        return Some(text);
    }
    for line in body.lines() {
        if let Some(rest) = line.trim().strip_prefix("data:")
            && let Some(text) = parse_payload(rest.trim())
        {
            return Some(text);
        }
    }
    None
}

fn parse_payload(payload: &str) -> Option<String> {
    if payload.is_empty() || !payload.starts_with('{') {
        return None;
    }
    let value: Value = serde_json::from_str(payload).ok()?;
    let content = value.get("result")?.get("content")?.as_array()?;
    content.iter().find_map(|item| {
        let is_text = item.get("type").and_then(Value::as_str) == Some("text");
        if !is_text {
            return None;
        }
        item.get("text").and_then(Value::as_str).map(str::to_string)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_json_payload_yields_its_text_block() {
        let body = r#"{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"hello world"}]}}"#;
        assert_eq!(extract_text(body), Some("hello world".to_string()));
    }

    #[test]
    fn a_server_sent_events_stream_yields_the_first_text_block() {
        let body = "event: message\ndata: {\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"hi\"}]}}\n\n";
        assert_eq!(extract_text(body), Some("hi".to_string()));
    }

    #[test]
    fn a_non_text_block_is_not_mistaken_for_content() {
        let body = r#"{"result":{"content":[{"type":"image","data":"x"}]}}"#;
        assert_eq!(extract_text(body), None);
    }

    /// An error-shaped MCP reply (no `result.content`) must not be read as an
    /// empty but successful result — the caller reports "returned no content"
    /// instead of passing an empty string to the token budget.
    #[test]
    fn an_mcp_error_payload_yields_no_text() {
        let body = r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32602,"message":"bad arguments"}}"#;
        assert_eq!(extract_text(body), None);
    }
}
