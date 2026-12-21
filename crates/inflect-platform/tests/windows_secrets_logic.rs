// Failure modes covered:
// 1. Blank service/key or embedded NUL silently truncates Win32 wide strings and collides credentials.
// 2. Secret above `CRED_MAX_CREDENTIAL_BLOB_SIZE` (2560 bytes) — including multi-byte UTF-8 under 2560 chars — is not rejected before `CredWriteW`.
// 3. Invalid UTF-8 bytes from Credential Manager panic or leak raw secret material.
// 4. `ERROR_NOT_FOUND` (1168) is treated as an error instead of `Ok(None)` on read or `Ok(())` on delete.
// 5. Long account names exceeding `CRED_MAX_USERNAME_LENGTH` fail instead of omitting the optional `UserName`, or target names exceeding `CRED_MAX_GENERIC_TARGET_NAME_LENGTH` are passed unvalidated.

use inflect_core::{APP_BUNDLE_ID, InflectError, SecretRef};
use inflect_platform::windows::secrets_logic::{
    DEFAULT_CREDENTIAL_SERVICE, MAX_CREDENTIAL_BLOB_BYTES, MAX_GENERIC_TARGET_NAME_UTF16,
    MAX_USERNAME_UTF16, WIN32_ERROR_NOT_FOUND, build_credential_target, classify_cred_delete_error,
    classify_cred_read_error, decode_secret_blob, validate_secret_blob,
};

#[test]
fn formats_target_names_mirroring_macos_service_and_rejects_invalid_inputs() {
    assert_eq!(DEFAULT_CREDENTIAL_SERVICE, APP_BUNDLE_ID);

    let target = build_credential_target(
        DEFAULT_CREDENTIAL_SERVICE,
        &SecretRef::new("  openai-key  "),
    )
    .expect("valid target");
    assert_eq!(target.account, "openai-key");
    assert_eq!(target.target_name, format!("{APP_BUNDLE_ID}/openai-key"));
    assert_eq!(target.user_name.as_deref(), Some("openai-key"));

    // Custom service (e.g. smoke test isolation).
    let custom = build_credential_target("app.onset.mac.smoke.42", &SecretRef::new("k")).unwrap();
    assert_eq!(custom.target_name, "app.onset.mac.smoke.42/k");

    // Empty or whitespace-only key or service rejected.
    assert!(matches!(
        build_credential_target(DEFAULT_CREDENTIAL_SERVICE, &SecretRef::new("   ")),
        Err(InflectError::Io(_))
    ));
    assert!(matches!(
        build_credential_target("   ", &SecretRef::new("openai-key")),
        Err(InflectError::Io(_))
    ));

    // Embedded NUL in service or account rejected.
    assert!(matches!(
        build_credential_target("svc\0bad", &SecretRef::new("key")),
        Err(InflectError::Io(_))
    ));
    assert!(matches!(
        build_credential_target("svc", &SecretRef::new("key\0tail")),
        Err(InflectError::Io(_))
    ));

    // Long account exceeding optional UserName limit still succeeds with `user_name = None`.
    let long_account = "a".repeat(MAX_USERNAME_UTF16 + 10);
    let long_target =
        build_credential_target(DEFAULT_CREDENTIAL_SERVICE, &SecretRef::new(&long_account))
            .expect("valid target with omitted username");
    assert_eq!(long_target.user_name, None);

    // Target exceeding CRED_MAX_GENERIC_TARGET_NAME_LENGTH rejected.
    let huge_account = "x".repeat(MAX_GENERIC_TARGET_NAME_UTF16);
    assert!(matches!(
        build_credential_target(DEFAULT_CREDENTIAL_SERVICE, &SecretRef::new(&huge_account)),
        Err(InflectError::Io(_))
    ));
}

#[test]
fn target_names_never_collide_across_case_or_slashes_while_staying_readable() {
    // Ordinary lowercase names stay clean and readable.
    let plain = build_credential_target("app.onset.mac", &SecretRef::new("openai-key")).unwrap();
    assert_eq!(plain.target_name, "app.onset.mac/openai-key");

    // Case-distinct keys must produce distinct targets even under case-insensitive matching.
    let upper = build_credential_target("app.onset.mac", &SecretRef::new("provider.A")).unwrap();
    let lower = build_credential_target("app.onset.mac", &SecretRef::new("provider.a")).unwrap();
    assert_ne!(
        upper.target_name.to_lowercase(),
        lower.target_name.to_lowercase()
    );

    // Slashes in service vs key must never collide.
    let slash_in_svc = build_credential_target("a/b", &SecretRef::new("c")).unwrap();
    let slash_in_key = build_credential_target("a", &SecretRef::new("b/c")).unwrap();
    assert_ne!(
        slash_in_svc.target_name.to_lowercase(),
        slash_in_key.target_name.to_lowercase()
    );

    // Literal percent sequence cannot collide with an escaped uppercase letter.
    let literal_pct =
        build_credential_target("app.onset.mac", &SecretRef::new("provider.%41")).unwrap();
    assert_ne!(
        upper.target_name.to_lowercase(),
        literal_pct.target_name.to_lowercase()
    );

    // Unicode case variants must stay distinct too.
    let unicode_lower = build_credential_target("app.onset.mac", &SecretRef::new("café")).unwrap();
    let unicode_upper = build_credential_target("app.onset.mac", &SecretRef::new("CAFÉ")).unwrap();
    assert_ne!(
        unicode_lower.target_name.to_lowercase(),
        unicode_upper.target_name.to_lowercase()
    );
}

#[test]
fn enforces_credential_blob_byte_limit_and_validates_utf8_on_read() {
    assert_eq!(MAX_CREDENTIAL_BLOB_BYTES, 2_560);

    // Empty secret and exact 2560-byte ASCII secret pass.
    assert_eq!(validate_secret_blob("k", "").unwrap(), b"");
    let exact_ascii = "a".repeat(MAX_CREDENTIAL_BLOB_BYTES);
    assert_eq!(
        validate_secret_blob("k", &exact_ascii).unwrap().len(),
        MAX_CREDENTIAL_BLOB_BYTES
    );

    // 2561 ASCII bytes rejected with clear error mentioning the limit.
    let over_ascii = "a".repeat(MAX_CREDENTIAL_BLOB_BYTES + 1);
    let err = validate_secret_blob("openai", &over_ascii).unwrap_err();
    match err {
        InflectError::Io(msg) => {
            assert!(msg.contains("2561"), "msg={msg}");
            assert!(msg.contains("2560"), "msg={msg}");
        }
        other => panic!("unexpected error variant: {other:?}"),
    }

    // Multi-byte UTF-8: 640 4-byte emoji = 2560 bytes (passes); 641 emoji = 2564 bytes (rejected).
    let exact_utf8 = "🔑".repeat(640);
    assert_eq!(exact_utf8.len(), 2_560);
    assert!(validate_secret_blob("k", &exact_utf8).is_ok());

    let over_utf8 = "🔑".repeat(641);
    assert_eq!(over_utf8.chars().count(), 641);
    assert_eq!(over_utf8.len(), 2_564);
    assert!(matches!(
        validate_secret_blob("k", &over_utf8),
        Err(InflectError::Io(_))
    ));

    // Valid UTF-8 decodes cleanly; invalid UTF-8 errors without panicking.
    assert_eq!(
        decode_secret_blob("k", b"sk-test-123").unwrap(),
        "sk-test-123"
    );
    assert_eq!(decode_secret_blob("k", b"").unwrap(), "");
    assert!(matches!(
        decode_secret_blob("k", &[0xFF, 0xFE]),
        Err(InflectError::Io(_))
    ));
}

#[test]
fn classifies_missing_credentials_as_none_and_idempotent_delete() {
    assert_eq!(
        classify_cred_read_error("openai", WIN32_ERROR_NOT_FOUND).unwrap(),
        None
    );
    assert!(classify_cred_delete_error("openai", WIN32_ERROR_NOT_FOUND).is_ok());

    assert!(matches!(
        classify_cred_read_error("openai", 5),
        Err(InflectError::Io(msg)) if msg.contains("openai") && msg.contains('5')
    ));
    assert!(matches!(
        classify_cred_delete_error("openai", 5),
        Err(InflectError::Io(msg)) if msg.contains("openai") && msg.contains('5')
    ));
}
