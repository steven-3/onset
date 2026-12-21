use inflect_core::{APP_BUNDLE_ID, InflectError, Result, SecretRef};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
pub const DEFAULT_KEYCHAIN_SERVICE: &str = APP_BUNDLE_ID;

#[derive(Debug, Clone)]
pub struct KeychainSecretStore {
    service: String,
}

impl Default for KeychainSecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl KeychainSecretStore {
    pub fn new() -> Self {
        Self {
            service: DEFAULT_KEYCHAIN_SERVICE.to_owned(),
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
        let account = validate_key(key)?;
        match get_generic_password(&self.service, account) {
            Ok(bytes) => {
                let secret = String::from_utf8(bytes).map_err(|err| {
                    InflectError::Io(format!(
                        "keychain entry '{account}' is not valid UTF-8: {err}"
                    ))
                })?;
                Ok(Some(secret))
            }
            Err(err) if err.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
            Err(err) => Err(InflectError::Io(format!(
                "keychain get failed for '{account}': {err}"
            ))),
        }
    }

    pub fn set(&self, key: &SecretRef, secret: &str) -> Result<()> {
        let account = validate_key(key)?;
        set_generic_password(&self.service, account, secret.as_bytes())
            .map_err(|err| InflectError::Io(format!("keychain set failed for '{account}': {err}")))
    }

    pub fn delete(&self, key: &SecretRef) -> Result<()> {
        let account = validate_key(key)?;
        match delete_generic_password(&self.service, account) {
            Ok(()) => Ok(()),
            Err(err) if err.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(()),
            Err(err) => Err(InflectError::Io(format!(
                "keychain delete failed for '{account}': {err}"
            ))),
        }
    }
}

fn validate_key(key: &SecretRef) -> Result<&str> {
    let account = key.as_str().trim();
    if account.is_empty() {
        return Err(InflectError::Io(
            "secret reference cannot be empty".to_owned(),
        ));
    }
    Ok(account)
}
