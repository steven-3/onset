use inflect_core::{APP_BUNDLE_ID, InflectError, Result, SecretRef};

pub const DEFAULT_CREDENTIAL_SERVICE: &str = APP_BUNDLE_ID;
pub const MAX_CREDENTIAL_BLOB_BYTES: usize = 2_560;
pub const MAX_GENERIC_TARGET_NAME_UTF16: usize = 32_767;
pub const MAX_USERNAME_UTF16: usize = 513;
pub const WIN32_ERROR_NOT_FOUND: u32 = 1_168;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialTarget {
    pub target_name: String,
    pub account: String,
    pub user_name: Option<String>,
}

fn encode_target_component(raw: &str) -> String {
    let mut encoded = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-' | b'_')
        {
            encoded.push(char::from(byte));
        } else {
            use std::fmt::Write;
            let _ = write!(encoded, "%{byte:02x}");
        }
    }
    encoded
}

pub fn build_credential_target(service: &str, key: &SecretRef) -> Result<CredentialTarget> {
    let service = service.trim();
    if service.is_empty() {
        return Err(InflectError::Io(
            "credential service name cannot be empty".to_owned(),
        ));
    }
    if service.contains('\0') {
        return Err(InflectError::Io(
            "credential service name cannot contain NUL characters".to_owned(),
        ));
    }

    let account = key.as_str().trim();
    if account.is_empty() {
        return Err(InflectError::Io(
            "secret reference cannot be empty".to_owned(),
        ));
    }
    if account.contains('\0') {
        return Err(InflectError::Io(
            "secret reference cannot contain NUL characters".to_owned(),
        ));
    }

    let target_name = format!(
        "{}/{}",
        encode_target_component(service),
        encode_target_component(account)
    );
    let target_utf16_len = target_name.encode_utf16().count() + 1;
    if target_utf16_len > MAX_GENERIC_TARGET_NAME_UTF16 {
        return Err(InflectError::Io(format!(
            "credential target name exceeds Windows limit of {MAX_GENERIC_TARGET_NAME_UTF16} UTF-16 code units"
        )));
    }

    let account_utf16_len = account.encode_utf16().count() + 1;
    let user_name = (account_utf16_len <= MAX_USERNAME_UTF16).then(|| account.to_owned());

    Ok(CredentialTarget {
        target_name,
        account: account.to_owned(),
        user_name,
    })
}

pub fn validate_secret_blob<'a>(account: &str, secret: &'a str) -> Result<&'a [u8]> {
    let bytes = secret.as_bytes();
    if bytes.len() > MAX_CREDENTIAL_BLOB_BYTES {
        return Err(InflectError::Io(format!(
            "secret for '{account}' is {} bytes, exceeding Windows Credential Manager limit of {MAX_CREDENTIAL_BLOB_BYTES} bytes",
            bytes.len()
        )));
    }
    Ok(bytes)
}

pub fn decode_secret_blob(account: &str, bytes: &[u8]) -> Result<String> {
    String::from_utf8(bytes.to_vec()).map_err(|err| {
        InflectError::Io(format!(
            "Windows Credential Manager entry '{account}' is not valid UTF-8: {err}"
        ))
    })
}

pub fn classify_cred_read_error(account: &str, error_code: u32) -> Result<Option<String>> {
    if error_code == WIN32_ERROR_NOT_FOUND {
        Ok(None)
    } else {
        Err(InflectError::Io(format!(
            "Windows Credential Manager read failed for '{account}' (win32 error {error_code})"
        )))
    }
}

pub fn classify_cred_delete_error(account: &str, error_code: u32) -> Result<()> {
    if error_code == WIN32_ERROR_NOT_FOUND {
        Ok(())
    } else {
        Err(InflectError::Io(format!(
            "Windows Credential Manager delete failed for '{account}' (win32 error {error_code})"
        )))
    }
}
