//! `nuo update …` (ADR-0284): the CLI arm of the self-updating client.
//!
//! The phases, the manifest, the checksum gate, and the atomic swap all live in
//! [`nuo::update`]; this module is only the argv-to-error-boundary adapter.

use crate::cli::UpdateAction;

pub async fn run(action: UpdateAction) -> Result<(), Box<dyn std::error::Error>> {
    nuo::update::run(action).await
}
