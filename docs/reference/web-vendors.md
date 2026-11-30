# Web Vendors: Search and Page Reading

Authoritative catalog of the web-tool vendors, their wire endpoints, and the
credential each one resolves. Design rationale:
[ADR-0271](../adr/0271-web-vendors-are-modules-behind-capability-declared-readiness.md).

---

## Axes

`[web]` in `agent.toml` selects one provider per axis. The axes are independent:
disabling one leaves the other in force.

| Field | Tool | Set via |
| :--- | :--- | :--- |
| `provider` | `search_web` (alias `web_search`) | Settings → Web Search, or `agent.toml` |
| `reader` | `read_url` (aliases `fetch`, `webfetch`, `open_url`) | Settings → Web Reader, or `agent.toml` |
| `timeout_secs` | both | Settings → Web Search, or `agent.toml` |
| `searxng_url` | `search_web` when `provider = "searxng"` | Settings → Web Search → Endpoint |

### Where a vendor is configured

There are exactly two surfaces, and both go through the same revisioned
`UpdateWebSearchConfig` request:

1. **TUI**: `Alt-,` (the Settings tab) → category `2 Web Search` or `3 Web Reader`. Each panel
   has three rows:

   | Row | Action |
   | :--- | :--- |
   | `Provider` | Opens a dropdown generated from the advertised capability catalog for that axis — every vendor above is selectable, and `Disabled` is always last. |
   | `Timeout` | Steps the shared `timeout_secs` by 5s (wraps at 120s). |
   | `API token` / `Endpoint` | Opens the one-field editor. The row shows `API token` for a fixed-endpoint vendor and `Endpoint` for a user-supplied one, decided by the capability — not by a provider id in the shell. |

   A vendor selected before its token/endpoint is entered stays selected and
   shows `Needs setup`; the tool is simply absent until the field is filled.
2. **`agent.toml`** (hand-edited). `provider` / `reader` / `timeout_secs` /
   `searxng_url` are behavior only. Credentials are never written there: they
   go to `credentials.toml` (`[web.search.<id>]` / `[web.reader.<id>]`) or the
   vendor's environment variable, whichever resolves first.

The panel is a *view* of the server's snapshot, not a second source of truth:
opening Settings sends `QueryWebSearchConfig`, and every ack
(`WebSearchConfigUpdated`) re-renders from persisted state. There is no CLI
subcommand and no `[web]` flag that writes this configuration — the CLI stays
declarative by design.

Credentials are never written to `agent.toml`. They live in
`$XDG_STATE_HOME/nuo/credentials.toml` under `[web.search.<provider>]` /
`[web.reader.<provider>]`, or in the vendor's environment variable (resolved
first). `disabled` is a valid selection on both axes and declares no
capability.

---

## Search Providers

| id | Label | Endpoint | Credential |
| :--- | :--- | :--- | :--- |
| `exa` | Exa | `https://mcp.exa.ai/mcp` (streamable MCP) | optional, `EXA_API_KEY` |
| `parallel` | Parallel | `https://mcp.parallel.ai/mcp` (streamable MCP) | optional, `PARALLEL_API_KEY` |
| `duckduckgo` | DuckDuckGo | `https://lite.duckduckgo.com/lite/`, then `https://html.duckduckgo.com/html/` | none |
| `searxng` | SearXNG | user-supplied (`searxng_url`) | none |
| `tavily` | Tavily | `https://api.tavily.com/search` | required, `TAVILY_API_KEY` |
| `bocha` | Bocha | `https://api.bochaai.com/v1/web-search` | required, `BOCHA_API_KEY` |
| `serper` | Serper | `https://google.serper.dev/search` | required, `SERPER_API_KEY` |
| `brave` | Brave Search | `https://api.search.brave.com/res/v1/web/search` | required, `BRAVE_SEARCH_API_KEY` |
| `deepseek` | DeepSeek Search | `https://api.deepseek.com/v1/tools/search` | required, `DEEPSEEK_API_KEY` |

Response shape each backend reads:

| id | Request | Fields used |
| :--- | :--- | :--- |
| `exa`, `parallel` | MCP `tools/call` JSON-RPC | pre-rendered text block, budgeted as-is |

Exa's credential travels as an `x-api-key` header, never as the documented
`?exaApiKey=` query parameter: this crate formats transport errors with the URL,
so a key in the URL would be echoed into the model's context and into proxy logs.
| `duckduckgo` | HTML form `POST`, `q` + `kl` | scraped result links, titles, snippets |
| `searxng` | `GET` JSON, `q`/`format=json`/`categories=general` | `results[].title/url/content` |
| `tavily` | `POST` JSON, `query`/`search_depth`/`max_results` | `results[].title/url/content` |
| `bocha` | `POST` JSON, `query`/`summary`/`count` | `data.webPages.value[].name/url/summary` |
| `serper` | `POST` JSON, `q`/`num`, `X-API-KEY` | `organic[].title/link/snippet` |
| `brave` | `GET`, `q`/`count`, `X-Subscription-Token` | `web.results[].title/url/description` |
| `deepseek` | `POST` JSON, `query`/`count`/`need_content=false` | `results[].title/url/summary` (falls back to `snippet`) |

Two notes on intent:

- `need_content: false` for DeepSeek is deliberate. A search must not pay for
  the body of every hit; `read_url` fetches a body only when the agent asks.
- Serper's `knowledgeGraph` / `answerBox` and Brave's other verticals are
  ignored. A structured hit list of openable URLs is what the tool contract can
  budget; generated prose would bypass that budget.

The default is `exa`, used anonymously. With the default, search queries leave
the machine for a third party; select `searxng` for a self-hosted index.

---

## Reader Providers

| id | Label | Endpoint | Credential |
| :--- | :--- | :--- | :--- |
| `jina` | Jina Reader | `https://r.jina.ai/<url>` | optional, `JINA_API_KEY` |
| `firecrawl` | Firecrawl | `https://api.firecrawl.dev/v2/scrape` | required, `FIRECRAWL_API_KEY` |
| `deepseek` | DeepSeek Fetch | `https://api.deepseek.com/v1/tools/fetch` | required, `DEEPSEEK_API_KEY` |

| id | Request | Extracted text | `raw` |
| :--- | :--- | :--- | :--- |
| `jina` | `GET`, `X-Return-Format: markdown` | response body | yes — `X-Return-Format: html` |
| `firecrawl` | `POST` JSON, `formats: ["markdown"]`, `onlyMainContent: true` | `data.markdown` | yes — `formats: ["rawHtml"]`, `onlyMainContent: false` |
| `deepseek` | `POST` JSON, `url` | `content`, with `title` prepended when it is not already the H1 | no — the endpoint answers Markdown only |

`read_url` refuses `raw: true` on a reader that does not offer it, rather than
silently returning extracted text under a label the model did not ask for.

The reader default is `disabled`: reading pages through a hosted service sends
each URL to a third party, so it is opt-in.

All readers receive only URLs that already passed the SSRF pre-flight, because
the URL is forwarded to the vendor. A hosted reader answering with a non-2xx
status is a failure; Firecrawl's inner `metadata.statusCode` is the *target's*
status and is reported in the message rather than raised as a transport error.

---

## Availability

A provider is available when the capability it declares is satisfied:

- `credential = required` needs a resolved credential (stored, or from the
  environment variable);
- `endpoint = user_supplied` needs a non-blank `searxng_url`;
- `optional` / `none` need nothing.

A provider selected before its credential or endpoint is entered stays
*selected* and reports "Needs setup" in Settings; the tool is simply not offered
to the model until the field is filled. Availability is derived from the
declaration, so a vendor needs no per-tool wiring.
