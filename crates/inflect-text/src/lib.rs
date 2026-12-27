pub mod accept;
mod casual;
mod common_words;
pub mod false_starts;
pub mod fillers;
pub mod format;
mod known_names;
pub mod learn;
mod letter;
mod meant;
mod nearby;
mod own_name;
mod phonetic;
mod pieces;
pub mod pipeline;
pub mod prompts;
mod request;
mod run_ons;
mod said_words;
mod smart;
mod sounds;
pub mod vocab;
mod vocab_support;

pub use accept::{
    AcceptanceDecision, ModelRewrite, RejectReason, accept_model_output, capitalized,
    check_model_output, cuts_from_model, dictation_model_may_help, edit_from_dictation_model,
    is_messy, model_may_cut, rewrite_from_model,
};
pub use false_starts::{
    FalseStartCandidate, FalseStartKind, accept_clean_false_start_output,
    detect_false_start_candidates, has_false_start_candidate,
};
pub use fillers::{remove_fillers, without_what_was_taken_back};
pub use known_names::names_to_know;
pub use learn::{
    CorrectionCandidate, Look, MergeOutcome, Noticed, Watched, extract_correction, forget,
    is_guard_of, merge_correction, raise_capitals, said_again, spelled_out, take_back, teach,
    teach_asked,
};
pub use letter::{Letter, lay_out_letter};
pub use meant::{announces_a_slip, build_correction_prompt, meant_by_model};
pub use nearby::{Nearby, go_on, names_to_hear};
pub use own_name::OwnName;
pub use pieces::{Piece, fit_between, pieces};
pub use pipeline::{
    Spoken, is_command_line, polish_for_place, polish_with_matcher, polish_with_matcher_with_hits,
    polish_with_rules, prepare_for_model, prepare_for_place, prompt_draft_for_place,
    smart_rules_fired,
};
pub use prompts::{PromptPair, build_dictation_prompt, build_mode_prompt, build_piece_prompt};
pub use request::{PromptDraft, PromptRewrite, prompt_instructions};
pub use smart::Formatting;
pub use vocab::{VocabMatchResult, VocabMatcher, vocabulary_hints};
