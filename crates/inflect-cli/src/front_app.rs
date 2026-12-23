//! `--app`: the app a dictation's words go to, fixed for a measurement, so a run can measure
//! the style a rule chooses for it whatever is really in front.

use inflect_core::{AppContext, FrontApp, Result};

/// Runs the real lookup, so a session costs what it would, and answers with the fixed app.
/// A password field the real lookup finds still counts, unless `plain_field` says to report
/// the field as plain text: a system password dialog turns secure input on for every app, which
/// would keep any rule from applying while it is open.
pub struct FixedFrontApp {
    pub real: Box<dyn FrontApp>,
    pub plain_field: bool,
    pub app: AppContext,
}

impl FrontApp for FixedFrontApp {
    fn account_name(&self) -> Option<String> {
        self.real.account_name()
    }

    fn current(&self) -> Result<Option<AppContext>> {
        let secure = self
            .real
            .current()?
            .is_some_and(|front| front.is_secure_field)
            && !self.plain_field;
        Ok(Some(AppContext {
            is_secure_field: secure,
            window_title: self.app.window_title.clone().filter(|_| !secure),
            ..self.app.clone()
        }))
    }
}
