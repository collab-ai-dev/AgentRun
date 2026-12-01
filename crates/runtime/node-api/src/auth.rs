//! Credentials: the cell's control token for this node, the node admin token and, on a
//! standalone node, the tenants' bearers. Tokens are held as their SHA-256 and compared in
//! constant time; nothing prints one.

use std::fmt;

use agentrun_identity::TenantId;
use http::HeaderMap;
use http::header::AUTHORIZATION;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::error::{NodeApiError, Result, UnauthenticatedSnafu};

/// A token as the node holds it.
#[derive(Clone)]
struct Token([u8; 32]);

impl Token {
    fn of(text: &str) -> Option<Self> {
        let text = text.trim();
        (!text.is_empty()).then(|| Token(Sha256::digest(text.as_bytes()).into()))
    }

    fn matches(&self, presented: &Token) -> bool {
        self.0.ct_eq(&presented.0).into()
    }
}

/// The credentials the node's routes check.
#[derive(Clone, Default)]
pub struct Credentials {
    control: Option<Token>,
    admin: Option<Token>,
    tenants: Vec<(Token, TenantId)>,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never a token.
        f.debug_struct("Credentials")
            .field("control", &self.control.is_some())
            .field("admin", &self.admin.is_some())
            .field("tenants", &self.tenants.len())
            .finish()
    }
}

/// The bearer token an `authorization` value presents.
pub(crate) fn bearer(value: Option<&str>) -> Option<&str> {
    let value = value?.trim();
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim())
        .filter(|token| !token.is_empty())
}

fn presented(headers: &HeaderMap) -> Result<Token> {
    let value = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    bearer(value)
        .and_then(Token::of)
        .ok_or_else(|| UnauthenticatedSnafu { why: "no bearer" }.build())
}

impl Credentials {
    /// No credential: every route but health refuses.
    pub fn new() -> Self {
        Credentials::default()
    }

    /// The node control token, which admits the node control routes and the fact listener.
    pub fn with_control_token(mut self, token: &str) -> Self {
        self.control = Token::of(token);
        self
    }

    /// The node admin token.
    pub fn with_admin_token(mut self, token: &str) -> Self {
        self.admin = Token::of(token);
        self
    }

    /// A tenant's bearer on a standalone node's public routes.
    pub fn with_tenant(mut self, tenant: TenantId, token: &str) -> Self {
        if let Some(token) = Token::of(token) {
            self.tenants.push((token, tenant));
        }
        self
    }

    /// Whether any tenant bearer is configured.
    pub fn has_tenants(&self) -> bool {
        !self.tenants.is_empty()
    }

    /// Checks the node control token.
    pub(crate) fn control(&self, headers: &HeaderMap) -> Result<()> {
        let presented = presented(headers)?;
        check(self.control.as_ref(), &presented)
    }

    /// Checks the node control token of an `authorization` value (gRPC metadata).
    pub(crate) fn control_value(&self, value: Option<&str>) -> Result<()> {
        let presented = bearer(value)
            .and_then(Token::of)
            .ok_or_else(|| UnauthenticatedSnafu { why: "no bearer" }.build())?;
        check(self.control.as_ref(), &presented)
    }

    /// Checks the node admin token.
    pub(crate) fn admin(&self, headers: &HeaderMap) -> Result<()> {
        let presented = presented(headers)?;
        check(self.admin.as_ref(), &presented)
    }

    /// The tenant a bearer names; every tenant is compared, so the time taken names none.
    pub(crate) fn tenant(&self, headers: &HeaderMap) -> Result<TenantId> {
        let presented = presented(headers)?;
        let mut found = None;
        for (token, tenant) in &self.tenants {
            if token.matches(&presented) && found.is_none() {
                found = Some(*tenant);
            }
        }
        found.ok_or_else(|| {
            UnauthenticatedSnafu {
                why: "no tenant holds this bearer",
            }
            .build()
        })
    }
}

fn check(expected: Option<&Token>, presented: &Token) -> Result<(), NodeApiError> {
    match expected {
        Some(expected) if expected.matches(presented) => Ok(()),
        Some(_) => UnauthenticatedSnafu {
            why: "another token",
        }
        .fail(),
        None => UnauthenticatedSnafu {
            why: "no token is configured for these routes",
        }
        .fail(),
    }
}

#[cfg(test)]
#[path = "auth.test.rs"]
mod tests;
