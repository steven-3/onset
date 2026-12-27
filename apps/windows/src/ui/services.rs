//! The services that rewrite somewhere else: their group on the page Models, and the sheet that
//! connects one. A key goes to Windows Credential Manager and is never shown again.

use super::canvas::Type;
use super::edit::{Edit, Secret, key_of};
use super::frame::{SHEET_SCROLL, can_save, problem};
use super::icons::Icon;
use super::kit::{
    self, Kind, button, card, explained_group, icon, labelled, menu_button, paragraph, setting_row,
    sheet_buttons, words,
};
use super::model::{Confirm, Effect, Model, Msg, Sheet};
use super::node::{Field, FieldKind, MenuLine, Node, Role, Says};
use inflect_core::copy::{
    CANCEL, EDIT, MODELS_SERVICES, SAVE, SERVICE_CHOOSE, SERVICE_CONNECT, SERVICE_CONNECT_ANOTHER,
    SERVICE_CONNECT_ONE, SERVICE_DISCONNECT, SERVICE_DISCONNECT_ABOUT, SERVICE_KEEP_KEY,
    SERVICE_KEY, SERVICE_MODEL, SERVICE_NEEDS_KEY, SERVICE_NEEDS_MODEL, SERVICE_NEEDS_URL,
    SERVICE_TEST, SERVICE_TEST_ABOUT, SERVICE_TEST_NAME, SERVICE_TEST_SAVE_FIRST, SERVICE_TESTING,
    SERVICE_URL, models_services_about, service_disconnect_question, service_rewrites,
    service_used_for,
};
use inflect_core::tokens::{colors, space};
use inflect_core::{
    PROVIDER_PRESETS, PolishBackend, ProviderConfig, ProviderId, ProviderKind, ProviderProtocol,
    SecretRef, find_provider_preset,
};

pub const URL_FIELD: &str = "service-url";
pub const KEY_FIELD: &str = "service-key";
pub const MODEL_FIELD: &str = "service-model";

/// A server of the person's own that speaks as OpenAI does.
const CUSTOM: &str = "custom";
const CUSTOM_NAME: &str = "OpenAI-compatible";
const CUSTOM_URL: &str = "http://localhost:1234/v1";
const CUSTOM_MODEL: &str = "local-model";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceMsg {
    /// Opens the sheet of a service, connected or not.
    Open(String),
    Save,
    Disconnect,
    Test,
    /// What the test with this number found.
    Tested(u64, Verdict),
}

/// What a test of a connection found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub works: bool,
    pub name: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Test {
    None,
    Runs(u64),
    Done(Verdict),
}

/// The sheet of one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceSheet {
    /// As it is saved, or as it would be with nothing changed.
    config: ProviderConfig,
    connected: bool,
    needs_key: bool,
    /// `None` for a service whose address is known.
    url: Option<String>,
    key: Secret,
    model: String,
    test: Test,
}

impl ServiceSheet {
    fn new(id: &str, saved: Option<&ProviderConfig>) -> Option<Self> {
        let preset = find_provider_preset(id);
        let config = match (saved, preset) {
            (Some(saved), _) => saved.clone(),
            (None, Some(preset)) => {
                let key = preset.requires_api_key.then(|| key_ref(id));
                preset.to_config(None, key)
            }
            (None, None) if id == CUSTOM => ProviderConfig {
                id: ProviderId::new(CUSTOM),
                name: CUSTOM_NAME.to_owned(),
                kind: ProviderKind::OpenAiCompatible {
                    base_url: CUSTOM_URL.to_owned(),
                    model: CUSTOM_MODEL.to_owned(),
                    key: None,
                },
            },
            (None, None) => return None,
        };
        let needs_key = preset.is_some_and(|preset| preset.requires_api_key);
        let (url, model) = match &config.kind {
            ProviderKind::OpenAiCompatible {
                base_url, model, ..
            } => ((!needs_key).then(|| base_url.clone()), model.clone()),
            ProviderKind::Anthropic { model, .. } | ProviderKind::Gemini { model, .. } => {
                (None, model.clone())
            }
            // A ChatGPT plan is signed in to in the browser, and there is no page for that here yet.
            ProviderKind::LocalLlama { .. } | ProviderKind::ChatGpt { .. } => return None,
        };
        Some(Self {
            config,
            connected: saved.is_some(),
            needs_key,
            url,
            key: Secret::default(),
            model,
            test: Test::None,
        })
    }

    pub fn typed(&mut self, field: &str, words: String) {
        match field {
            URL_FIELD => self.url = Some(words),
            KEY_FIELD => self.key = Secret(words),
            _ => self.model = words,
        }
        self.test = Test::None;
    }

    fn has_key(&self) -> bool {
        self.connected && key_of(&self.config).is_some()
    }

    /// What is typed, ready to be saved, or what is still missing.
    fn written(&self) -> Result<ProviderConfig, &'static str> {
        let mut config = self.config.clone();
        let typed = self.model.trim();
        if let Some(url) = &self.url {
            let url = url.trim();
            let host = ["http://", "https://"]
                .iter()
                .find_map(|scheme| url.strip_prefix(scheme));
            if host.is_none_or(|host| host.is_empty() || host.contains(char::is_whitespace)) {
                return Err(SERVICE_NEEDS_URL);
            }
        }
        if self.needs_key && self.key.0.trim().is_empty() && !self.has_key() {
            return Err(SERVICE_NEEDS_KEY);
        }
        if typed.is_empty() {
            return Err(SERVICE_NEEDS_MODEL);
        }
        match &mut config.kind {
            ProviderKind::OpenAiCompatible {
                base_url,
                model,
                key,
            } => {
                if let Some(url) = &self.url {
                    url.trim().clone_into(base_url);
                }
                typed.clone_into(model);
                if key.is_none() && !self.key.0.trim().is_empty() {
                    *key = Some(key_ref(self.config.id.as_str()));
                }
            }
            ProviderKind::Anthropic { model, .. } | ProviderKind::Gemini { model, .. } => {
                typed.clone_into(model);
            }
            ProviderKind::LocalLlama { .. } | ProviderKind::ChatGpt { .. } => {}
        }
        Ok(config)
    }

    fn is_changed(&self) -> bool {
        !self.key.0.trim().is_empty() || self.written().as_ref() != Ok(&self.config)
    }
}

fn key_ref(id: &str) -> SecretRef {
    SecretRef::new(format!("provider.{id}"))
}

/// The services that are connected.
fn connected(model: &Model) -> impl Iterator<Item = &ProviderConfig> {
    let providers = model.host.settings.providers.iter();
    providers.filter(|it| it.id != ProviderId::local())
}

impl Model {
    pub(super) fn on_service(&mut self, msg: ServiceMsg) -> Vec<Effect> {
        if let ServiceMsg::Open(id) = msg {
            let saved = connected(self).find(|it| it.id.as_str() == id);
            let Some(sheet) = ServiceSheet::new(&id, saved) else {
                return Vec::new();
            };
            let first = match (sheet.needs_key, sheet.connected) {
                (true, false) => KEY_FIELD,
                (false, false) => URL_FIELD,
                _ => MODEL_FIELD,
            };
            self.open_sheet(Sheet::Service(sheet));
            return vec![Effect::Focus(first)];
        }
        let number = self.next_number();
        // A test may end while "Disconnect?" is open over the service it tests.
        let open = match &mut self.sheet {
            Some(Sheet::Confirm(confirm)) if matches!(msg, ServiceMsg::Tested(..)) => {
                confirm.back.as_deref_mut()
            }
            open => open.as_mut(),
        };
        let Some(Sheet::Service(sheet)) = open else {
            return Vec::new();
        };
        match msg {
            ServiceMsg::Open(_) => {}
            ServiceMsg::Save => {
                let key = Secret(sheet.key.0.trim().to_owned());
                match sheet.written() {
                    Ok(config) => return self.save(Edit::SaveService { config, key }),
                    Err(missing) => self.problem = Some(missing.to_owned()),
                }
            }
            ServiceMsg::Disconnect => {
                let confirm = Confirm {
                    title: service_disconnect_question(&sheet.config.name),
                    about: SERVICE_DISCONNECT_ABOUT.to_owned(),
                    action: SERVICE_DISCONNECT,
                    edit: Edit::Disconnect(sheet.config.id.clone()),
                    back: self.sheet.take().map(Box::new),
                };
                self.open_sheet(Sheet::Confirm(Box::new(confirm)));
            }
            ServiceMsg::Test => {
                sheet.test = Test::Runs(number);
                return vec![Effect::Test {
                    id: sheet.config.id.clone(),
                    number,
                }];
            }
            ServiceMsg::Tested(number, verdict) => {
                if sheet.test == Test::Runs(number) {
                    sheet.test = Test::Done(verdict);
                }
            }
        }
        Vec::new()
    }
}

/// The connected services, and the button that connects one more.
pub fn group(model: &Model) -> Node {
    let mut rows: Vec<Node> = connected(model)
        .map(|service| {
            let modes: Vec<String> = model
                .host
                .settings
                .modes
                .iter()
                .filter(|mode| mode.polish == PolishBackend::Llm(service.id.clone()))
                .map(|mode| mode.name.clone())
                .collect();
            let id = service.id.as_str().to_owned();
            let edit = button(
                format!("service.{id}"),
                Kind::Other,
                None,
                EDIT,
                Msg::Service(ServiceMsg::Open(id)),
            )
            .says(Says::new(Role::Button, format!("{EDIT} {}", service.name)));
            setting_row(&service.name, Some(&service_rewrites(&modes)), Some(edit))
        })
        .collect();
    let any = !rows.is_empty();
    let is_connected = |id: &str| connected(model).any(|it| it.id.as_str() == id);
    let menu: Vec<MenuLine> = PROVIDER_PRESETS
        .iter()
        .filter(|preset| preset.protocol() != ProviderProtocol::ChatGpt)
        .map(|preset| (preset.id, preset.name))
        .chain([(CUSTOM, CUSTOM_NAME)])
        .filter(|(id, _)| !is_connected(id))
        .map(|(id, name)| MenuLine {
            label: name.to_owned(),
            chosen: false,
            msg: Some(Msg::Service(ServiceMsg::Open(id.to_owned()))),
        })
        .collect();
    if !menu.is_empty() {
        let label = if any {
            SERVICE_CONNECT_ANOTHER
        } else {
            SERVICE_CONNECT_ONE
        };
        let choose = menu_button("connect", SERVICE_CHOOSE, label, "", menu);
        rows.push(setting_row(label, None, Some(choose)));
    }
    explained_group(MODELS_SERVICES, models_services_about(any), rows).enabled(model.host.editable)
}

pub fn sheet(model: &Model, sheet: &ServiceSheet) -> Node {
    let about = service_used_for(&sheet.config.name);
    let mut inside = vec![
        paragraph(&about, Type::Help, colors::MUTED)
            .fill()
            .says(Says::new(Role::Words, &about)),
    ];
    if let Some(url) = &sheet.url {
        inside.push(labelled(Field::new(URL_FIELD, SERVICE_URL, url)));
    }
    let keep = if sheet.has_key() {
        SERVICE_KEEP_KEY
    } else {
        ""
    };
    let key = Field::new(KEY_FIELD, SERVICE_KEY, &sheet.key.0).kind(FieldKind::Secret);
    inside.push(labelled(key.placeholder(keep)));
    inside.push(labelled(Field::new(
        MODEL_FIELD,
        SERVICE_MODEL,
        &sheet.model,
    )));
    if sheet.connected {
        inside.push(card(vec![test_row(model, sheet)]));
    }
    inside.extend(problem(model));
    let disconnect = sheet.connected.then(|| {
        let label = format!("{SERVICE_DISCONNECT}…");
        let msg = Msg::Service(ServiceMsg::Disconnect);
        button("disconnect", Kind::Danger, None, &label, msg).enabled(can_save(model))
    });
    let (save, ready) = if sheet.connected {
        (SAVE, sheet.is_changed())
    } else {
        (SERVICE_CONNECT, true)
    };
    inside.push(sheet_buttons(
        disconnect,
        vec![
            button("cancel", Kind::Other, None, CANCEL, Msg::CloseSheet),
            button(
                "save",
                Kind::Main,
                None,
                save,
                Msg::Service(ServiceMsg::Save),
            )
            .enabled(ready && can_save(model)),
        ],
    ));
    kit::sheet(&sheet.config.name, SHEET_SCROLL, inside)
}

fn test_row(model: &Model, sheet: &ServiceSheet) -> Node {
    let changed = sheet.is_changed();
    let runs = matches!(sheet.test, Test::Runs(_));
    let help = |line: &str| paragraph(line, Type::Help, colors::MUTED).fill();
    let mut said = vec![paragraph(SERVICE_TEST_NAME, Type::Label, colors::TEXT)];
    let mut read_out = SERVICE_TEST_NAME.to_owned();
    match &sheet.test {
        Test::Done(verdict) => {
            let (symbol, ink) = if verdict.works {
                (Icon::Check, colors::SUCCESS)
            } else {
                (Icon::Alert, colors::DANGER)
            };
            said.push(
                Node::row(vec![
                    icon(symbol, ink),
                    words(verdict.name, Type::Control, ink),
                ])
                .gap(space::TIGHT),
            );
            read_out = format!("{}. {}", verdict.name, verdict.detail);
            if !verdict.detail.is_empty() {
                said.push(help(&verdict.detail));
            }
        }
        _ if changed => said.push(help(SERVICE_TEST_SAVE_FIRST)),
        _ => said.push(help(SERVICE_TEST_ABOUT)),
    }
    let label = if runs { SERVICE_TESTING } else { SERVICE_TEST };
    let test = button(
        "test",
        Kind::Other,
        None,
        label,
        Msg::Service(ServiceMsg::Test),
    )
    .says(Says::new(Role::Button, SERVICE_TEST_NAME))
    .enabled(!changed && !runs && !model.host.dictating);
    Node::row(vec![
        Node::column(said)
            .fill()
            .gap(space::OPTICAL)
            .says(Says::new(Role::Words, read_out)),
        test,
    ])
    .fill()
    .gap(space::ROW)
    .pad(space::ROW, space::CARD)
}
