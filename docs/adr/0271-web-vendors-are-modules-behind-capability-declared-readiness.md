---
id: ADR-0271
title: "Web Vendors Are Modules Behind Capability-Declared Readiness"
status: accepted
date: 2026-11-28
scope: protocol/web_config, tool-web/search, tool-web/reader, view/settings, server/handlers_websearch
superseded_by: null
negative_knowledge: true
---

# 0271. Web Vendors Are Modules Behind Capability-Declared Readiness

- **Status**: Accepted
- **Date**: 2026-11-28
- **Deciders**: Nuo Architecture Working Group
- **Amends**: [ADR-0013](0013-decoupled-tool-namespace-and-infrastructure-purity.md) §"`tools/nuo-tool-web`" (web vendor list), [ADR-0224](0224-bounded-reachability-failure-keepalive-and-owned-client-websocket.md) (unchanged policy, now applied per vendor)
- **Related**: [ADR-0108](0108-provider-substrate-consolidation-and-satellite-crate-retirement.md), [ADR-0183](0183-composition-root-owns-capability-linkage.md), [ADR-0228](0228-untrusted-content-has-one-framing.md)

---

## Context and Problem Statement

`nuo-tool-web` shipped one search axis (seven vendors) and one reader axis
(one vendor). The user-facing configuration already modelled the two axes as
independent — `[web] provider` and `[web] reader` — but three pieces of the
implementation were written for a single vendor each:

1. **Readiness was a per-tool `match`.** `WebSearchTool::is_available` restated
   which vendors require a credential and which require an endpoint, and
   `WebReaderTool::is_available` hard-coded `matches!(reader, Jina)`. Adding a
   vendor meant editing two tools, a view, and a test list, and the compiler
   could not tell whether any of them had been forgotten.
2. **The reader had no plugin contract.** `search/` already had a
   `SearchProvider` trait with a `build_provider` factory, but `reader/` was an
   `enum Reader { Jina(..), Disabled }` whose `read` took an ignored `raw` flag.
   A second reader could not be added without rewriting the enum, the tool's
   cached-client struct, and the tool's execute path.
3. **Provider-specific config leaked into shared shapes.** `WebConfig` carries
   `searxng_url`, the view compared `capability.id == "searxng"` in two places,
   and the endpoint editor was keyed on the literal target
   `web_endpoint:searxng`. Any second self-hosted vendor would have had to
   copy that string comparison and that editor branch.

Meanwhile the vendor surface users expect keeps growing: Serper and Brave
(Google-derived and independent indices), Tavily, Exa, plus DeepSeek's own
`/v1/tools/search` and `/v1/tools/fetch`, and Firecrawl and Jina for rendering.

The question this ADR answers is *where* a vendor lives and *what* declares it,
because answering it per call site is what produced the three problems above.

## Architectural Decisions

### 1. One vendor, one module, one trait ([INV-WEB-01])

`nuo-tool-web` keeps one crate. Inside it, each axis is a plugin family with a
trait and a factory, and each vendor is exactly one file:

```text
crates/nuo-tool-web/src/
  rest.rs            (the one wire: Call, Reply, credential refusal)
  search/  mod.rs  mcp.rs  exa.rs  parallel.rs  duckduckgo.rs  searxng.rs
                    tavily.rs  bocha.rs  serper.rs  brave.rs  deepseek.rs
  reader/  mod.rs  jina.rs  firecrawl.rs  deepseek.rs
  readiness.rs       (capability-declared availability)
```

- `search::SearchProvider` and `reader::ReaderProvider` are the contracts.
  Each declares `name()` (the label the model sees), the axis-specific call,
  and `clone_box()` so the tool's revision-keyed cache can hand one operation a
  consistent snapshot while a reload swaps the cache.
- `build_provider` / `build_reader` are exhaustive `match` arms over the
  protocol enum. There is no fallback arm: the enum is the vendor list, so a
  new variant fails to compile until its builder exists.
- Response parsing stays in the vendor file. Field names (`organic[].link`,
  `web.results[].description`, `data.webPages.value[].name`,
  `data.metadata.statusCode`) are vendor knowledge; a shared "generic result"
  parser would have to guess, and a wrong guess silently returns no hits.
- `rest.rs` owns only what the vendors genuinely share across *both* axes: how a
  request is described (`Call`), how a failure is reported (provider, status,
  bounded body excerpt), and how a credential is refused. `Call` is fallible to
  build, so a credential that cannot be a header value is an input error rather
  than a silently anonymous request. `Reply` carries the status with the body
  *uninterpreted*, because the axes disagree on what a status means: a reader
  reports the hosted fetcher's own status, while the target's inner status
  (`data.metadata.statusCode`) is vendor knowledge that stays in its module.
- `search/mcp.rs` owns the other genuinely shared dialect: the JSON-RPC
  `tools/call` request shape and the single-JSON-or-SSE response envelope used by
  the hosted MCP backends (Exa, Parallel).

### 2. Request shape is a testable value ([INV-WEB-02])

Every vendor module builds its request with a pure function returning a `Call`
(`method`, `url`, `headers`, `body`). The transport is separate. This makes the
part that is easy to get wrong — a key sent in a query parameter instead of a
header, `need_content: true` paying for every page body, a GET sent as POST —
assertable without a network, and it keeps the transport path (`Call::send`)
shared and exercised once.

### 3. Capability declares readiness; tools read the capability ([INV-WEB-03])

`WebProviderCapability` already carried `credential` and `endpoint`
requirements. It is now the *only* source of truth for availability:

- `readiness::search_ready` / `reader_ready` derive availability from
  `(credential requirement, endpoint requirement)` plus the resolved snapshot.
  `WebSearchTool` and `WebReaderTool` call them and contain no vendor match.
- `WebConfig::search_endpoint()` returns the user-supplied endpoint only when
  the selected provider declares `UserSupplied`. `searxng_url` keeps its
  historical name — it is both the on-disk key and the wire field — but no
  logic compares the provider id to decide whether to read it.
- The settings view asks the capability, not the id, whether to render an
  endpoint row or a token row.

Consequence: a new vendor is declared once in `web_config.rs` (id, display
name, credential, endpoint, env var), built once in its axis factory, and
implemented once in its file. Nothing in `nuo-tool-web`, `nuo-view`, or
`nuo-server` needs a vendor-specific branch.

### 4. Wire and on-disk compatibility are additive

The vendor enums are append-only. `FromStr` is strict (an unknown id is refused
at parse time, so `build_*` can never see a vendor it cannot construct), while
`parse_legacy` accepts historical spellings (`ddg`, `jina-default`,
`deepseek-fetch`). `WebProviderCapability` gained no field, and
`searxng_url` kept its name, so an existing `config.toml` and
`credentials.toml` keep loading unchanged. Credentials were already keyed by
`(axis, provider_id)`, so no new secret plumbing was needed.

### 5. Invariants

- **`[INV-WEB-01]` One Vendor, One Module, One Trait**: every web vendor is a
  single module under `search/` or `reader/` implementing that axis's provider
  trait, constructed by exactly one arm of the axis factory, with `FromStr`
  strict on its id. Gated by `web_config::tests::every_advertised_*` in
  `nuo-protocol` and `tool-web`'s `provider_wiring_tests`.
- **`[INV-WEB-02]` Request Shape Is A Value**: a vendor's wire request is built
  by a pure function returning a `Call`; only `rest::Call::send` performs I/O on
  it. A credential that cannot be a header value makes the build fail rather
  than degrading to an anonymous request, and `Reply` carries the status
  *uninterpreted* so each axis decides what a status means. Gated by the
  per-vendor request tests and the `Call::send`/`Reply` tests against a local
  fixture server.
- **`[INV-WEB-03]` Availability Is Capability-Derived**: tool availability and
  endpoint/token UI are derived from `WebProviderCapability`, never from a
  provider-id comparison. Gated by `tool-web`'s `readiness` tests and
  `provider_wiring_tests`.
- **`[INV-WEB-04]` A Flag A Backend Cannot Honour Is Refused**: `read_url`'s
  `raw` flag asks for the site's own markup. A reader that cannot deliver it
  declares `supports_raw() == false`, and the tool refuses the flag with an
  actionable error instead of silently answering with extracted text the model
  did not ask for. Gated by `tool-web`'s `only_the_readers_that_honour_raw_*`.

## Consequences & Trade-offs

- **Positive**: Adding a vendor touches one protocol enum variant, one factory
  arm, one new file, and its tests. The compiler enforces the first two; the
  tests enforce that the advertised list and the buildable list agree. The
  settings panel, availability, and credential resolution all follow from the
  capability declaration, so a vendor cannot be selectable but unbuildable, or
  buildable but unselectable.
- **Negative & Incurred Costs**: The vendor list is compiled in, not
  discovered. That is intentional — a hosted vendor needs a typed request body
  and a typed response parser, so a data-driven vendor would need a scripting
  layer the tool does not otherwise have.
- **Negative & Incurred Costs**: `search/rest.rs` and `reader/rest.rs` were
  first written as near-siblings and are now one crate-level `rest.rs`. The
  earlier split was justified as "the axes disagree on what a status means", but
  that disagreement belongs to the *layer*, not to the file: `Call::send` returns
  an uninterpreted `Reply`, and each axis decides what to do with it. Keeping two
  copies meant two credential-refusal wordings, two body-excerpt caps, and two
  places to fix the same bug — the duplication was the wrong abstraction's cost
  without the abstraction's benefit.

## Discarded Alternatives (Negative Knowledge)

### Split `nuo-tool-web` into `nuo-tool-web-search` and `nuo-tool-read-url` (Rejected)

- **Why considered**: The two axes are independently configured, and a crate
  per axis looks like the compiler-isolation rule of ADR-0013.
- **Why rejected**: The axes share the whole transport and safety substrate —
  `WebHttp` / `GuardedWebHttp` (`http.rs`), the SSRF resolver (`ssrf.rs`),
  `guarded_get` with its retry and deadline policy (`client.rs`), and
  `html_to_text` (`html.rs`). Module-level separation with one shared crate
  keeps that substrate single-owner; splitting the crate would either duplicate
  the SSRF guard and the bounded-fetch policy (a security-critical copy) or
  require a third crate that exists only to hold them, which ADR-0108 retired on
  principle. There is also no dependency to trim: both axes need the same
  `netune` + `http` + `tokio` + `serde` set, and no vendor pulls a DOM or
  headless-browser stack.

### One `WebProvider` trait shared by search and reader (Rejected)

- **Why considered**: Both axes take a query or a URL and return text; one
  trait would halve the plumbing.
- **Why rejected**: The trait would need either two unrelated methods (and
  therefore an unreachable arm in every implementation) or an associated input
  type that erases the difference between "ranked hits with a snippet budget"
  and "one page with a token budget". The tool layer's budgets and output
  variants (`ToolOutput::WebSearch` vs `WebArticle`) are already axis-specific.

### Per-vendor `is_available` methods (Rejected)

- **Why considered**: It reads as the most direct expression of "Tavily needs a
  key".
- **Why rejected**: It duplicated facts the capability already declared, and it
  failed silently: a vendor added to the enum but forgotten in two `match`
  arms was *selectable and unavailable*, with no compile error and no test
  failure. Deriving availability from the declaration makes that class of
  drift a single-source question.

### Data-driven vendor registry loaded at runtime (Rejected)

- **Why considered**: Would let a new hosted API be added without a rebuild.
- **Why rejected**: Every vendor needs a request body shape and a response
  parser that the compiler checks. A registry would move those into untyped
  configuration, converting a compile error into a runtime "no results found".
  `nuo-tool-web` has no capability for running vendor scripts and did not gain
  one for this.

## Links

- [ADR-0013](0013-decoupled-tool-namespace-and-infrastructure-purity.md): tool
  crates are named by capability domain, not by single tool.
- [ADR-0108](0108-provider-substrate-consolidation-and-satellite-crate-retirement.md):
  a satellite crate must justify itself; substrate consolidation is preferred.
- [ADR-0183](0183-composition-root-owns-capability-linkage.md): the composition
  root links capability crates; the tools stay leaf crates.
- [ADR-0224](0224-bounded-reachability-failure-keepalive-and-owned-client-websocket.md):
  the bounded-fetch, retry, and keepalive policy every vendor inherits.
- [ADR-0228](0228-untrusted-content-has-one-framing.md):
  the single untrusted-content framing both axes emit through.
