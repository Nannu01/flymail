//! What the agent is told when a call does not go through. In English, like the tools: the
//! agent speaks to the user in the user's language.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    PermissionDenied,
    Rejected,
    ApprovalExpired,
    RateLimited,
    Suspended,
    Unauthorized,
    NotFound,
    AccountUnavailable,
    Invalid,
    Internal,
}

impl Code {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PermissionDenied => "permission_denied",
            Self::Rejected => "rejected_by_user",
            Self::ApprovalExpired => "approval_expired",
            Self::RateLimited => "rate_limited",
            Self::Suspended => "profile_suspended",
            Self::Unauthorized => "unauthorized",
            Self::NotFound => "not_found",
            Self::AccountUnavailable => "account_unavailable",
            Self::Invalid => "invalid_request",
            Self::Internal => "internal_error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolError {
    pub code: Code,
    pub message: String,
}

pub type ToolResult<T> = Result<T, ToolError>;

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for ToolError {}

impl ToolError {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(Code::Invalid, message)
    }

    /// Also for what the profile cannot see: the agent must not learn that it exists.
    #[must_use]
    pub fn not_found(what: &str) -> Self {
        Self::new(
            Code::NotFound,
            format!("{what} not found, or not visible to this profile"),
        )
    }
}

impl From<flymail_store::StoreError> for ToolError {
    fn from(e: flymail_store::StoreError) -> Self {
        tracing::error!(error = %e, "database error in a tool");
        Self::new(Code::Internal, "Flymail could not read its database")
    }
}
