//! Helpers shared by the integration-test binaries; each binary uses a subset.
#![allow(dead_code)]

use dara_gsc::{Credentials, GscClient, SiteUrl};
use wiremock::MockServer;

/// Synthetic static Bearer token sent by [`client`].
pub const TOKEN: &str = "ya29.synthetic";
/// Domain property and its percent-encoded path segment.
pub const DOMAIN_PROPERTY: &str = "sc-domain:example.com";
pub const DOMAIN_SEGMENT: &str = "sc-domain%3Aexample.com";

pub fn client(server: &MockServer) -> GscClient {
    GscClient::with_base_url(
        Credentials::access_token(TOKEN),
        format!("{}/", server.uri()),
    )
    .expect("client builds")
}

pub fn site() -> SiteUrl {
    SiteUrl::from(DOMAIN_PROPERTY)
}

pub fn bearer() -> String {
    format!("Bearer {TOKEN}")
}
