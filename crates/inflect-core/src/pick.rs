//! What the user picked in a list of modes: Auto, which chooses by the app the words go to, or
//! one mode for every app. The one place that says what the two settings behind it mean together:
//! `app_styles.enabled` is Auto, and `mode` is the picked mode, or on Auto the mode of the apps no
//! rule names. Every list of modes shows [`Settings::picked`] and calls [`Settings::pick`].

use crate::history::AppContext;
use crate::ids::ModeId;
use crate::mode::ModeKind;
use crate::settings::Settings;
use crate::style::StyleChoice;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModePick {
    /// The app and the web page choose the mode (`AppStyles`).
    Auto,
    /// This mode, in every app.
    Mode(ModeId),
}

impl Settings {
    /// What a list of modes marks as picked. Raw promises every word in every app, so it is never
    /// a part of Auto, also in a settings file that has both.
    pub fn picked(&self) -> ModePick {
        if self.app_styles.enabled && !self.is_raw(&self.mode) {
            ModePick::Auto
        } else {
            ModePick::Mode(self.mode.clone())
        }
    }

    /// Picks Auto, or one mode for every app until Auto is picked again. Auto comes back with the
    /// rules and the mode for all other apps it had.
    pub fn pick(&mut self, pick: ModePick) {
        let was_auto = self.picked() == ModePick::Auto;
        match pick {
            ModePick::Auto if was_auto => {}
            ModePick::Auto => {
                self.mode = self.other_apps_mode();
                self.mode_for_other_apps = None;
                self.app_styles.enabled = true;
            }
            ModePick::Mode(id) => {
                if was_auto {
                    self.mode_for_other_apps = Some(self.mode.clone());
                }
                self.mode = id;
                self.app_styles.enabled = false;
            }
        }
    }

    /// The mode Auto uses, or would use, in an app no rule names.
    pub fn other_apps_mode(&self) -> ModeId {
        if self.picked() == ModePick::Auto {
            return self.mode.clone();
        }
        // Someone who had app styles off before Auto existed has only the picked mode.
        [self.mode_for_other_apps.as_ref(), Some(&self.mode)]
            .into_iter()
            .flatten()
            .find(|id| self.find_mode(id).is_some() && !self.is_raw(id))
            .cloned()
            .unwrap_or_else(ModeId::clean)
    }

    /// Changes the mode for all other apps, and not what is picked.
    pub fn set_other_apps_mode(&mut self, id: ModeId) {
        if self.picked() == ModePick::Auto {
            self.mode = id;
        } else {
            self.mode_for_other_apps = Some(id);
        }
    }

    /// The mode Auto uses, or would use, for a dictation into `app`.
    pub fn auto_choice(&self, app: Option<&AppContext>) -> StyleChoice {
        let mut auto = self.clone();
        auto.pick(ModePick::Auto);
        // As for a dictation: over a password field no rule applies.
        let known = app.filter(|app| !app.secret_field().is_some_and(|field| field.certain));
        let kind = auto.find_mode(&auto.mode).map(|mode| mode.kind);
        let style = auto
            .app_styles
            .style_for(&kind.unwrap_or(ModeKind::Clean), known);
        StyleChoice {
            app_name: app
                .map(|app| app.app_name.trim().to_owned())
                .filter(|name| !name.is_empty()),
            mode: style.as_ref().map_or(auto.mode, |s| s.style.mode_id()),
            style,
        }
    }

    fn is_raw(&self, id: &ModeId) -> bool {
        self.find_mode(id)
            .is_some_and(|mode| mode.kind == ModeKind::Raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str) -> AppContext {
        AppContext {
            bundle_id: Some(id.to_owned()),
            app_name: id.to_owned(),
            window_title: None,
            is_secure_field: false,
            secret: None,
            page: None,
        }
    }

    fn mode(id: &str) -> ModePick {
        ModePick::Mode(ModeId::new(id))
    }

    #[test]
    fn a_new_install_is_on_auto_with_clean_for_all_other_apps() {
        let settings = Settings::default();
        assert_eq!(settings.picked(), ModePick::Auto);
        assert_eq!(settings.other_apps_mode(), ModeId::clean());
        let in_app = |id| settings.auto_choice(Some(&app(id))).mode;
        assert_eq!(in_app("com.apple.mail"), ModeId::professional());
        assert_eq!(in_app("com.apple.Terminal"), ModeId::prompt());
        assert_eq!(in_app("com.apple.Notes"), ModeId::clean());
        assert_eq!(settings.auto_choice(None).mode, ModeId::clean());
    }

    #[test]
    fn a_picked_mode_counts_until_auto_is_picked_and_auto_comes_back_as_it_was() {
        let mut settings = Settings::default();
        settings.set_other_apps_mode(ModeId::professional());
        let auto = settings.clone();

        for id in ["casual", "prompt"] {
            settings.pick(mode(id));
            assert_eq!(settings.picked(), mode(id));
            assert!(!settings.app_styles.enabled);
            assert_eq!(settings.other_apps_mode(), ModeId::professional());
            // What Auto would do does not depend on the mode picked for now.
            let mail = settings.auto_choice(Some(&app("com.apple.mail")));
            assert_eq!(mail.style.unwrap().rule, "mail");
            assert_eq!(settings.auto_choice(None).mode, ModeId::professional());
        }
        settings.pick(ModePick::Auto);
        assert_eq!(settings, auto);
        settings.pick(ModePick::Auto);
        assert_eq!(settings, auto);
    }

    #[test]
    fn the_mode_for_other_apps_can_change_while_another_mode_is_picked() {
        let mut settings = Settings::default();
        settings.pick(mode("casual"));
        settings.set_other_apps_mode(ModeId::prompt());
        assert_eq!(settings.picked(), mode("casual"));
        settings.pick(ModePick::Auto);
        assert_eq!(settings.mode, ModeId::prompt());
    }

    /// A settings file from before Auto: styles on is Auto, styles off is the mode.
    #[test]
    fn a_settings_file_from_before_auto_lands_where_it_was() {
        let on: Settings =
            serde_json::from_str(r#"{"mode":"casual","app_styles":{"enabled":true}}"#).unwrap();
        assert_eq!(on.picked(), ModePick::Auto);
        assert_eq!(on.other_apps_mode(), ModeId::new("casual"));

        let off: Settings =
            serde_json::from_str(r#"{"mode":"casual","app_styles":{"enabled":false}}"#).unwrap();
        assert_eq!(off.picked(), mode("casual"));
        let mut auto = off;
        auto.pick(ModePick::Auto);
        assert_eq!(auto.other_apps_mode(), ModeId::new("casual"));
    }

    #[test]
    fn raw_is_never_a_part_of_auto() {
        let mut settings = Settings {
            mode: ModeId::raw(),
            ..Settings::default()
        };
        assert!(settings.app_styles.enabled);
        assert_eq!(settings.picked(), mode("raw"));
        settings.pick(ModePick::Auto);
        assert_eq!(settings.picked(), ModePick::Auto);
        assert_eq!(settings.mode, ModeId::clean());
    }

    #[test]
    fn a_deleted_mode_does_not_come_back_with_auto() {
        let mut settings = Settings::default();
        settings.set_other_apps_mode(ModeId::new("gone"));
        settings.pick(mode("casual"));
        settings.pick(ModePick::Auto);
        assert_eq!(settings.mode, ModeId::new("casual"));
    }

    #[test]
    fn over_a_password_field_auto_uses_the_mode_for_other_apps() {
        let mut terminal = app("com.apple.Terminal");
        terminal.is_secure_field = true;
        let choice = Settings::default().auto_choice(Some(&terminal));
        assert_eq!((choice.style, choice.mode), (None, ModeId::clean()));
    }
}
