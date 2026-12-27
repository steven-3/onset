use crate::table::Module;

use open_text::RejectReason;
use open_text::accept::has_added_markup;
use inflect_core::ModeKind;
use serde::{Deserialize, Serialize};

const REASONS: [RejectReason; 17] = [
    RejectReason::Empty,
    RejectReason::PreambleOrMeta,
    RejectReason::AnsweredInput,
    RejectReason::LengthDrift,
    RejectReason::ChangedNumbers,
    RejectReason::ChangedNegation,
    RejectReason::ChangedLiteral,
    RejectReason::LostLayout,
    RejectReason::ChangedListItem,
    RejectReason::DroppedName,
    RejectReason::DroppedContent,
    RejectReason::AddedContent,
    RejectReason::AddedMarkup,
    RejectReason::ChangedCertainty,
    RejectReason::ChangedActor,
    RejectReason::ChangedOrder,
    RejectReason::SelfCorrection,
];

#[derive(Serialize, Deserialize)]
struct Edit {
    raw: String,
    wrote: String,
}

pub fn cases(module: &mut Module) {
    module.case("reasons", [0], |_: &u8| {
        REASONS.map(|reason| [reason.as_str(), reason.as_str_for_part()])
    });
    let mut random = module.random();
    let edits = module.some_texts(3_000).into_iter().map(|raw| {
        let mark = random.pick(&["```", "**", "*", "<strong>", "</strong>", ""]);
        Edit {
            wrote: format!("{mark}{raw}{mark}"),
            raw: if random.one_in(3) { format!("{mark}{raw}") } else { raw },
        }
    });
    module.case("has_added_markup", edits.collect::<Vec<_>>(), |edit| {
        has_added_markup(&edit.raw, &edit.wrote, &ModeKind::Clean)
    });
}
