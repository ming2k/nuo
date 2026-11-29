//! Concrete execution environments.

pub mod in_memory;
pub mod local;

pub use in_memory::{InMemoryExecutionEnvironment, InMemoryFsProvider, MockProcessRunner};
pub use local::{
    LocalExecutionEnvironment, LocalFsProvider, LocalProcessRunner, WorkspaceExecutionEnvironment,
    workspace_sandbox_available,
};

#[cfg(test)]
#[allow(unused_imports)]
pub(crate) use local::workspace_tests::workspace_tests_outside_scratch;

#[cfg(test)]
mod tests;
