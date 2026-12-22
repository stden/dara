//! DNS resolution that admits only vetted addresses, and connection pinning.

use std::{io, net::SocketAddr};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::Url;

use super::{
    target::{check_url, Endpoint},
    AddressPolicy, SafeFetchError, UnsafeUrlError,
};

/// Validate `url` and resolve its host, failing unless **every** address is
/// allowed by `policy`.
///
/// IP-literal hosts are returned without a lookup. The returned addresses are
/// the only ones [`fetch`](super::fetch) connects to for this hop.
pub async fn resolve_public(
    url: &Url,
    policy: AddressPolicy,
) -> Result<Vec<SocketAddr>, SafeFetchError> {
    let (name, port) = match check_url(url, policy)? {
        Endpoint::Addr(addr) => return Ok(vec![addr]),
        Endpoint::Domain { name, port } => (name, port),
    };
    let answer = tokio::net::lookup_host((name.as_str(), port))
        .await
        .map(Iterator::collect);
    vet(name, answer, policy)
}

/// Turn the DNS answer for `host` into addresses that may be connected to.
fn vet(
    host: String,
    answer: io::Result<Vec<SocketAddr>>,
    policy: AddressPolicy,
) -> Result<Vec<SocketAddr>, SafeFetchError> {
    let addrs = match answer {
        Ok(addrs) => addrs,
        Err(source) => return Err(SafeFetchError::Dns { host, source }),
    };
    if addrs.is_empty() {
        return Err(SafeFetchError::NoAddresses(host));
    }
    match addrs.iter().find(|addr| !policy.allows_ip(addr.ip())) {
        Some(rejected) => Err(UnsafeUrlError::NonPublicAddress(rejected.ip()).into()),
        None => Ok(addrs),
    }
}

/// `reqwest` resolver that answers every lookup with pre-vetted addresses, so the
/// connection cannot reach an address that was not checked (DNS rebinding).
pub(crate) struct PinnedResolver(pub(crate) Vec<SocketAddr>);

impl Resolve for PinnedResolver {
    fn resolve(&self, _name: Name) -> Resolving {
        let addrs: Addrs = Box::new(self.0.clone().into_iter());
        Box::pin(async move { Ok(addrs) })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;

    const PUBLIC: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(11, 0, 0, 1)), 443);
    const PRIVATE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), 443);

    fn resolve(answer: io::Result<Vec<SocketAddr>>) -> Result<Vec<SocketAddr>, SafeFetchError> {
        vet(
            "api.example.test".to_string(),
            answer,
            AddressPolicy::PublicOnly,
        )
    }

    #[test]
    fn public_answers_are_returned_for_pinning() {
        assert_eq!(resolve(Ok(vec![PUBLIC])).unwrap(), vec![PUBLIC]);
    }

    #[test]
    fn any_non_public_answer_rejects_the_host() {
        let err = resolve(Ok(vec![PUBLIC, PRIVATE])).unwrap_err();
        assert!(matches!(
            err,
            SafeFetchError::Unsafe(UnsafeUrlError::NonPublicAddress(ip)) if ip == PRIVATE.ip()
        ));
    }

    #[test]
    fn empty_and_failed_lookups_are_errors() {
        let err = resolve(Ok(Vec::new())).unwrap_err();
        assert_eq!(
            err.to_string(),
            "DNS lookup for `api.example.test` returned no addresses"
        );
        let err = resolve(Err(io::Error::other("no answer"))).unwrap_err();
        assert_eq!(
            err.to_string(),
            "DNS lookup for `api.example.test` failed: no answer"
        );
    }

    #[tokio::test]
    async fn pinned_resolver_answers_every_name_with_vetted_addresses() {
        let resolver = PinnedResolver(vec![PUBLIC]);
        let name: Name = "other.example.test".parse().unwrap();
        let addrs: Vec<SocketAddr> = resolver.resolve(name).await.unwrap().collect();
        assert_eq!(addrs, vec![PUBLIC]);
    }
}
