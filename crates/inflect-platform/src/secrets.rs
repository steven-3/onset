use inflect_core::{Result, SecretRef, SecretStore};

#[derive(Debug, Default)]
pub struct PlatformSecretStore {
    #[cfg(target_os = "macos")]
    inner: crate::macos::secrets::KeychainSecretStore,
    #[cfg(target_os = "windows")]
    inner: crate::windows::secrets::CredentialSecretStore,
}

impl PlatformSecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn with_service(service: impl Into<String>) -> Self {
        #[cfg(target_os = "macos")]
        {
            Self {
                inner: crate::macos::secrets::KeychainSecretStore::with_service(service),
            }
        }
        #[cfg(target_os = "windows")]
        {
            Self {
                inner: crate::windows::secrets::CredentialSecretStore::with_service(service),
            }
        }
    }
}

impl SecretStore for PlatformSecretStore {
    fn get(&self, key: &SecretRef) -> Result<Option<String>> {
        #[cfg(target_os = "macos")]
        {
            self.inner.get(key)
        }
        #[cfg(target_os = "windows")]
        {
            self.inner.get(key)
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::secret_get(key)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = key;
            Err(inflect_core::InflectError::not_implemented(
                "inflect-platform::secrets::get",
            ))
        }
    }

    fn set(&self, key: &SecretRef, secret: &str) -> Result<()> {
        #[cfg(target_os = "macos")]
        {
            self.inner.set(key, secret)
        }
        #[cfg(target_os = "windows")]
        {
            self.inner.set(key, secret)
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::secret_set(key, secret)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = (key, secret);
            Err(inflect_core::InflectError::not_implemented(
                "inflect-platform::secrets::set",
            ))
        }
    }

    fn delete(&self, key: &SecretRef) -> Result<()> {
        #[cfg(target_os = "macos")]
        {
            self.inner.delete(key)
        }
        #[cfg(target_os = "windows")]
        {
            self.inner.delete(key)
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::secret_delete(key)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = key;
            Err(inflect_core::InflectError::not_implemented(
                "inflect-platform::secrets::delete",
            ))
        }
    }
}
