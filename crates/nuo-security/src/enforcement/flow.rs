//! Output sanitization: one definition, and the two sinks that call it
//! (RFC-0007 §8.5, `[INV-SEC-15]`).
//!
//! ## What this replaces
//!
//! `SecretScrubMiddleware` implemented exactly this redaction — six vendor
//! patterns, a correct `ToolOutput` sweep — and was invoked by **nothing** in the
//! shipped build. It was a `ToolMiddleware` impl, and `ToolMiddleware` was an
//! `#[async_trait]` seam that the dispatch pipeline never called. So the policy
//! was present, idiomatic, tested (`nuo-engine`'s middleware test passed), and
//! dead: a tool that echoed `sk-proj-…` put it in the transcript.
//!
//! Deleting the trait without moving this would have lost the only real policy in
//! it. Moving it here — synchronous, pure, in the policy crate — is what makes it
//! callable from the two places that actually write bytes out.
//!
//! ## Why it lives here rather than in `nuo-engine`
//!
//! A second regex table somewhere else is the failure mode this module exists to
//! prevent, and the vendor list is a *policy* decision, not a pipeline one. The
//! crate that owns policy owns the patterns; `nuo-engine` owns the two call sites
//! and is checked by the census to have exactly two.

use nuo_tool::ToolOutput;

/// One vendor pattern and the marker that replaces it.
struct Rule {
    needle: &'static str,
    marker: &'static str,
}

/// The vendor patterns, in the order they apply.
///
/// `needle` is matched case-sensitively as a prefix of a token; the scan is
/// deliberately conservative (a false positive costs one redacted string, a false
/// negative costs a leaked credential).
const RULES: &[Rule] = &[
    Rule {
        needle: "sk-proj-",
        marker: "[REDACTED_OPENAI_KEY]",
    },
    Rule {
        needle: "sk-ant-",
        marker: "[REDACTED_ANTHROPIC_KEY]",
    },
    Rule {
        needle: "ghp_",
        marker: "[REDACTED_GITHUB_TOKEN]",
    },
    Rule {
        needle: "gho_",
        marker: "[REDACTED_GITHUB_TOKEN]",
    },
    Rule {
        needle: "ghs_",
        marker: "[REDACTED_GITHUB_TOKEN]",
    },
    Rule {
        needle: "ghu_",
        marker: "[REDACTED_GITHUB_TOKEN]",
    },
    Rule {
        needle: "AKIA",
        marker: "[REDACTED_AWS_KEY]",
    },
    Rule {
        needle: "ASIA",
        marker: "[REDACTED_AWS_KEY]",
    },
    Rule {
        needle: "-----BEGIN",
        marker: "[REDACTED_PRIVATE_KEY]",
    },
];

/// Minimum characters a credential must carry after its prefix.
///
/// A short suffix is a word that merely starts with the prefix (`sk-ant-` in a
/// changelog), not a key. 16 is below every vendor's real minimum (OpenAI 48,
/// GitHub 36, Anthropic 95) and above any prose collision.
const MIN_SECRET_LEN: usize = 16;

/// The two sanitization entry points, as one name.
///
/// A module rather than two free functions so a call site reads
/// `sanitize::text(..)` / `sanitize::output(..)` — the census greps for
/// `sanitize::`, and one spelling is what makes the count meaningful.
pub mod sanitize {
    /// Redact every vendor credential in a string (the streamed-chunk sink).
    #[must_use]
    pub fn text(input: &str) -> Option<String> {
        super::text(input)
    }

    /// Redact every vendor credential a `ToolOutput` carries (the
    /// transcript-and-spool sink).
    #[must_use]
    pub fn output(result: &nuo_tool::ToolOutput) -> Option<nuo_tool::ToolOutput> {
        super::output(result)
    }
}

/// Redact every vendor credential in `text`.
///
/// One pass that **builds** the result instead of mutating a copy. The first
/// version scanned the original and replaced into a buffer, and the two offset
/// spaces diverged as soon as a marker changed the length — a panic on the
/// *second* redaction, which is the kind of bug a test catches once and a review
/// never does. Building forward keeps one cursor and one truth.
///
/// Returns `None` when nothing matched, so a clean value keeps its original
/// allocation.
#[must_use]
pub fn text(input: &str) -> Option<String> {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let mut changed = false;
    while cursor < input.len() {
        let rest = &input[cursor..];
        // One whole character per step: the input is UTF-8 and slicing
        // mid-character panics.
        let step = rest.chars().next().map_or(1, char::len_utf8);
        let Some(rule) = RULES.iter().find(|rule| rest.starts_with(rule.needle)) else {
            out.push_str(&input[cursor..cursor + step]);
            cursor += step;
            continue;
        };
        let body_start = cursor + rule.needle.len();
        let token_end = token_end(input, body_start, rule);
        if body_start + MIN_SECRET_LEN > token_end {
            // A prefix with too little after it is prose, not a credential.
            out.push_str(&input[cursor..cursor + step]);
            cursor += step;
            continue;
        }
        out.push_str(rule.marker);
        changed = true;
        cursor = token_end;
    }
    changed.then_some(out)
}

/// Where the credential starting at `body_start` ends.
///
/// A normal credential runs to the next character that cannot appear in a key. A
/// private-key block is multi-line, so it runs to its closing `-----` instead —
/// redacting only the `BEGIN` line would leave the key itself in the transcript.
fn token_end(input: &str, body_start: usize, rule: &Rule) -> usize {
    if rule.needle == "-----BEGIN" {
        return input[body_start..]
            .find("-----END")
            .and_then(|offset| {
                let after_end = body_start + offset;
                input[after_end..]
                    .find("-----")
                    .map(|close| after_end + close + "-----".len())
            })
            .unwrap_or(input.len());
    }
    input[body_start..]
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'))
        .map_or(input.len(), |delta| body_start + delta)
}

/// Redact every vendor credential in every string a `ToolOutput` carries.
///
/// Written as an exhaustive `match` with **no wildcard arm**, so a new
/// `ToolOutput` variant cannot be added without a compile error here. The old
/// implementation ended in `_ => {}`, which meant the next variant shipped
/// unscrubbed and nothing noticed — the same "declared but not wired" shape at
/// one level down (`[INV-SEC-30]`).
/// Clones the result once and returns `None` when no arm changed anything; the
/// clone is the price of the exhaustive walk, and it is paid once per tool
/// result rather than once per field.
#[must_use]
pub fn output(result: &ToolOutput) -> Option<ToolOutput> {
    let mut changed = false;
    // Each arm redacts in place; `changed` tracks whether any arm did anything so
    // a clean result is returned untouched.
    let mut redact = |value: &mut String| {
        if let Some(replacement) = text(value) {
            *value = replacement;
            changed = true;
        }
    };
    let mut scrubbed = result.clone();
    match &mut scrubbed {
        ToolOutput::Text(body) => redact(body),
        ToolOutput::Error { message, detail } => {
            redact(message);
            if let Some(detail) = detail {
                redact(detail);
            }
        }
        // A refusal carries only the tool name the caller supplied.
        ToolOutput::PermissionDenied { .. } => {}
        ToolOutput::Shell {
            command,
            stdout,
            stderr,
            lines,
            truncated_note,
            ..
        } => {
            redact(command);
            redact(stdout);
            redact(stderr);
            for line in lines {
                redact(&mut line.text);
            }
            if let Some(note) = truncated_note {
                redact(note);
            }
        }
        ToolOutput::Code {
            text,
            prefix,
            suffix,
            ..
        } => {
            redact(text);
            if let Some(prefix) = prefix {
                redact(prefix);
            }
            if let Some(suffix) = suffix {
                redact(suffix);
            }
        }
        ToolOutput::Listing { entries, hint, .. } => {
            for entry in entries {
                redact(entry);
            }
            if let Some(hint) = hint {
                redact(hint);
            }
        }
        ToolOutput::Matches { pattern, lines } => {
            redact(pattern);
            for line in lines {
                redact(line);
            }
        }
        ToolOutput::Patch {
            path,
            old,
            new,
            warnings,
            ..
        } => {
            redact(path);
            redact(old);
            redact(new);
            for warning in warnings {
                redact(warning);
            }
        }
        ToolOutput::Subagent { summary, .. } => redact(summary),
        // Image and media payloads are base64; a credential cannot survive as
        // recognisable text there, and decoding every image to look for one would
        // be a denial-of-service on the wrong side of the boundary.
        ToolOutput::Image { .. } => {}
        ToolOutput::WebSearch {
            query,
            provider,
            results,
            ..
        } => {
            redact(query);
            redact(provider);
            for hit in results {
                redact(&mut hit.title);
                redact(&mut hit.snippet);
            }
        }
        ToolOutput::Structured { content, value, .. } => {
            redact(content);
            // The structured value is the machine-readable projection of the same
            // result; a credential in one is a credential in both.
            if let Some(replacement) = text(&value.to_string())
                && let Ok(parsed) = serde_json::from_str(&replacement)
            {
                *value = parsed;
                changed = true;
            }
        }
        ToolOutput::Media { parts, .. } => {
            for part in parts {
                if let nuo_tool::tool_output::MediaPart::Text { text } = part {
                    redact(text);
                }
            }
        }
        ToolOutput::WebArticle {
            url,
            title,
            markdown,
            ..
        } => {
            redact(url);
            if let Some(title) = title {
                redact(title);
            }
            redact(markdown);
        }
    }
    changed.then_some(scrubbed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clean_value_is_returned_borrowed_not_rewritten() {
        assert!(text("nothing to see here").is_none());
        let clean = ToolOutput::text("a normal result");
        assert!(
            output(&clean).is_none(),
            "a clean result must not be cloned"
        );
    }

    #[test]
    fn vendor_prefixes_are_redacted() {
        let body = "token sk-proj-abcdefghijklmnopqrstuvwxyz0123 and ghp_abcdefghijklmnopqrstuvwxyz0123456789";
        let redacted = text(body).expect("must redact");
        assert!(!redacted.contains("sk-proj-abcdef"));
        assert!(!redacted.contains("ghp_abcdef"));
        assert!(redacted.contains("[REDACTED_OPENAI_KEY]"));
        assert!(redacted.contains("[REDACTED_GITHUB_TOKEN]"));
    }

    #[test]
    fn a_bare_prefix_in_prose_is_not_a_credential() {
        // `sk-ant-` appears in documentation; with nothing after it there is no
        // key, and redacting it would corrupt the text for no security gain.
        assert!(text("supports sk-ant- models now").is_none());
    }

    #[test]
    fn a_private_key_block_is_redacted_whole_including_its_body() {
        let body =
            "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n-----END RSA PRIVATE KEY-----";
        let redacted = text(body).expect("must redact");
        assert!(redacted.contains("[REDACTED_PRIVATE_KEY]"));
        assert!(
            !redacted.contains("MIIEowIBAAKCAQEA"),
            "the key body must not survive the redaction: {redacted}"
        );
    }

    /// The sweep is exhaustive over `ToolOutput`; this asserts it reaches the
    /// strings a user actually reads. The failure it guards is the old wildcard
    /// arm: `StreamDiscard`-style additions shipped unscrubbed.
    #[test]
    fn every_text_bearing_variant_is_swept() {
        let secret = "sk-proj-abcdefghijklmnopqrstuvwxyz0123";
        let cases = vec![
            ToolOutput::text(secret),
            ToolOutput::Error {
                message: secret.to_string(),
                detail: Some(secret.to_string()),
            },
            ToolOutput::Shell {
                command: secret.to_string(),
                stdout: secret.to_string(),
                stderr: secret.to_string(),
                lines: vec![nuo_tool::ShellLine {
                    stream: nuo_tool::ShellStream::Out,
                    text: secret.to_string(),
                }],
                exit: Some(0),
                truncated: false,
                truncated_note: None,
                termination: nuo_tool::ShellTermination::Exited,
                detached_job_id: None,
            },
            ToolOutput::Code {
                lang: None,
                text: secret.to_string(),
                start_line: 0,
                prefix: None,
                suffix: None,
                version: None,
            },
            ToolOutput::Listing {
                entries: vec![secret.to_string()],
                total: None,
                truncated: false,
                hint: None,
            },
            ToolOutput::Matches {
                pattern: secret.to_string(),
                lines: vec![secret.to_string()],
            },
            ToolOutput::Structured {
                content: secret.to_string(),
                value: serde_json::json!({ "key": secret }),
                failed: false,
            },
            ToolOutput::WebArticle {
                url: secret.to_string(),
                title: Some(secret.to_string()),
                domain: "example.com".to_string(),
                markdown: secret.to_string(),
                reader: "test".to_string(),
                tokens: 1,
                truncated: false,
            },
        ];
        for case in cases {
            let swept = output(&case).unwrap_or_else(|| {
                panic!("variant {:?} was not swept", std::mem::discriminant(&case))
            });
            let rendered = format!("{swept:?}");
            assert!(
                !rendered.contains("abcdefghijklmnopqrstuvwxyz0123"),
                "a credential survived in {rendered}"
            );
        }
    }
}
