/// The policy of the app with a feed in a folder, but for whose signature it wants.
pub fn policy(verifying_key: VerifyingKey, feed: String) -> UpdatePolicy {
    UpdatePolicy {
        verifying_key,
        feed_override: Some(feed),
        allowed_asset_prefix: ALLOWED_ASSET_URL_PREFIX.to_owned(),
        uses_test_key: false,
        timeouts: RequestTimeouts::default(),
    }
}

pub fn redirected(base: &str, location: &str) -> Result<String> {
    resolve_redirect_url(base, location)
}
