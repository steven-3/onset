use crate::ids::VocabId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VocabSource {
    Manual,
    Learned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VocabEntry {
    pub id: VocabId,
    pub term: String,
    pub heard_as: Vec<String>,
    pub source: VocabSource,
    pub enabled: bool,
    pub hits: u32,
    /// The words of `heard_as`, or the term itself, that are ordinary words too ("mark" for
    /// "Marc"). They become the term only where the text around them shows a name. One with the
    /// words beside it ("rock four" for "Grok") says where it was the term once, and is it again. Set by Onset
    /// for what it learned by itself; a word the user typed in is replaced everywhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub in_names: Vec<String>,
}

/// What Onset added to the vocabulary after somebody corrected a word in the text field, for
/// telling them and for Undo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearnedWord {
    pub entry_id: VocabId,
    /// The word as it is written from now on.
    pub term: String,
    /// What Onset had written.
    pub heard: String,
    /// The entry is new. Otherwise only `heard` was added to it.
    pub created: bool,
}
