use crate::windows::secrets_logic::{
    DEFAULT_CREDENTIAL_SERVICE, build_credential_target, classify_cred_delete_error,
    classify_cred_read_error, decode_secret_blob, validate_secret_blob,
};
use inflect_core::{InflectError, Result, SecretRef};
use std::ptr;
use std::slice;
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};

struct OwnedCredential(*mut CREDENTIALW);

impl Drop for OwnedCredential {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Pointer returned by `CredReadW` must be freed with `CredFree`.
            unsafe {
                CredFree(self.0.cast());
            }
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[derive(Debug, Clone)]
pub struct CredentialSecretStore {
    service: String,
}

impl Default for CredentialSecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl CredentialSecretStore {
    pub fn new() -> Self {
        Self {
            service: DEFAULT_CREDENTIAL_SERVICE.to_owned(),
        }
    }

    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    pub fn service(&self) -> &str {
        &self.service
    }

    pub fn get(&self, key: &SecretRef) -> Result<Option<String>> {
        let target = build_credential_target(&self.service, key)?;
        let target_w = to_wide(&target.target_name);
        let mut raw_ptr: *mut CREDENTIALW = ptr::null_mut();

        // SAFETY: `target_w` is NUL-terminated UTF-16; `CredReadW` allocates `*mut CREDENTIALW`.
        let ok = unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw_ptr) };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            return classify_cred_read_error(&target.account, err);
        }

        let owned = OwnedCredential(raw_ptr);
        // SAFETY: `CredReadW` succeeded and returned a non-null `CREDENTIALW`.
        let cred = unsafe { &*owned.0 };
        let bytes = if cred.CredentialBlobSize == 0 || cred.CredentialBlob.is_null() {
            &[][..]
        } else {
            // SAFETY: `CredentialBlob` is valid for `CredentialBlobSize` bytes until `CredFree`.
            unsafe { slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize) }
        };
        let secret = decode_secret_blob(&target.account, bytes)?;
        Ok(Some(secret))
    }

    pub fn set(&self, key: &SecretRef, secret: &str) -> Result<()> {
        let target = build_credential_target(&self.service, key)?;
        let blob_slice = validate_secret_blob(&target.account, secret)?;

        let mut target_w = to_wide(&target.target_name);
        let mut user_w = target.user_name.as_deref().map(to_wide);
        let mut blob = blob_slice.to_vec();

        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target_w.as_mut_ptr(),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: if blob.is_empty() {
                ptr::null_mut()
            } else {
                blob.as_mut_ptr()
            },
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: user_w
                .as_mut()
                .map_or(ptr::null_mut(), |buf| buf.as_mut_ptr()),
            ..CREDENTIALW::default()
        };

        // SAFETY: All pointers inside `cred` point to live buffers for the duration of `CredWriteW`.
        let ok = unsafe { CredWriteW(&cred, 0) };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            return Err(InflectError::Io(format!(
                "Windows Credential Manager write failed for '{}' (win32 error {err})",
                target.account
            )));
        }
        Ok(())
    }

    pub fn delete(&self, key: &SecretRef) -> Result<()> {
        let target = build_credential_target(&self.service, key)?;
        let target_w = to_wide(&target.target_name);
        // SAFETY: `target_w` is NUL-terminated UTF-16.
        let ok = unsafe { CredDeleteW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            return classify_cred_delete_error(&target.account, err);
        }
        Ok(())
    }
}

pub fn secret_get(key: &SecretRef) -> Result<Option<String>> {
    CredentialSecretStore::new().get(key)
}

pub fn secret_set(key: &SecretRef, secret: &str) -> Result<()> {
    CredentialSecretStore::new().set(key, secret)
}

pub fn secret_delete(key: &SecretRef) -> Result<()> {
    CredentialSecretStore::new().delete(key)
}
