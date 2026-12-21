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
        let Some(doc): Option<VocabDocument> = read_json_if_exists(&self.path)? else {
            return Ok(Vec::new());
        };
        Ok(doc.entries)
    }

    pub fn save(&self, entries: &[VocabEntry]) -> Result<()> {
        let doc = VocabDocument {
            schema_version: CURRENT_SCHEMA_VERSION,
            entries: entries.to_vec(),
        };
        write_json_atomic(&self.path, &doc)
    }
}
