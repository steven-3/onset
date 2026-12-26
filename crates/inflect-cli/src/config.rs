use inflect_core::{
    HotkeyBinding, InflectError, Result, SettingKind, SettingValue, Settings, WarmPolicy,
    get_setting, set_setting, setting_descriptor, setting_descriptors,
};

pub fn config_list(settings: &Settings) -> String {
    let descriptors = setting_descriptors();
    let mut rows: Vec<(String, String, String, String)> = Vec::with_capacity(descriptors.len());
    for desc in descriptors {
        let current = get_setting(settings, desc.id)
            .map(|v| v.format_cli())
            .unwrap_or_else(|_| "?".to_owned());
        rows.push((
            desc.id.to_owned(),
            desc.kind.cli_label(),
            current,
            desc.default.format_cli(),
        ));
    }

    let id_w = rows.iter().map(|r| r.0.len()).max().unwrap_or(2).max(2);
    let kind_w = rows.iter().map(|r| r.1.len()).max().unwrap_or(4).max(4);
    let val_w = rows.iter().map(|r| r.2.len()).max().unwrap_or(5).max(5);

    let mut out = format!(
        "{:<id_w$}  {:<kind_w$}  {:<val_w$}  DEFAULT\n",
        "ID", "KIND", "VALUE"
    );
    for (id, kind, value, default) in rows {
        out.push_str(&format!(
            "{:<id_w$}  {:<kind_w$}  {:<val_w$}  {}\n",
            id, kind, value, default
        ));
    }
    out.trim_end_matches('\n').to_owned()
}

pub fn config_get(settings: &Settings, key: Option<&str>) -> Result<String> {
    let Some(key) = key else {
        return serde_json::to_string_pretty(settings)
            .map_err(|err| InflectError::Io(format!("serialize settings: {err}")));
    };

    if setting_descriptor(key).is_some() {
        return Ok(get_setting(settings, key)?.format_cli());
    }

    // CLI-only internal settings listed in `NON_USER_FACING_SETTINGS`.
    let value = match key {
        "llm_timeout_ms" => settings.llm_timeout_ms.to_string(),
        "warm.preroll_ms" => settings.warm.preroll_ms.to_string(),
        "history.max_entries" => opt_u32(settings.history.max_entries),
        _ => {
            return Err(InflectError::Io(format!("unknown config key: {key}")));
        }
    };
    Ok(value)
}

pub fn config_set(settings: &mut Settings, key: &str, value: &str) -> Result<String> {
    // The app registers itself with the system and reads the setting back from there.
    if key == "launch_at_login" {
        return Err(InflectError::Io(
            "launch_at_login can only be changed in the Settings of the Onset app".to_owned(),
        ));
    }
    if let Some(desc) = setting_descriptor(key) {
        let typed = parse_for_kind(key, &desc.kind, value)?;
        set_setting(settings, key, typed)?;
        return Ok(get_setting(settings, key)?.format_cli());
    }

    // CLI-only internal settings listed in `NON_USER_FACING_SETTINGS`.
    match key {
        "llm_timeout_ms" => {
            settings.llm_timeout_ms = parse_u32(key, value)?;
        }
        "warm.preroll_ms" => {
            settings.warm.preroll_ms = parse_u32(key, value)?;
        }
        "history.max_entries" => {
            settings.history.max_entries = parse_opt_u32(key, value)?;
        }
        _ => {
            return Err(InflectError::Io(format!("unknown config key: {key}")));
        }
    }
    config_get(settings, Some(key))
}

fn parse_for_kind(key: &str, kind: &SettingKind, raw: &str) -> Result<SettingValue> {
    match kind {
        SettingKind::Switch => Ok(SettingValue::Bool(parse_bool(key, raw)?)),
        SettingKind::Choice { choices } => {
            let trimmed = raw.trim();
            // Accept boolean spellings for boolean-backed choices such as `paste.paste_at_cursor`.
            if choices.len() == 2
                && choices.iter().any(|c| c.id == "true")
                && choices.iter().any(|c| c.id == "false")
                && let Ok(b) = parse_bool(key, trimmed)
            {
                return Ok(SettingValue::Choice(b.to_string()));
            }
            let normalized = trimmed
                .chars()
                .filter(|ch| *ch != '-' && *ch != '_' && !ch.is_whitespace())
                .flat_map(char::to_lowercase)
                .collect::<String>();
            if let Some(matched) = choices.iter().find(|c| {
                c.id.eq_ignore_ascii_case(trimmed)
                    || c.id
                        .chars()
                        .filter(|ch| *ch != '-' && *ch != '_')
                        .flat_map(char::to_lowercase)
                        .collect::<String>()
                        == normalized
            }) {
                return Ok(SettingValue::Choice(matched.id.to_owned()));
            }
            Ok(SettingValue::Choice(trimmed.to_ascii_lowercase()))
        }
        SettingKind::Number {
            nullable,
            automatic_label,
            ..
        } => {
            if automatic_label.is_some() && raw.trim().eq_ignore_ascii_case("automatic") {
                Ok(SettingValue::Number(Some(WarmPolicy::AUTOMATIC)))
            } else if *nullable {
                Ok(SettingValue::Number(parse_opt_u32(key, raw)?))
            } else {
                Ok(SettingValue::Number(Some(parse_u32(key, raw)?)))
            }
        }
        SettingKind::Shortcut => {
            let binding = HotkeyBinding::parse(raw)
                .map_err(|err| InflectError::Io(format!("invalid hotkey '{raw}': {err}")))?;
            Ok(SettingValue::Shortcut(binding))
        }
        SettingKind::PlatformList { nullable, .. } => {
            if *nullable {
                Ok(SettingValue::ListItem(parse_opt_string(raw)))
            } else {
                Ok(SettingValue::ListItem(Some(raw.trim().to_owned())))
            }
        }
    }
}

fn opt_u32(v: Option<u32>) -> String {
    v.map_or_else(|| "none".to_owned(), |n| n.to_string())
}

fn parse_opt_string(v: &str) -> Option<String> {
    let trimmed = v.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") || trimmed == "null" {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn parse_bool(key: &str, v: &str) -> Result<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        _ => Err(InflectError::Io(format!("invalid boolean for {key}: {v}"))),
    }
}

fn parse_u32(key: &str, v: &str) -> Result<u32> {
    v.trim()
        .parse::<u32>()
        .map_err(|_| InflectError::Io(format!("invalid integer for {key}: {v}")))
}

fn parse_opt_u32(key: &str, v: &str) -> Result<Option<u32>> {
    let trimmed = v.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") || trimmed == "null" {
        return Ok(None);
    }
    parse_u32(key, trimmed).map(Some)
}
