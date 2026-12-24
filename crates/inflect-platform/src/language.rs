/// The first of the languages the user set for this computer, as a tag such as `en-US`.
pub fn first_language() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        use objc2_core_foundation::{CFLocale, CFString};
        let languages = CFLocale::preferred_languages()?;
        // SAFETY: the array of preferred languages holds strings.
        let languages = unsafe { languages.cast_unchecked::<CFString>() };
        languages.get(0).map(|tag| tag.to_string())
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
        // Tags that each end in a zero, and one more zero after the last.
        let mut tags = [0u16; 512];
        let mut length = tags.len() as u32;
        let mut count = 0;
        // SAFETY: `length` is the size of `tags`, and the call writes no more than that.
        let read = unsafe {
            GetUserPreferredUILanguages(
                MUI_LANGUAGE_NAME,
                &mut count,
                tags.as_mut_ptr(),
                &mut length,
            )
        };
        if read == 0 || count == 0 {
            return None;
        }
        let end = tags.iter().position(|&unit| unit == 0)?;
        String::from_utf16(&tags[..end]).ok()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LANG"))
            .ok()
            .filter(|tag| !matches!(tag.as_str(), "" | "C" | "POSIX" | "C.UTF-8"))
    }
}
