use crate::table::Module;
use inflect_core::{InputHolder, SecretField, SecretWhy};
use serde_json::{Value, json};

const WHY: [SecretWhy; 7] = [
    SecretWhy::SaysSo,
    SecretWhy::SystemDialog,
    SecretWhy::Terminal,
    SecretWhy::OtherWindow,
    SecretWhy::NotMarked,
    SecretWhy::ElementUnknown,
    SecretWhy::FocusUnknown,
];
const HOLDERS: [InputHolder; 4] = [
    InputHolder::NotAsked,
    InputHolder::Unknown,
    InputHolder::System,
    InputHolder::OtherApp,
];

/// The Rust type is never written, so this is how the Blood one is.
pub fn as_json(field: &SecretField) -> Value {
    json!({
        "certain": field.certain,
        "why": field.why.as_str(),
        "holder": field.holder.as_str(),
        "role": field.role,
        "blocked_by": field.blocked_by,
    })
}

pub fn cases(module: &mut Module) {
    module.case("why", WHY.map(|why| why.as_str().to_owned()), Clone::clone);
    let holders = HOLDERS.map(|holder| holder.as_str().to_owned());
    module.case("holder", holders, Clone::clone);
    module.case("password", [true], |_| as_json(&SecretField::password()));
}
