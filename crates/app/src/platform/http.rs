//! HTTPS GETs for update checks and downloads, through the system's own HTTP stack so its
//! certificate store and proxy settings apply (Windows: WinHTTP, `platform/windows/http.rs`).
//! Call from a background thread.

/// Why an HTTPS GET failed. Display is the text shown in Settings > About.
#[derive(Debug, thiserror::Error)]
pub(crate) enum HttpError {
    /// The URL is not `https://`.
    #[error("only https is supported: {url}")]
    NotHttps {
        /// The rejected URL.
        url: String,
    },
    /// The URL has no usable host or port.
    #[error("not a valid URL: {url}")]
    BadUrl {
        /// The rejected URL.
        url: String,
    },
    /// The system's HTTP stack failed (no network, TLS, proxy, timeout, ...): its text.
    #[error("{0}")]
    System(String),
    /// The server answered with a status other than 200.
    #[error("HTTP {0}")]
    Status(u32),
    /// The body could not be written to the destination.
    #[error("{0}")]
    Write(#[source] std::io::Error),
    /// The body is not UTF-8 text.
    #[error("{0}")]
    NotText(#[from] std::string::FromUtf8Error),
    /// The caller stopped the download.
    #[error("stopped")]
    Stopped,
}

// GET a URL as text, or into a file that may hold the start already; through an HTTP proxy
// (`host:port`) when given
#[cfg(windows)]
pub(crate) use super::windows::http::{get_resumed_via, get_text, get_text_via};
