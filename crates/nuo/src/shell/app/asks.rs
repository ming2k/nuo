//! Requests an agent addresses to the user, each bound to the thread that
//! raised it (ADR-0288 `[INV-ASK-01]`).
//!
//! A permission prompt, an `ask_user` question and a stdin request block **one
//! thread's** agent, not the user. So the queue remembers whose request each
//! one is, and every reader asks "for which thread?": the interaction sheet
//! mounts the viewed thread's front request only, a background thread's
//! request marks its tab instead of taking the foreground, and rejecting a
//! permission batch settles that thread's batch — never another thread's
//! pending tool calls.

use std::collections::VecDeque;

/// One agent request awaiting the user, addressed by its request id.
pub trait Ask {
    fn ask_id(&self) -> &str;
}

impl Ask for nuo_tool::PermissionRequest {
    fn ask_id(&self) -> &str {
        &self.id
    }
}

impl Ask for nuo_tool::UserQuestionRequest {
    fn ask_id(&self) -> &str {
        &self.id
    }
}

impl Ask for nuo_protocol::InputRequest {
    fn ask_id(&self) -> &str {
        &self.id
    }
}

/// Agent requests in arrival order, each tagged with its thread id.
#[derive(Debug, Clone)]
pub struct ThreadAsks<T> {
    items: VecDeque<(String, T)>,
}

impl<T> Default for ThreadAsks<T> {
    fn default() -> Self {
        Self {
            items: VecDeque::new(),
        }
    }
}

impl<T: Ask> ThreadAsks<T> {
    /// Queue `ask`, raised by `thread_id`'s agent.
    pub fn push(&mut self, thread_id: impl Into<String>, ask: T) {
        self.items.push_back((thread_id.into(), ask));
    }

    /// The oldest request of `thread_id`, or `None` when no thread is in view.
    pub fn front_for(&self, thread_id: Option<&str>) -> Option<&T> {
        let thread_id = thread_id?;
        self.items
            .iter()
            .find(|(owner, _)| owner == thread_id)
            .map(|(_, ask)| ask)
    }

    /// How many requests `thread_id` has waiting.
    pub fn count_for(&self, thread_id: &str) -> usize {
        self.items
            .iter()
            .filter(|(owner, _)| owner == thread_id)
            .count()
    }

    /// Whether `thread_id` is waiting on the user.
    pub fn owes(&self, thread_id: &str) -> bool {
        self.items.iter().any(|(owner, _)| owner == thread_id)
    }

    /// Whether the request `id` is still waiting, in any thread.
    pub fn contains(&self, id: &str) -> bool {
        self.items.iter().any(|(_, ask)| ask.ask_id() == id)
    }

    /// The thread that raised the request `id`.
    pub fn thread_of(&self, id: &str) -> Option<&str> {
        self.items
            .iter()
            .find(|(_, ask)| ask.ask_id() == id)
            .map(|(owner, _)| owner.as_str())
    }

    /// Remove the request `id` (answered or withdrawn), wherever it waits.
    pub fn remove(&mut self, id: &str) -> Option<T> {
        let pos = self.items.iter().position(|(_, ask)| ask.ask_id() == id)?;
        self.items.remove(pos).map(|(_, ask)| ask)
    }

    /// Remove and return every request of `thread_id`, oldest first.
    pub fn drain_thread(&mut self, thread_id: &str) -> Vec<T> {
        let (drained, kept): (VecDeque<_>, VecDeque<_>) = std::mem::take(&mut self.items)
            .into_iter()
            .partition(|(owner, _)| owner == thread_id);
        self.items = kept;
        drained.into_iter().map(|(_, ask)| ask).collect()
    }

    /// Forget every request: the server withdrew them all at once.
    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(id: &str) -> nuo_tool::PermissionRequest {
        nuo_tool::PermissionRequest {
            id: id.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn the_front_is_per_thread_and_absent_without_a_thread_in_view() {
        let mut asks = ThreadAsks::default();
        asks.push("b", ask("b1"));
        asks.push("a", ask("a1"));
        asks.push("b", ask("b2"));
        assert_eq!(asks.front_for(Some("a")).map(Ask::ask_id), Some("a1"));
        assert_eq!(asks.front_for(Some("b")).map(Ask::ask_id), Some("b1"));
        assert!(asks.front_for(Some("c")).is_none());
        assert!(
            asks.front_for(None).is_none(),
            "a Dashboard or Settings tab shows no thread's request"
        );
        assert_eq!(asks.count_for("b"), 2);
        assert_eq!(asks.thread_of("a1"), Some("a"));
    }

    #[test]
    fn draining_a_thread_leaves_every_other_thread_waiting() {
        let mut asks = ThreadAsks::default();
        asks.push("a", ask("a1"));
        asks.push("b", ask("b1"));
        asks.push("a", ask("a2"));
        let drained: Vec<_> = asks
            .drain_thread("a")
            .iter()
            .map(|r| r.id.clone())
            .collect();
        assert_eq!(drained, ["a1", "a2"], "oldest first");
        assert!(!asks.owes("a"));
        assert!(asks.owes("b"), "another thread's batch is not collateral");
        assert_eq!(asks.remove("b1").map(|r| r.id), Some("b1".to_string()));
        assert!(asks.is_empty());
    }
}
