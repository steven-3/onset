use inflect_core::{
    Activation, HotkeyBinding, InflectError, ModeId, ModelId, Result, Settings, UpdateChannel,
};

pub fn config_get(settings: &Settings, key: Option<&str>) -> Result<String> {
    let Some(key) = key else {
        return serde_json::to_string_pretty(settings)
            .map_err(|err| InflectError::Io(format!("serialize settings: {err}")));
    };

    let value = match key {
        "mode" => settings.mode.0.clone(),
        "hotkey" => settings.hotkey.to_string(),
        "speech_model" => opt_str(settings.speech_model.as_ref().map(|m| m.as_str())),
        "mic_device" => opt_str(settings.mic_device.as_deref()),
        "activation" => match settings.activation {
            Activation::Hold => "hold".to_owned(),
            Activation::Toggle => "toggle".to_owned(),
            Activation::HoldAndDoubleTap => "hold_and_double_tap".to_owned(),
        },
        "llm_timeout_ms" => settings.llm_timeout_ms.to_string(),
        "sounds" => settings.sounds.to_string(),
        "launch_at_login" => settings.launch_at_login.to_string(),
        "learn_from_corrections" => settings.learn_from_corrections.to_string(),
        "smart_formatting" => settings.smart_formatting.to_string(),
        "app_styles.enabled" => settings.app_styles.enabled.to_string(),
        "live_words" => settings.live_words.to_string(),
        "paste.paste_at_cursor" => settings.paste.paste_at_cursor.to_string(),
        "paste.restore_clipboard" => settings.paste.restore_clipboard.to_string(),
        "warm.unload_after_idle_secs" => opt_u32(settings.warm.unload_after_idle_secs),
        "warm.preroll_ms" => settings.warm.preroll_ms.to_string(),
        "history.enabled" => settings.history.enabled.to_string(),
        "history.max_entries" => opt_u32(settings.history.max_entries),
        "history.retention_days" => opt_u32(settings.history.retention_days),
        "updates.channel" => settings.updates.channel.as_str().to_owned(),
        "updates.auto_check" => settings.updates.auto_check.to_string(),
        _ => {
            return Err(InflectError::Io(format!("unknown config key: {key}")));
        }
    };
    Ok(value)
}

pub fn config_set(settings: &mut Settings, key: &str, value: &str) -> Result<String> {
    match key {
        "mode" => {
            let mode_id = ModeId::new(value);
            if settings.find_mode(&mode_id).is_none() {
                return Err(InflectError::Io(format!("unknown mode: {value}")));
            }
            settings.mode = mode_id;
        }
        "hotkey" => {
            settings.hotkey = HotkeyBinding::parse(value)
                .map_err(|err| InflectError::Io(format!("invalid hotkey '{value}': {err}")))?;
        }
        "speech_model" => {
            settings.speech_model = parse_opt_string(value).map(ModelId::new);
        }
        "mic_device" => {
            settings.mic_device = parse_opt_string(value);
        }
        "activation" => {
            settings.activation = match value.to_ascii_lowercase().as_str() {
                "hold" => Activation::Hold,
                "toggle" => Activation::Toggle,
                "hold_and_double_tap" | "hold-and-double-tap" | "holdanddoubletap" => {
                    Activation::HoldAndDoubleTap
                }
                _ => {
                    return Err(InflectError::Io(format!(
                        "invalid activation '{value}' (expected hold, toggle, or hold_and_double_tap)"
                    )));
                }
            };
        }
        "llm_timeout_ms" => {
            settings.llm_timeout_ms = parse_u32(key, value)?;
        }
        "sounds" => {
            settings.sounds = parse_bool(key, value)?;
        }
        "launch_at_login" => {
            settings.launch_at_login = parse_bool(key, value)?;
        }
        "learn_from_corrections" => {
            settings.learn_from_corrections = parse_bool(key, value)?;
        }
        "smart_formatting" => {
            settings.smart_formatting = parse_bool(key, value)?;
        }
        "app_styles.enabled" => {
            settings.app_styles.enabled = parse_bool(key, value)?;
        }
        "live_words" => {
            settings.live_words = parse_bool(key, value)?;
        }
        "paste.paste_at_cursor" => {
            settings.paste.paste_at_cursor = parse_bool(key, value)?;
        }
        "paste.restore_clipboard" => {
            settings.paste.restore_clipboard = parse_bool(key, value)?;
        }
        "warm.unload_after_idle_secs" => {
            settings.warm.unload_after_idle_secs = parse_opt_u32(key, value)?;
        }
        "warm.preroll_ms" => {
            settings.warm.preroll_ms = parse_u32(key, value)?;
        }
        "history.enabled" => {
            settings.history.enabled = parse_bool(key, value)?;
        }
        "history.max_entries" => {
            settings.history.max_entries = parse_opt_u32(key, value)?;
        }
        "history.retention_days" => {
            settings.history.retention_days = parse_opt_u32(key, value)?;
        }
        "updates.channel" => {
            settings.updates.channel = UpdateChannel::parse(value).ok_or_else(|| {
                InflectError::Io(format!(
                    "invalid updates.channel '{value}' (expected stable or nightly)"
                ))
            })?;
        }
        "updates.auto_check" => {
            settings.updates.auto_check = parse_bool(key, value)?;
        }
        _ => {
            return Err(InflectError::Io(format!("unknown config key: {key}")));
        }
    }
    config_get(settings, Some(key))
}

fn opt_str(v: Option<&str>) -> String {
    v.map_or_else(|| "none".to_owned(), str::to_owned)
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
