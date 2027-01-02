//! Models: the ones that turn speech into text, the ones that rewrite on this device, and the
//! services that rewrite somewhere else.

use super::canvas::Type;
use super::edit::{Edit, chosen_rewriting_model};
use super::frame::{SHEET_SCROLL, notices};
use super::host::WindowCommand;
use super::icons::Icon;
use super::kit::{
    self, Kind, badge, button, explained_group, icon, named_row, page, paragraph, progress,
    row_button, sheet_buttons, words,
};
use super::model::{Confirm, Model, Msg, PAGE_SCROLL};
use super::node::{Len, MenuLine, Node, Pad, Paper, Role, Says};
use super::services;
use crate::first_run::problem_line;
use crate::model_setup::{ModelRole, ModelState, Problem};
use crate::settings_menu::SettingChange;
use inflect_core::copy::{
    CANCEL, DELETE, MODEL_CHECKING, MODEL_CONNECTING, MODEL_DELETE, MODEL_DELETE_ABOUT,
    MODEL_DOWNLOAD, MODEL_IN_USE, MODEL_NEXT, MODEL_USE, MODELS_REWRITING, MODELS_SPEECH,
    ModelLicense, PAGE_MODELS, TRY_AGAIN, delete_question, model_about, model_best_for,
    model_license, models_rewriting_about, models_speech_about,
};
use inflect_core::tokens::{colors, layout, space};
use inflect_core::{
    InstalledModel, LanguageModels, ModelKind, ModelSpec, SettingValue, language_model,
};

/// The setting that holds the speech model.
const SPEECH_MODEL_ID: &str = "speech_model";

pub fn view(model: &Model) -> Node {
    let broken = ModelState::Missing(Some(Problem::DoesNotLoad));
    // The row of the model says what the notice about its download says.
    let is_told_here = model.host.models.speech != broken
        && model.host.notice.as_ref().is_some_and(|notice| {
            matches!(
                notice.action,
                Some((
                    _,
                    WindowCommand::Download(_) | WindowCommand::CancelDownload(_)
                ))
            )
        });
    let mut body = notices(model);
    if is_told_here {
        body.remove(0);
    }
    let installed = |kind| model.installed.is_some() && model.has_model(kind);
    let speech = installed(ModelKind::Speech);
    let in_use = speech && in_use(model, ModelKind::Speech).is_some();
    body.push(explained_group(
        MODELS_SPEECH,
        models_speech_about(speech, in_use),
        rows(model, ModelKind::Speech),
    ));
    body.push(explained_group(
        MODELS_REWRITING,
        models_rewriting_about(LanguageModels::of(installed_models(model))),
        rows(model, ModelKind::Llm),
    ));
    body.push(services::group(model));
    page(PAGE_MODELS, [], PAGE_SCROLL, body)
}

/// The installed model that the engine takes. For speech, the one that is set, and the
/// recommended one when none is.
pub(super) fn in_use(model: &Model, kind: ModelKind) -> Option<&ModelSpec> {
    let here = installed_models(model);
    let settings = &model.host.settings;
    let chosen = settings.speech_model.as_ref();
    let found = match kind {
        ModelKind::Speech => here.iter().find(|it| {
            it.spec.kind == kind && chosen.map_or(it.spec.recommended, |id| it.spec.id == *id)
        }),
        ModelKind::Llm => language_model(here, chosen_rewriting_model(settings), false),
        ModelKind::Speaker => None,
    };
    found.map(|it| &it.spec)
}

fn installed_models(model: &Model) -> &[InstalledModel] {
    model.installed.as_deref().unwrap_or_default()
}

/// The models of the catalog, then the installed ones it does not have.
fn rows(model: &Model, kind: ModelKind) -> Vec<Node> {
    let installed: Vec<&ModelSpec> = installed_models(model)
        .iter()
        .map(|it| &it.spec)
        .filter(|it| it.kind == kind)
        .collect();
    let none_here = match kind {
        // Beside one made for dictation, Onset still looks after the one that follows instructions.
        ModelKind::Llm => {
            LanguageModels::of(installed_models(model)) != LanguageModels::FollowInstructions
        }
        ModelKind::Speech | ModelKind::Speaker => installed.is_empty(),
    };
    let of_catalog = model
        .catalog
        .iter()
        .enumerate()
        .filter(|(_, it)| it.kind == kind)
        .map(|(at, spec)| {
            let role = role_of(model, at, spec, none_here);
            if installed.iter().any(|it| it.id == spec.id)
                && !model.host.models.state(role).is_busy()
            {
                installed_row(model, spec)
            } else {
                missing_row(model, spec, role)
            }
        });
    let others = installed
        .iter()
        .filter(|it| !model.catalog.iter().any(|known| known.id == it.id))
        .map(|spec| installed_row(model, spec));
    of_catalog.chain(others).collect()
}

/// The recommended models are the ones Onset looks after while none of their kind is here. One
/// more beside an installed one is a download like any other.
fn role_of(model: &Model, at: usize, spec: &ModelSpec, none_here: bool) -> ModelRole {
    let other = ModelRole::Other(at as u8);
    if !spec.recommended {
        return other;
    }
    let own = match spec.kind {
        ModelKind::Speech => ModelRole::Speech,
        ModelKind::Llm => ModelRole::Rewrite,
        ModelKind::Speaker => return other,
    };
    let state = model.host.models.state(own);
    let other_runs = model.host.models.state(other).is_busy();
    if (none_here && !other_runs) || state.is_busy() || state == ModelState::Queued {
        own
    } else {
        other
    }
}

fn about(spec: &ModelSpec) -> String {
    let description = spec.description.as_deref().unwrap_or_default();
    model_about(description, spec.languages.len(), spec.size_bytes)
}

fn about_line(spec: &ModelSpec) -> Node {
    paragraph(about(spec), Type::Help, colors::MUTED).fill()
}

fn installed_row(model: &Model, spec: &ModelSpec) -> Node {
    let id = spec.id.as_str();
    let is_in_use = in_use(model, spec.kind).is_some_and(|it| it.id == spec.id);
    let delete = Msg::Confirm(Box::new(Confirm {
        title: delete_question(&spec.name),
        about: MODEL_DELETE_ABOUT.to_owned(),
        action: MODEL_DELETE,
        edit: Edit::DeleteModel(spec.id.clone(), spec.kind),
        back: None,
    }));
    let mut controls = vec![row_button(
        format!("delete-model.{id}"),
        Icon::Trash,
        &format!("{DELETE} {}", spec.name),
        delete.clone(),
    )];
    controls.push(if is_in_use {
        icon(Icon::Check, colors::TEXT)
    } else {
        let choose = match spec.kind {
            ModelKind::Speech => Msg::set(SettingChange {
                id: SPEECH_MODEL_ID,
                value: SettingValue::ListItem(Some(id.to_owned())),
            }),
            // The page has no rows for the speaker model, which nobody chooses.
            ModelKind::Llm | ModelKind::Speaker => {
                Msg::Edit(Edit::UseRewritingModel(spec.id.clone()))
            }
        };
        labelled_button(
            format!("use.{id}"),
            Kind::Other,
            None,
            MODEL_USE,
            spec,
            choose,
        )
    });
    let weight = if is_in_use {
        Type::LabelChosen
    } else {
        Type::Label
    };
    let mut says = Says::new(Role::Words, &spec.name).help(about(spec));
    if is_in_use {
        says.name = format!("{}, {MODEL_IN_USE}", spec.name);
    }
    named_row(
        vec![words(&spec.name, weight, colors::TEXT)],
        about_line(spec),
        controls,
    )
    .id(format!("model.{id}"))
    .paper(Paper::Row)
    .context(vec![MenuLine {
        label: DELETE.to_owned(),
        chosen: false,
        msg: Some(delete),
    }])
    .says(says)
    .enabled(model.host.editable)
}

fn missing_row(model: &Model, spec: &ModelSpec, role: ModelRole) -> Node {
    let id = spec.id.as_str();
    let state = model.host.models.state(role);
    let mut name = vec![words(&spec.name, Type::Label, colors::TEXT)];
    if let Some(best_for) = model_best_for(id) {
        name.push(badge(best_for));
    }
    let mut said = vec![about_line(spec)];
    let is_on_its_way = state.is_busy() || state == ModelState::Queued;
    let control = if is_on_its_way {
        let cancel = Msg::Ask(WindowCommand::CancelDownload(role));
        labelled_button(
            format!("cancel.{id}"),
            Kind::Other,
            None,
            CANCEL,
            spec,
            cancel,
        )
    } else {
        let failed = match state {
            // Said by the notice above, and by the words of an installed model.
            ModelState::Missing(Some(Problem::DoesNotLoad)) => None,
            ModelState::Missing(problem) => problem.map(problem_line),
            _ => None,
        };
        let label = if failed.is_some() {
            TRY_AGAIN
        } else {
            MODEL_DOWNLOAD
        };
        if let Some(why) = failed {
            said.push(
                paragraph(&why, Type::Help, colors::DANGER)
                    .fill()
                    .says(Says::new(Role::Words, why)),
            );
        }
        // Without a speech model, getting one is what this page is for.
        let kind = if role == ModelRole::Speech && !model.has_model(ModelKind::Speech) {
            Kind::Main
        } else {
            Kind::Other
        };
        let get = match model_license(&spec.license) {
            Some(license) => Msg::ShowLicense(role, license),
            None => Msg::Ask(WindowCommand::Download(role)),
        };
        labelled_button(
            format!("download.{id}"),
            kind,
            Some(Icon::Download),
            label,
            spec,
            get,
        )
        .enabled(!model.host.dictating)
    };
    let row = named_row(name, Node::column(said).gap(space::OPTICAL), vec![control])
        .id(format!("model.{id}"))
        .says(Says::new(Role::Words, &spec.name).help(about(spec)));
    if is_on_its_way {
        Node::column(vec![row, how_far(spec, state)])
    } else {
        row
    }
}

/// What the license of a model asks for, before its download.
pub fn license_sheet(model: &Model, role: ModelRole, license: &ModelLicense) -> Node {
    let read = button(
        "license",
        Kind::Quiet,
        None,
        license.read,
        Msg::Browse(license.page),
    );
    let get = Msg::DownloadLicensed(role);
    let inside = vec![
        paragraph(&license.about, Type::Label, colors::SECONDARY)
            .fill()
            .says(Says::new(Role::Words, &license.about)),
        sheet_buttons(
            Some(read),
            vec![
                button("cancel", Kind::Other, None, CANCEL, Msg::CloseSheet),
                button("get-licensed", Kind::Main, None, MODEL_DOWNLOAD, get)
                    .enabled(!model.host.dictating),
            ],
        ),
    ];
    let name = match role {
        ModelRole::Other(at) => model
            .catalog
            .get(at as usize)
            .map(|spec| spec.name.as_str()),
        ModelRole::Speech | ModelRole::Rewrite => None,
    };
    kit::sheet(name.unwrap_or(MODEL_DOWNLOAD), SHEET_SCROLL, inside)
}

/// How far a download is, under the row of its model.
pub(super) fn how_far(spec: &ModelSpec, state: ModelState) -> Node {
    let (percent, said) = match state {
        ModelState::Downloading(Some(percent)) => (Some(percent), format!("{percent}%")),
        ModelState::Checking => (Some(100), MODEL_CHECKING.to_owned()),
        ModelState::Queued => (None, MODEL_NEXT.to_owned()),
        _ => (None, MODEL_CONNECTING.to_owned()),
    };
    let says = words(&said, Type::Help, colors::MUTED);
    // The bar says the share. Anything else has to be read out.
    let says = if matches!(state, ModelState::Downloading(Some(_))) {
        // As wide as the longest share, so that the bar keeps its end.
        Node::row(vec![Node::space(Len::Fill, Len::Fit), says])
            .width(Len::Px(layout::CONTROL + space::SMALL))
    } else {
        says.says(Says::new(Role::Words, &said))
    };
    Node::row(vec![progress(&spec.name, percent), says])
        .fill()
        .gap(space::GAP)
        .pads(Pad {
            left: space::ROW,
            top: 0.0,
            right: space::ROW,
            bottom: space::CARD,
        })
}

/// A button whose word is the same in every row. A screen reader hears the model too.
pub(super) fn labelled_button(
    id: String,
    kind: Kind,
    symbol: Option<Icon>,
    label: &str,
    spec: &ModelSpec,
    msg: Msg,
) -> Node {
    button(id, kind, symbol, label, msg)
        .says(Says::new(Role::Button, format!("{label} {}", spec.name)))
}
