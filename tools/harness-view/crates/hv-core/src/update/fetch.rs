// Adapted from ccsk (MIT), src/update.rs (the agent and its status handling).
//! Network access for the updater, behind one trait so that no test opens a socket (ADR 0009):
//! tests hand the updater a `FolderFetch`, the app and the CLI an `HttpFetch`.
//!
//! Two rules hold for every request (ADR 0004, check 1):
//! - the URL is `https://` to a host on `ALLOWED_HOSTS`, checked by `check_url` before the first
//!   byte is sent;
//! - `HttpFetch` follows redirects itself, so every hop passes the same check. GitHub sends a
//!   release download from `github.com` to its CDN; anything else is refused.
//!
//! What comes back is a stream; the caller caps how much of it is read.

use std::io::Read;
use std::time::Duration;

/// The only hosts the updater talks to: GitHub's API, its web host and its release CDN.
pub const ALLOWED_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// What a request returned.
pub enum Got {
    /// The `etag` sent still matches (HTTP 304).
    NotModified,
    Body { body: Box<dyn Read + Send>, etag: Option<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub enum FetchError {
    /// HTTP 404, or no such file in a folder.
    NotFound,
    /// HTTP 403 or 429: GitHub's limit for requests without a token.
    RateLimited,
    /// No connection: offline, DNS, proxy, TLS or a timeout.
    Offline(String),
    /// A URL or a redirect to somewhere `check_url` refuses.
    HostRefused(String),
    /// Any other HTTP status.
    Status(u16),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::NotFound => f.write_str("not found"),
            FetchError::RateLimited => f.write_str("GitHub is limiting requests for now"),
            FetchError::Offline(e) => write!(f, "no connection ({e})"),
            FetchError::HostRefused(u) => write!(f, "refused to contact {u}"),
            FetchError::Status(s) => write!(f, "HTTP {s}"),
        }
    }
}

/// How the updater reaches a release. `get` is only ever called with a URL that `check_url`
/// accepted.
pub trait Fetch: Send + Sync {
    fn get(&self, url: &str, etag: Option<&str>) -> Result<Got, FetchError>;
}

/// The host of an `https://` URL, lower-cased; `None` for anything else, including a port, user
/// information (`https://github.com@evil.example/`), a backslash or a character a host name
/// cannot hold.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest.get(..end)?.to_ascii_lowercase();
    let ok = !host.is_empty()
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && !host.starts_with('.')
        && !host.ends_with('.');
    ok.then_some(host)
}

/// Check 1 of ADR 0004: HTTPS to an allowed host, or an error naming what was refused.
pub fn check_url(url: &str) -> Result<(), FetchError> {
    match host_of(url) {
        Some(h) if ALLOWED_HOSTS.contains(&h.as_str()) => Ok(()),
        _ => Err(FetchError::HostRefused(url.chars().take(200).collect())),
    }
}

/// The real network, through `ureq` with rustls. Redirects are followed here, one checked hop at
/// a time, at most five.
pub struct HttpFetch {
    agent: ureq::Agent,
}

impl Default for HttpFetch {
    fn default() -> Self {
        HttpFetch::new()
    }
}

impl HttpFetch {
    pub fn new() -> HttpFetch {
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            // ADR 0004 point 9: the version, and nothing about the user or the repository.
            .user_agent(format!("harness-view/{}", crate::VERSION))
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            // A few tens of megabytes on a slow connection.
            .timeout_recv_body(Some(Duration::from_secs(20 * 60)))
            .build()
            .into();
        HttpFetch { agent }
    }
}

impl Fetch for HttpFetch {
    fn get(&self, url: &str, etag: Option<&str>) -> Result<Got, FetchError> {
        let mut url = url.to_string();
        for _ in 0..6 {
            check_url(&url)?;
            let mut req = self.agent.get(&url);
            if let Some(e) = etag {
                req = req.header("If-None-Match", e);
            }
            if host_of(&url).as_deref() == Some("api.github.com") {
                req = req.header("Accept", "application/vnd.github+json");
            }
            let resp = req.call().map_err(|e| FetchError::Offline(e.to_string()))?;
            let status = resp.status().as_u16();
            let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
            match status {
                200 => {
                    let etag = header("etag");
                    let body = resp.into_body().into_reader();
                    return Ok(Got::Body { body: Box::new(body), etag });
                }
                304 => return Ok(Got::NotModified),
                301 | 302 | 303 | 307 | 308 => {
                    let Some(next) = header("location") else { return Err(FetchError::Status(status)) };
                    // A relative redirect stays on the host that sent it.
                    url = if next.starts_with('/') && !next.starts_with("//") {
                        match host_of(&url) {
                            Some(h) => format!("https://{h}{next}"),
                            None => return Err(FetchError::HostRefused(url)),
                        }
                    } else {
                        next
                    };
                }
                404 => return Err(FetchError::NotFound),
                403 | 429 => return Err(FetchError::RateLimited),
                s => return Err(FetchError::Status(s)),
            }
        }
        Err(FetchError::Status(310))
    }
}

/// A release laid out in a folder, for tests: `latest.json` answers the API, and
/// `v<version>/<file>` answers a release download. Records every URL it was asked for.
#[cfg(any(test, feature = "testkit"))]
pub struct FolderFetch {
    pub root: std::path::PathBuf,
    pub asked: std::sync::Mutex<Vec<String>>,
}

#[cfg(any(test, feature = "testkit"))]
impl FolderFetch {
    pub fn new(root: impl Into<std::path::PathBuf>) -> FolderFetch {
        FolderFetch { root: root.into(), asked: std::sync::Mutex::new(Vec::new()) }
    }
}

#[cfg(any(test, feature = "testkit"))]
impl Fetch for FolderFetch {
    fn get(&self, url: &str, _etag: Option<&str>) -> Result<Got, FetchError> {
        check_url(url)?;
        if let Ok(mut a) = self.asked.lock() {
            a.push(url.to_string());
        }
        let file = if url == super::api_latest_url() {
            self.root.join("latest.json")
        } else {
            let rest = url.strip_prefix(&super::download_base()).ok_or(FetchError::NotFound)?;
            if rest.contains("..") || rest.contains('\\') {
                return Err(FetchError::NotFound);
            }
            self.root.join(rest)
        };
        let f = std::fs::File::open(&file).map_err(|_| FetchError::NotFound)?;
        Ok(Got::Body { body: Box::new(f), etag: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_to_github_passes() {
        for ok in [
            "https://api.github.com/repos/o/r/releases/latest",
            "https://github.com/o/r/releases/download/v1.0.0/manifest.json",
            "https://objects.githubusercontent.com/x?y=1",
            "https://release-assets.githubusercontent.com/x",
            "https://GitHub.com/o",
        ] {
            assert!(check_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://github.com/o/r",
            "https://github.com.evil.example/o",
            "https://github.com@evil.example/o",
            "https://evil.example/github.com",
            "https://github.com:8443/o",
            "https://github.com\\@evil.example/",
            "https://",
            "ftp://github.com/",
            " https://github.com/",
            "https://.github.com/",
        ] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
    }
}
