//! Stream and image proxy replacing piped-proxy.
//!
//! Fetches videoplayback and images from the allowlisted hosts, honours
//! the qhash/range/host query params and rewrites DASH/HLS manifests to
//! local URLs.
