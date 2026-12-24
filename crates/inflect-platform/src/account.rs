//! The name of the person whose account Onset runs in.

/// The full name on the account, as the person or their computer's setup wrote it. `None` when
/// the system has none. It is for the end of the person's own mails: never log it or send it.
pub fn full_name() -> Option<String> {
    #[cfg(target_os = "macos")]
    let name = Some(objc2_foundation::NSFullUserName().to_string());
    #[cfg(target_os = "windows")]
    let name = crate::windows::account::full_name();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let name: Option<String> = None;
    name.map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    /// Only whether there is one: a test output must not hold a name.
    #[test]
    #[cfg(target_os = "macos")]
    fn the_account_on_a_mac_has_a_name() {
        let name = super::full_name();
        assert!(name.is_some_and(|name| name == name.trim() && !name.is_empty()));
    }
}
