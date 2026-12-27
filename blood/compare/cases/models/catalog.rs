use crate::table::Module;
use crate::texts::changed_json;
use crate::wire::Told;
use inflect_core::{ModelId, ModelKind};
use open_models::catalog::{builtin_catalog, builtin_catalog_by_kind, find_catalog_model, parse_catalog_json, recommended_llm_model, recommended_speech_model};

const FILE: &str = include_str!("../../../../crates/inflect-models/data/catalog.json");

pub fn cases(module: &mut Module) {
    let kinds = [ModelKind::Speech, ModelKind::Llm, ModelKind::Speaker];
    module.case("builtin", [0], |_| builtin_catalog().unwrap());
    module.case("of_kind", kinds, |&kind| builtin_catalog_by_kind(kind).unwrap());
    module.case("recommended", [ModelKind::Speech, ModelKind::Llm], |&kind| {
        if kind == ModelKind::Llm { recommended_llm_model() } else { recommended_speech_model() }.unwrap()
    });
    let mut ids: Vec<ModelId> = builtin_catalog().unwrap().into_iter().map(|spec| spec.id).collect();
    ids.extend(["", "nothing", " "].map(ModelId::new));
    module.case("find", ids, |id| find_catalog_model(id).unwrap());
    let words = module.literals().to_vec();
    let files = changed_json(&[FILE.to_owned()], &words, 3_000, &mut module.random());
    module.case("parsed", files, |text| Told::new(parse_catalog_json(text), Vec::new()));
}
