use crate::ids::{ModeId, ProviderId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModeKind {
    Raw,
    Clean,
    Professional,
    Custom {
        instructions: String,
    },
    /// A text message: the speaker's own words with fillers out and relaxed punctuation. Rules.
    Casual,
    /// A request to a coding assistant or a terminal, laid out as a prompt. Rules.
    Prompt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PolishBackend {
    Rules,
    Llm(ProviderId),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    pub id: ModeId,
    pub name: String,
    pub kind: ModeKind,
    pub polish: PolishBackend,
}

impl Mode {
    /// Every word as it was heard. Not in the mode list since Casual took its place: History
    /// entries from before, and the CLI, still name it.
    pub fn raw() -> Self {
        Self {
            id: ModeId::raw(),
            name: "Raw".to_owned(),
            kind: ModeKind::Raw,
            polish: PolishBackend::Rules,
        }
    }

    pub fn clean() -> Self {
        Self {
            id: ModeId::clean(),
            name: "Clean".to_owned(),
            kind: ModeKind::Clean,
            polish: PolishBackend::Rules,
        }
    }

    pub fn professional() -> Self {
        Self {
            id: ModeId::professional(),
            name: "Professional".to_owned(),
            kind: ModeKind::Professional,
            polish: PolishBackend::Llm(ProviderId::local()),
        }
    }

    /// A text message, written the way people text. First in the mode list, and the style an
    /// app rule picks for messages.
    pub fn casual() -> Self {
        Self {
            id: ModeId::casual(),
            name: "Casual".to_owned(),
            kind: ModeKind::Casual,
            polish: PolishBackend::Rules,
        }
    }

    /// Rules write it. A model on this computer may, where the user picks one for the mode: it
    /// says some lines better, and takes seconds for it.
    pub fn prompt() -> Self {
        Self {
            id: ModeId::prompt(),
            name: "Prompt".to_owned(),
            kind: ModeKind::Prompt,
            polish: PolishBackend::Rules,
        }
    }

    /// Whether a model has to follow the instructions of the mode. One made for dictation does
    /// only what Clean and Professional ask for.
    pub fn needs_instructions_followed(&self) -> bool {
        !matches!(self.kind, ModeKind::Clean | ModeKind::Professional)
    }

    /// Whether the mode cannot do what it says without the language model on this computer. Word
    /// rules write the built-in modes by themselves. Nothing but a model follows the instructions
    /// of a mode the user wrote.
    pub fn needs_local_model(&self) -> bool {
        matches!(self.kind, ModeKind::Custom { .. })
            && self.polish == PolishBackend::Llm(ProviderId::local())
    }

    /// The modes the list shows, in order.
    pub fn built_in() -> Vec<Self> {
        vec![
            Self::casual(),
            Self::clean(),
            Self::professional(),
            Self::prompt(),
        ]
    }

    /// A built-in mode by its id, including the unlisted Raw.
    pub fn built_in_by_id(id: &ModeId) -> Option<Self> {
        Self::built_in()
            .into_iter()
            .chain([Self::raw()])
            .find(|mode| &mode.id == id)
    }
}
