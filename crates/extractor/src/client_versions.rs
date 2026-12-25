//! The live Innertube client versions (sabr-web-3).
//!
//! rustypipe fetches the current WEB and MWEB client versions from
//! YouTube and uses them for its player requests, but keeps them private;
//! its hard-coded fallbacks are a year old. A SABR session must name the
//! same version its player request did (the browser sends the live one in
//! the request body and as `cver`), so this storage wraps rustypipe's
//! cache file and notes the versions whenever the cache is read or
//! written.

use std::path::Path;
use std::sync::{Arc, RwLock};

use rustypipe::cache::{CacheStorage, FileStorage};

use crate::rusty_pipe_extractor::SabrPlayerClient;

/// rustypipe's cache file name inside its storage directory (its
/// `DEFAULT_CACHE_FILE`, which it does not export).
const CACHE_FILE: &str = "rustypipe_cache.json";

#[derive(Debug, Default)]
struct Versions {
    desktop: Option<String>,
    mobile: Option<String>,
}

/// The versions last seen in rustypipe's cache. Cheap to clone.
#[derive(Debug, Clone, Default)]
pub(crate) struct ClientVersions(Arc<RwLock<Versions>>);

impl ClientVersions {
    /// The live version of `client`'s Innertube client, once rustypipe
    /// has one (`None` for IOS, whose version is fixed).
    pub(crate) fn get(&self, client: SabrPlayerClient) -> Option<String> {
        let versions = self.0.read().ok()?;
        match client {
            SabrPlayerClient::Desktop => versions.desktop.clone(),
            SabrPlayerClient::Mweb => versions.mobile.clone(),
            SabrPlayerClient::Ios => None,
        }
    }

    fn note(&self, data: &str) {
        let Ok(cache) = serde_json::from_str::<serde_json::Value>(data) else {
            return;
        };
        let version = |client: &str| {
            cache
                .pointer(&format!("/clients/{client}/data/version"))
                .and_then(serde_json::Value::as_str)
                .filter(|version| !version.is_empty())
                .map(str::to_owned)
        };
        if let Ok(mut versions) = self.0.write() {
            versions.desktop = version("desktop").or(versions.desktop.take());
            versions.mobile = version("mobile").or(versions.mobile.take());
        }
    }

    /// rustypipe's file storage in `storage_dir`, noting into `self`.
    pub(crate) fn storage(&self, storage_dir: &Path) -> Box<dyn CacheStorage> {
        Box::new(NotingStorage {
            file: FileStorage::new(storage_dir.join(CACHE_FILE)),
            versions: self.clone(),
        })
    }
}

struct NotingStorage {
    file: FileStorage,
    versions: ClientVersions,
}

impl CacheStorage for NotingStorage {
    fn write(&self, data: &str) {
        self.versions.note(data);
        self.file.write(data);
    }

    fn read(&self) -> Option<String> {
        let data = self.file.read()?;
        self.versions.note(&data);
        Some(data)
    }
}

#[cfg(test)]
#[path = "client_versions_tests.rs"]
mod tests;
