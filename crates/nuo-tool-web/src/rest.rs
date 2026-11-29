//! The crate's single JSON-over-HTTP wire, shared by both web axes.
//!
//! Search backends and page readers differ in *what* they ask for and *how they
//! read the answer*, but not in how a request is described, how a failure is
//! reported, or how a credential is refused. Those three things live here once:
//!
//! - [`Call`] is a fully described request (`method`, `url`, `headers`, `body`)
//!   built by a pure per-vendor function, so the wire shape a vendor expects is
//!   assertable without a network. It is **fallible to build** precisely so a
//!   credential that cannot be a header value is reported instead of silently
//!   dropped — an unauthenticated call to a hosted API looks like a 401, not
//!   like the input error it is.
//! - [`Reply`] carries the status with the body, uninterpreted. A vendor's
//!   *inner* status (`data.metadata.statusCode` from a hosted scraper) stays in
//!   that vendor's module; this layer only knows HTTP.
//! - [`require_credential`] names the provider, the place to set the key, and
//!   the exact environment variable to export — all derived from the provider's
//!   capability declaration, so no vendor string is restated at a call site.
//!
//! Response *field names* deliberately do not live here. `organic[].link`,
//! `web.results[].description`, `data.webPages.value[].name` are vendor
//! knowledge; a shared "generic result" guess would silently return no hits when
//! it guessed wrong.

use http::{HeaderMap, HeaderName, Method, StatusCode};
use nuo_protocol::{WebReaderProvider, WebSearchProvider};
use serde_json::Value;

/// Diagnostic excerpt length for a non-2xx body.
const BODY_EXCERPT_CHARS: usize = 300;

/// One vendor request, fully described before any I/O happens.
#[derive(Debug)]
pub(crate) struct Call {
    pub method: Method,
    pub url: String,
    pub headers: HeaderMap,
    pub body: Value,
}

impl Call {
    /// Send the request and hand back the status with the raw body.
    pub(crate) async fn send(
        self,
        client: &crate::http::WebHttp,
        provider: &str,
    ) -> Result<Reply, String> {
        let reply = match self.method {
            Method::GET => client.get(&self.url, self.headers).await,
            Method::POST => client.post_json(&self.url, self.headers, &self.body).await,
            _ => return Err(format!("{provider} used an unsupported HTTP method")),
        };
        let reply = reply.map_err(|error| format!("{provider} request failed: {error}"))?;
        Ok(Reply {
            status: reply.status,
            body: reply.body,
        })
    }
}

/// A response body with its status, uninterpreted.
#[derive(Debug)]
pub(crate) struct Reply {
    pub status: StatusCode,
    pub body: String,
}

impl Reply {
    /// The body decoded as JSON, or a rejection naming the provider and status.
    pub(crate) fn json(self, provider: &str) -> Result<Value, String> {
        let body = self.text(provider)?;
        serde_json::from_str(&body)
            .map_err(|error| format!("{provider} returned invalid JSON: {error}"))
    }

    /// The body as text, or a rejection naming the provider and status.
    ///
    /// Used by vendors whose success payload *is* the text (a reader that
    /// answers with Markdown rather than an envelope).
    pub(crate) fn text(self, provider: &str) -> Result<String, String> {
        if !self.status.is_success() {
            return Err(rejected(provider, self.status, &self.body));
        }
        Ok(self.body)
    }
}

/// A rejected response: same shape for every vendor, with a bounded excerpt.
fn rejected(provider: &str, status: StatusCode, body: &str) -> String {
    format!(
        "{provider} returned HTTP {status}: {}",
        body.chars().take(BODY_EXCERPT_CHARS).collect::<String>()
    )
}

/// `Authorization: Bearer <key>` — the shape shared by Tavily, Bocha, Firecrawl,
/// and DeepSeek.
pub(crate) fn bearer(provider: &str, key: &str) -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::new();
    headers.insert(
        http::header::AUTHORIZATION,
        header_value(provider, &format!("Bearer {key}"))?,
    );
    Ok(headers)
}

/// A vendor-specific API-key header (`X-API-KEY`, `X-Subscription-Token`, …).
pub(crate) fn api_key_header(
    provider: &str,
    name: HeaderName,
    key: &str,
) -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::new();
    headers.insert(name, header_value(provider, key)?);
    Ok(headers)
}

fn header_value(provider: &str, value: &str) -> Result<http::HeaderValue, String> {
    http::HeaderValue::from_str(value).map_err(|_| {
        format!(
            "{provider} credential is not a valid header value (a control character or a \
             non-ASCII byte); re-enter the key in Settings"
        )
    })
}

/// The configured search credential for `provider`, or a refusal that names the
/// provider, the panel that sets it, and the environment variable that satisfies
/// it.
pub(crate) fn require_search_credential(
    provider: WebSearchProvider,
    key: Option<&str>,
) -> Result<&str, String> {
    require_credential(key, provider.capability(), "search")
}

/// The reader-axis counterpart of [`require_search_credential`].
pub(crate) fn require_reader_credential(
    provider: WebReaderProvider,
    key: Option<&str>,
) -> Result<&str, String> {
    require_credential(key, provider.capability(), "reader")
}

fn require_credential<'a>(
    key: Option<&'a str>,
    capability: Option<nuo_protocol::WebProviderCapability>,
    axis: &str,
) -> Result<&'a str, String> {
    if let Some(key) = key.map(str::trim).filter(|key| !key.is_empty()) {
        return Ok(key);
    }
    let Some(capability) = capability else {
        // `disabled` declares no capability, so it has no credential to miss;
        // reaching here means the caller built a backend it should not have.
        return Err(format!(
            "no {axis} provider is selected, so there is nothing to call; choose one in Settings"
        ));
    };
    let panel = if axis == "search" {
        "Settings → Web Search"
    } else {
        "Settings → Web Reader"
    };
    let env_clause = capability
        .default_env_var
        .as_deref()
        .map(|name| format!(", or export {name}"))
        .unwrap_or_default();
    Err(format!(
        "{} is selected as the {axis} provider but no credential is configured. \
         Enter it in {panel}{env_clause}.",
        capability.display_name
    ))
}

/// Read a string field, tolerating absence and non-string encodings.
pub(crate) fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// A dotted field lookup (`data.metadata.title`), returning `""` when any hop
/// is missing or is not a string.
pub(crate) fn path<'a>(value: &'a Value, keys: &[&str]) -> &'a str {
    let mut current = value;
    for key in keys {
        let Some(next) = current.get(key) else {
            return "";
        };
        current = next;
    }
    current.as_str().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_reads_nested_fields_and_tolerates_absence() {
        let value = serde_json::json!({ "data": { "metadata": { "title": "Home" } } });
        assert_eq!(path(&value, &["data", "metadata", "title"]), "Home");
        assert_eq!(path(&value, &["data", "metadata", "description"]), "");
        assert_eq!(path(&value, &["missing", "x"]), "");
        assert_eq!(path(&value, &["data", "metadata"]), "");
    }

    /// The refusal is the only thing a user sees when a key is missing, so it
    /// must name the vendor, the panel, and the variable — all from the
    /// capability declaration, never restated per backend.
    #[test]
    fn a_missing_credential_names_the_vendor_panel_and_environment_variable() {
        let error = require_search_credential(WebSearchProvider::Serper, None)
            .expect_err("a keyless hosted call must be refused");
        assert!(error.contains("Serper"), "{error}");
        assert!(error.contains("Settings → Web Search"), "{error}");
        assert!(error.contains("SERPER_API_KEY"), "{error}");

        let error = require_reader_credential(WebReaderProvider::Firecrawl, Some("  "))
            .expect_err("a blank key is no key");
        assert!(error.contains("Firecrawl"), "{error}");
        assert!(error.contains("Settings → Web Reader"), "{error}");
        assert!(error.contains("FIRECRAWL_API_KEY"), "{error}");
    }

    /// A keyless provider never reaches this path, and `disabled` has no
    /// capability to name; the message must still be actionable rather than
    /// reporting a phantom vendor.
    #[test]
    fn a_provider_without_a_capability_gets_a_selection_message() {
        let error = require_search_credential(WebSearchProvider::Disabled, None)
            .expect_err("no provider means nothing to call");
        assert!(error.contains("nothing to call"), "{error}");
    }

    #[test]
    fn a_credential_is_trimmed_and_returned_verbatim_otherwise() {
        assert_eq!(
            require_search_credential(WebSearchProvider::Brave, Some(" b-1 ")).expect("key"),
            "b-1"
        );
    }

    /// A key that cannot be a header value is an input error, not a silent
    /// downgrade to an unauthenticated request.
    #[test]
    fn an_unencodable_credential_is_refused_instead_of_dropped() {
        let error = bearer("Serper", "line\nbreak").expect_err("CR/LF cannot be a header value");
        assert!(error.contains("not a valid header value"), "{error}");
        assert!(
            api_key_header("Serper", HeaderName::from_static("x-api-key"), "k\n2").is_err(),
            "the vendor-header path must refuse it too"
        );
    }

    #[test]
    fn rejected_caps_the_body_excerpt() {
        let error = Reply {
            status: StatusCode::UNAUTHORIZED,
            body: "x".repeat(2_000),
        }
        .json("Brave Search")
        .expect_err("401 must fail");
        assert!(error.contains("401"), "{error}");
        assert!(
            error.len() < BODY_EXCERPT_CHARS + 100,
            "excerpt must stay bounded, got {} chars",
            error.len()
        );
    }

    #[test]
    fn a_success_body_that_is_not_json_is_reported_as_such() {
        let error = Reply {
            status: StatusCode::OK,
            body: "<html>".to_string(),
        }
        .json("Brave Search")
        .expect_err("not JSON");
        assert!(error.contains("invalid JSON"), "{error}");
    }

    /// `Call` → transport → decode is what every vendor relies on, so it is
    /// exercised for real against a local server: a `Call` built with the wrong
    /// method, an unsent body, or a dropped credential would still pass a
    /// parse-only test.
    #[tokio::test]
    async fn a_post_call_sends_its_credential_and_body_then_decodes_the_reply() {
        let (base, server) = serve_once("HTTP/1.1 200 OK", r#"{"results":[]}"#).await;
        let call = Call {
            method: Method::POST,
            url: format!("{base}/search"),
            headers: bearer("Fixture", "k-1").expect("bearer header"),
            body: serde_json::json!({ "query": "rust" }),
        };
        let decoded = call
            .send(&client(), "Fixture")
            .await
            .expect("fixture reply")
            .json("Fixture")
            .expect("decoded reply");
        let seen = server.await.expect("fixture server");

        assert_eq!(decoded, serde_json::json!({ "results": [] }));
        assert!(seen.starts_with("POST /search HTTP/1.1"), "got: {seen}");
        assert!(
            seen.to_ascii_lowercase()
                .contains("authorization: bearer k-1"),
            "the credential must reach the wire: {seen}"
        );
        assert!(
            seen.ends_with(r#"{"query":"rust"}"#),
            "the JSON body must reach the wire: {seen}"
        );
    }

    /// A non-2xx answer is a refusal carrying the provider and status — never a
    /// silently empty hit list, which the model would read as "no results".
    #[tokio::test]
    async fn a_rejected_call_reports_the_provider_and_status() {
        let (base, server) = serve_once("HTTP/1.1 429 Too Many Requests", "quota").await;
        let call = Call {
            method: Method::GET,
            url: format!("{base}/search"),
            headers: HeaderMap::new(),
            body: Value::Null,
        };
        // `send` reports transport success: the status is the vendor's answer,
        // and only the interpretation step decides it is a refusal.
        let reply = call
            .send(&client(), "Brave Search")
            .await
            .expect("the transport succeeded; the status is the vendor's answer");
        server.await.expect("fixture server");
        let error = reply
            .json("Brave Search")
            .expect_err("429 must not decode as a hit list");

        assert!(
            error.starts_with("Brave Search returned HTTP 429"),
            "{error}"
        );
        assert!(error.contains("quota"), "{error}");
    }

    fn client() -> crate::http::WebHttp {
        crate::http::WebHttp::new(&nuo_protocol::WebConfig::default())
    }

    /// One-shot local fixture: accept a single connection, answer with
    /// `status` + `body`, and report the raw request it saw.
    async fn serve_once(
        status: &'static str,
        body: &'static str,
    ) -> (String, tokio::task::JoinHandle<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind fixture");
        let addr = listener.local_addr().expect("fixture addr");
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept fixture");
            let mut buffer = vec![0u8; 8192];
            let read = socket
                .read(&mut buffer)
                .await
                .expect("read fixture request");
            let response = format!(
                "{status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(response.as_bytes()).await;
            String::from_utf8_lossy(&buffer[..read]).into_owned()
        });
        (format!("http://{addr}"), handle)
    }
}
