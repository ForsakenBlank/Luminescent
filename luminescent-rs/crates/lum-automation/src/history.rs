//! What ran and what went wrong, for the History panel: the last few hundred outputs, in memory only.

use std::collections::VecDeque;
use std::sync::Arc;

use jiff::civil::DateTime;

use crate::text::clip_chars;

/// How many are kept.
pub const KEPT: usize = 500;
/// How much of a text the list shows.
const SHOWN: usize = 200;
/// An input longer than this is not kept whole, so it can not be sent again.
const LONGEST_INPUT: usize = 10_000;

/// One output of a node, or a step that failed.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// Counts up, never used twice.
    pub seq: u64,
    pub at: DateTime,
    pub workspace: String,
    pub workspace_name: String,
    pub node: String,
    /// The node's title, or its type's.
    pub label: String,
    /// The output that fired. Empty for a failure of a node that has no output for it.
    pub port: String,
    /// The start of the text it sent on.
    pub text: String,
    /// The start of what came in.
    pub input: String,
    /// The node's status line at that moment.
    pub status: String,
    pub failed: bool,
    pub again: Option<Again>,
}

/// What "Send this input again" delivers.
#[derive(Debug, Clone, PartialEq)]
pub struct Again {
    /// The input it arrives at. Empty for a trigger, which fires its output instead.
    pub into: String,
    pub text: String,
}

impl Again {
    pub(crate) fn of(into: &str, text: &str) -> Option<Again> {
        (text.len() <= LONGEST_INPUT).then(|| Again { into: into.to_owned(), text: text.to_owned() })
    }
}

/// The start of a text, as the list keeps it.
pub(crate) fn peek(text: &str) -> String {
    clip_chars(text, SHOWN).to_owned()
}

#[derive(Debug, Default)]
pub struct History {
    entries: VecDeque<Arc<Entry>>,
    next: u64,
}

impl History {
    pub(crate) fn add(&mut self, mut entry: Entry) {
        self.next += 1;
        entry.seq = self.next;
        if self.entries.len() >= KEPT {
            self.entries.pop_front();
        }
        self.entries.push_back(Arc::new(entry));
    }

    /// Oldest first.
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = &Arc<Entry>> + ExactSizeIterator {
        self.entries.iter()
    }

    pub fn get(&self, seq: u64) -> Option<&Arc<Entry>> {
        self.entries.iter().find(|e| e.seq == seq)
    }

    /// Changes whenever something was added.
    pub fn newest(&self) -> u64 {
        self.next
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}
