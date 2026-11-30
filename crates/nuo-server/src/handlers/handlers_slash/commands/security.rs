//! Permission and tool-security commands.

use super::super::record::{record_ack, record_command};
use crate::handlers::handlers_slash::SlashEnv;
use nuo_protocol::CommandResult;

pub(crate) async fn permissions(env: SlashEnv<'_>, name: &str, args: &str, parts: &[&str]) {
    let SlashEnv {
        agent,
        resp_tx,
        session,
        ..
    } = env;
    if parts.get(1) == Some(&"clear") {
        agent.clear_allowed_tools();
        record_ack(
            session,
            resp_tx,
            name,
            args,
            "Always-allowed tool rules cleared.",
        )
        .await;
    } else {
        let allowed = agent.allowed_tools();
        record_command(
            session,
            resp_tx,
            name,
            args,
            CommandResult::PermissionList { allowed },
        )
        .await;
    }
}
