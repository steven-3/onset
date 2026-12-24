use crate::storage::{
    CURRENT_SCHEMA_VERSION, default_schema_version, read_json_if_exists, write_json_atomic,
};
use inflect_core::{Result, VocabEntry};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct VocabDocument {
    #[serde(default = "default_schema_version")]
    schema_version: u32,
    #[serde(default)]
    entries: Vec<VocabEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    undone: Vec<UndoneWord>,
}

/// A word Onset wrote a term for by itself, and the user took that back: with Undo, or by writing
/// the word again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct UndoneWord {
    heard: String,
    term: String,
    times: u32,
}

#[derive(Debug, Clone)]
pub struct VocabStore {
    path: PathBuf,
}

impl VocabStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn list(&self) -> Result<Vec<VocabEntry>> {
        let doc: Option<VocabDocument> = read_json_if_exists(&self.path)?;
        Ok(doc.map(|doc| doc.entries).unwrap_or_default())
    }

    pub fn save(&self, entries: &[VocabEntry]) -> Result<()> {
        self.write(entries, self.all_undone())
    }

    /// How often the user has undone learning `term` for `heard`.
    pub fn undone(&self, heard: &str, term: &str) -> u32 {
        self.all_undone()
            .iter()
            .find(|word| word.heard == heard && word.term == term)
            .map_or(0, |word| word.times)
    }

    /// Saves `entries`, from which the user has just taken `term` learned for `heard`.
    pub fn save_undone(&self, entries: &[VocabEntry], heard: &str, term: &str) -> Result<()> {
        let mut undone = self.all_undone();
        match undone
            .iter_mut()
            .find(|word| word.heard == heard && word.term == term)
        {
            Some(word) => word.times += 1,
            None => undone.push(UndoneWord {
                heard: heard.to_owned(),
                term: term.to_owned(),
                times: 1,
            }),
        }
        self.write(entries, undone)
    }

    /// Every word the user has put back, with the term that had been written for it.
    pub fn put_back(&self) -> Vec<(String, String)> {
        let undone = self.all_undone().into_iter();
        undone.map(|word| (word.heard, word.term)).collect()
    }

    fn all_undone(&self) -> Vec<UndoneWord> {
        let doc: Option<VocabDocument> = read_json_if_exists(&self.path).unwrap_or_default();
        doc.map(|doc| doc.undone).unwrap_or_default()
    }

    fn write(&self, entries: &[VocabEntry], undone: Vec<UndoneWord>) -> Result<()> {
        let doc = VocabDocument {
            schema_version: CURRENT_SCHEMA_VERSION,
            entries: entries.to_vec(),
            undone,
        };
        write_json_atomic(&self.path, &doc)
    }
}
