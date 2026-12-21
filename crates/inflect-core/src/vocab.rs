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
}
