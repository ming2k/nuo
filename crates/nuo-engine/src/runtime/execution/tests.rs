//! Comprehensive unit tests for Capability Seams and Middlewares.

use super::*;
use crate::tools::{EditTextTool, FindFilesTool, ReadTool, WriteFileTool};
use nuo_protocol::execution::ExecutionEnvironment;
use nuo_tool::{PatchOp, Tool, ToolOutput};

use std::path::PathBuf;
use std::sync::Arc;

#[tokio::test]
async fn in_memory_fs_roundtrip() {
    let env = InMemoryExecutionEnvironment::new("/virtual/workspace");
    let fs = env.fs();

    let test_file = PathBuf::from("/virtual/workspace/src/main.rs");
    assert!(!fs.exists(&test_file).await);

    fs.write(&test_file, b"fn main() { println!(\"hello\"); }")
        .await
        .unwrap();
    assert!(fs.exists(&test_file).await);
    assert!(fs.is_file(&test_file).await);
    assert!(!fs.is_dir(&test_file).await);

    let content = fs.read_to_string(&test_file).await.unwrap();
    assert_eq!(content, "fn main() { println!(\"hello\"); }");

    let meta = fs.metadata(&test_file).await.unwrap();
    assert_eq!(meta.len, content.len() as u64);
    assert!(meta.is_file);

    let entries = fs
        .list_dir(&PathBuf::from("/virtual/workspace/src"))
        .await
        .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "main.rs");
    assert_eq!(entries[0].size_bytes, content.len() as u64);

    fs.remove_file(&test_file).await.unwrap();
    assert!(!fs.exists(&test_file).await);
}

#[tokio::test]
async fn mock_process_subagent_scripted_response() {
    let env = InMemoryExecutionEnvironment::new("/virtual/workspace");
    let subagent = env.process_runner();

    subagent
        .register(
            "cargo build",
            nuo_protocol::execution::ProcessOutput {
                exit_code: Some(0),
                stdout: b"Compiling nuo v0.1.0\nFinished dev target(s)".to_vec(),
                stderr: Vec::new(),
                timed_out: false,
            },
        )
        .await;

    let out = env
        .process()
        .exec(
            "cargo build",
            &PathBuf::from("/virtual/workspace"),
            None,
            std::time::Duration::from_secs(5),
        )
        .await
        .unwrap();

    assert!(out.is_success());
    assert_eq!(out.exit_code, Some(0));
    assert!(out.stdout_lossy().contains("Compiling nuo"));
}

#[tokio::test]
async fn tools_running_on_system_tool_context() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Arc::new(crate::tools::SystemToolContext::new(dir.path()));

    // 1. WriteFileTool creates file
    let write_tool = WriteFileTool::new(ctx.clone());
    let _write_res = write_tool
        .execute_json(
            &nuo_tool::ToolContext::default(),
            r#"{"path":"lib.rs","content":"pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n"}"#,
        )
        .await
        .unwrap();
    assert!(dir.path().join("lib.rs").exists());

    // 2. ReadTool reads file
    let read_tool = ReadTool::new(ctx.clone());
    let read_res = read_tool
        .execute_json(&nuo_tool::ToolContext::default(), r#"{"path":"lib.rs"}"#)
        .await
        .unwrap();
    assert!(read_res.to_text().contains("pub fn add"));

    // 3. EditTextTool edits file
    let edit_tool = EditTextTool::new(ctx.clone());
    let edit_res = edit_tool
        .execute_json(
            &nuo_tool::ToolContext::default(),
            r#"{"path":"lib.rs","old_string":"a + b","new_string":"a + b + 1"}"#,
        )
        .await
        .unwrap();
    assert!(matches!(
        edit_res,
        ToolOutput::Patch {
            op: PatchOp::Edit,
            start_line: 2,
            ..
        }
    ));
    let updated = std::fs::read_to_string(dir.path().join("lib.rs")).unwrap();
    assert!(updated.contains("a + b + 1"));

    // 4. FindFilesTool finds files in directory
    let find_tool = FindFilesTool::new(ctx.clone());
    let find_res = find_tool
        .execute_json(&nuo_tool::ToolContext::default(), r#"{"path":"."}"#)
        .await
        .unwrap();
    assert!(find_res.to_text().contains("lib.rs"));
}
