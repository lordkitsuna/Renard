//! The one rule that resolves the client of a request, no matter how the
//! connection arrived: a direct TCP peer, a Unix-socket connection (a
//! local reverse proxy in front), or no connection info at all. Every
//! place that needs "the client of this request" (login and registration
//! limits, the Secure cookie and forwarded host, the inbound limits)
//! resolves it here, so the trust rule lives in one place.

use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::HeaderMap;
use axum::http::request::Parts;

/// How the connection arrived, before any header is trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Peer {
    /// A direct TCP connection, with the peer's address.
    Tcp(IpAddr),
    /// A Unix-socket connection: no address, but a local connection.
    Unix,
    /// No connection info was attached to the request.
    Unknown,
}

/// The resolved client of a request: the peer the connection arrived on
/// and the client address the request counts as (the forwarded one when
/// the peer is a trusted local proxy, the peer's own address otherwise).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientAddr {
    /// The connection's peer, before any forwarding.
    pub peer: Peer,
    /// The client address the request counts as: the resolved forwarded
    /// address behind a trusted proxy, the peer's own address otherwise,
    /// and `None` when no address exists at all (the limits then share a
    /// single "unknown" bucket).
    pub client: Option<IpAddr>,
    /// Whether the peer was a trusted local proxy whose forwarded headers
    /// were used.
    pub via_proxy: bool,
}

/// The rule: a peer is a trusted local proxy when the connection came in
/// over a Unix socket or a loopback TCP peer; the `trust_extra` flag
/// (the `[limits] trust_forwarded_for` config key) adds the same trust
/// for non-loopback TCP peers. A trusted proxy's client is its
/// `X-Real-IP` header when that parses, else the last entry of its
/// `X-Forwarded-For`, else the peer's own address (a Unix socket has
/// none). A direct TCP connection counts as its own peer and its
/// forwarded headers are ignored.
pub fn resolve(peer: Peer, headers: &HeaderMap, trust_extra: bool) -> ClientAddr {
    let via_proxy = match peer {
        Peer::Unix => true,
        Peer::Tcp(ip) => ip.is_loopback() || trust_extra,
        Peer::Unknown => false,
    };
    let client = if via_proxy {
        forwarded_client(headers).or_else(|| peer_addr(peer))
    } else {
        peer_addr(peer)
    };
    ClientAddr {
        peer,
        client,
        via_proxy,
    }
}

/// Marker inserted by the server for a request that arrived over the
/// unix socket (axum attaches no connect info to unix connections); the
/// extractor treats its presence as [`Peer::Unix`].
#[derive(Clone, Copy, Debug)]
pub struct UnixPeer;

/// The peer of a request, read from its connection-info extensions: the
/// TCP peer's address, the Unix marker for a Unix-socket connection, or
/// `Unknown` when no connection info was attached (as in the unit tests
/// and the middleware tests).
#[derive(Debug, Clone, Copy)]
pub struct PeerAddr(pub Peer);

impl<S> FromRequestParts<S> for PeerAddr
where
    S: Send + Sync,
{
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        if parts.extensions.get::<UnixPeer>().is_some() {
            return Ok(Self(Peer::Unix));
        }
        let peer = match parts.extensions.get::<ConnectInfo<SocketAddr>>() {
            Some(ConnectInfo(addr)) => Peer::Tcp(addr.ip()),
            None => Peer::Unknown,
        };
        Ok(Self(peer))
    }
}

/// The peer's own address, `None` when it has none.
fn peer_addr(peer: Peer) -> Option<IpAddr> {
    match peer {
        Peer::Tcp(ip) => Some(ip),
        Peer::Unix | Peer::Unknown => None,
    }
}

/// The client named by a trusted proxy's headers: `X-Real-IP` when it
/// parses, else the last entry of `X-Forwarded-For`, else nothing.
fn forwarded_client(headers: &HeaderMap) -> Option<IpAddr> {
    if let Some(value) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
        let value = value.trim();
        if let Ok(ip) = value.parse::<IpAddr>() {
            return Some(ip);
        }
    }
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())?
        .split(',')
        .next_back()
        .map(str::trim)
        .and_then(|entry| entry.parse::<IpAddr>().ok())
}

#[cfg(test)]
#[path = "client_addr_tests.rs"]
mod tests;
