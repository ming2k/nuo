//! Posture-flag parsing shared by the commands that take an on/off argument.
//!
//! This module used to also own `session_route`, the translation table for the
//! retired `/session` subcommand grammar (`/session open|resume|list|new|fork|
//! status`). ADR-0286 deleted that grammar along with the `/session`, `/sessions`
//! and `/resume` spellings: a command's argument slots are now the command's own,
//! and `/threads [id]` is the only threads spelling the dispatcher admits.

pub(crate) fn parse_auto_approve_arg(arg: &str) -> Result<Option<bool>, String> {
    match arg.trim() {
        "" => Ok(None),
        "on" | "true" | "1" | "enable" | "enabled" | "auto-approve" | "unattended" | "auto"
        | "delegate" | "yolo" => Ok(Some(true)),
        "off" | "false" | "0" | "disable" | "disabled" | "attended" | "manual" => Ok(Some(false)),
        other => Err(format!(
            "Unknown value '{other}'. Use `/auto-approve` to toggle, or `/auto-approve on|off`."
        )),
    }
}

pub(crate) fn parse_confinement_arg(arg: &str) -> Result<Option<bool>, String> {
    match arg.trim() {
        "" => Ok(None),
        "on" | "true" | "1" | "enable" | "enabled" | "confine" | "confined" | "jail" => {
            Ok(Some(true))
        }
        "off" | "false" | "0" | "disable" | "disabled" | "unconfine" | "unconfined" | "escape" => {
            Ok(Some(false))
        }
        other => Err(format!(
            "Unknown value '{other}'. Use `/confinement` to toggle, or `/confinement on|off`."
        )),
    }
}
