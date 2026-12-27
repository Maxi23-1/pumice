//! One error type for the whole launcher, with stable codes for the CLI and the UI.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Stable error categories. The CLI maps each one to a fixed exit code, so do not reorder
/// or repurpose them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Internal,
    InvalidInput,
    NotFound,
    Conflict,
    Network,
    AuthRequired,
    PermissionDenied,
    Unsupported,
    Io,
    Corrupt,
    External,
    Cancelled,
    /// The system trash does not take this file or folder. Nothing was deleted.
    TrashUnavailable,
}

impl ErrorCode {
    pub fn exit_code(self) -> i32 {
        match self {
            ErrorCode::Internal => 1,
            ErrorCode::InvalidInput => 2,
            ErrorCode::NotFound => 3,
            ErrorCode::Conflict => 4,
            ErrorCode::Network => 5,
            ErrorCode::AuthRequired => 6,
            ErrorCode::PermissionDenied => 7,
            ErrorCode::Unsupported => 8,
            ErrorCode::Io => 9,
            ErrorCode::Corrupt => 10,
            ErrorCode::External => 11,
            ErrorCode::TrashUnavailable => 12,
            ErrorCode::Cancelled => 130,
        }
    }
}

/// Two fields are boxed to keep every `Result` small.
#[derive(Debug, Clone, thiserror::Error, Serialize, Deserialize, JsonSchema)]
#[error("{message}")]
#[serde(rename_all = "camelCase")]
pub struct Error {
    pub code: ErrorCode,
    /// Plain English. The UI translates through `key` when it knows it.
    pub message: String,
    /// Optional translation key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// What the user can do about it, in one sentence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Box<Value>>,
}

macro_rules! ctor {
    ($($fn:ident => $code:ident),* $(,)?) => {
        $(pub fn $fn(message: impl Into<String>) -> Self { Self::new(ErrorCode::$code, message) })*
    };
}

impl Error {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), key: None, hint: None, details: None }
    }

    ctor! {
        internal => Internal,
        invalid => InvalidInput,
        not_found => NotFound,
        conflict => Conflict,
        network => Network,
        auth => AuthRequired,
        denied => PermissionDenied,
        unsupported => Unsupported,
        io => Io,
        corrupt => Corrupt,
        external => External,
    }

    pub fn cancelled() -> Self {
        Self::new(ErrorCode::Cancelled, "Cancelled")
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into().into());
        self
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn details(mut self, details: Value) -> Self {
        self.details = Some(Box::new(details));
        self
    }

    /// Prefix the message with what was being attempted.
    pub fn context(mut self, what: impl AsRef<str>) -> Self {
        self.message = format!("{}: {}", what.as_ref(), self.message);
        self
    }

    pub fn is_cancelled(&self) -> bool {
        self.code == ErrorCode::Cancelled
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        let code = match e.kind() {
            std::io::ErrorKind::NotFound => ErrorCode::NotFound,
            _ => ErrorCode::Io,
        };
        Error::new(code, e.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::corrupt(format!("Invalid JSON: {e}"))
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        // `without_url` keeps tokens and signed links out of logs and error reports.
        let status = e.status();
        let timeout = e.is_timeout();
        let e = e.without_url();
        let mut message = e.to_string();
        let mut source = std::error::Error::source(&e);
        while let Some(s) = source {
            message = format!("{message}: {s}");
            source = s.source();
        }
        match status {
            Some(s) if s.as_u16() == 404 => Error::not_found(message),
            Some(s) if s.as_u16() == 401 || s.as_u16() == 403 => Error::auth(message),
            _ if timeout => Error::network(message).hint("The server took too long to answer. Try again."),
            _ => Error::network(message),
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        match e {
            rusqlite::Error::QueryReturnedNoRows => Error::not_found("No matching record"),
            other => Error::internal(format!("Database: {other}")),
        }
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        match e {
            zip::result::ZipError::FileNotFound => Error::not_found("File not found inside the archive"),
            other => Error::corrupt(format!("Archive: {other}")),
        }
    }
}

impl From<url::ParseError> for Error {
    fn from(e: url::ParseError) -> Self {
        Error::invalid(format!("Invalid URL: {e}"))
    }
}

impl From<tokio::task::JoinError> for Error {
    fn from(e: tokio::task::JoinError) -> Self {
        if e.is_cancelled() { Error::cancelled() } else { Error::internal(format!("Background job crashed: {e}")) }
    }
}

impl From<walkdir::Error> for Error {
    fn from(e: walkdir::Error) -> Self {
        Error::io(e.to_string())
    }
}

impl From<std::string::FromUtf8Error> for Error {
    fn from(e: std::string::FromUtf8Error) -> Self {
        Error::corrupt(e.to_string())
    }
}

/// `.ctx("Reading level.dat")?`
pub trait ResultExt<T> {
    fn ctx(self, what: impl AsRef<str>) -> Result<T>;
    fn with_ctx<S: AsRef<str>>(self, what: impl FnOnce() -> S) -> Result<T>;
}

impl<T, E: Into<Error>> ResultExt<T> for std::result::Result<T, E> {
    fn ctx(self, what: impl AsRef<str>) -> Result<T> {
        self.map_err(|e| e.into().context(what))
    }
    fn with_ctx<S: AsRef<str>>(self, what: impl FnOnce() -> S) -> Result<T> {
        self.map_err(|e| e.into().context(what()))
    }
}

impl<T> ResultExt<T> for Option<T> {
    fn ctx(self, what: impl AsRef<str>) -> Result<T> {
        self.ok_or_else(|| Error::not_found(what.as_ref()))
    }
    fn with_ctx<S: AsRef<str>>(self, what: impl FnOnce() -> S) -> Result<T> {
        self.ok_or_else(|| Error::not_found(what().as_ref()))
    }
}
