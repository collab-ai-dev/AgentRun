//! The credentials a replica accepts: tenant bearers (with their credential epoch), tenants' E2B
//! keys, service tokens of each operator role, and node identity tokens. One secret is one
//! identity: a keyring that finds two identities holding one secret is refused whole. A tenant's
//! bearer and its E2B key are two identities: neither opens what the other does.
//!
//! A presented token is looked up by its SHA-256 digest, so no comparison runs over the secret's
//! bytes and the time taken does not depend on how much of a configured token a guess matches.

use std::fmt;

use agentrun_identity::{NodeId, TenantId};
use ahash::AHashMap;
use axum::http::{HeaderMap, header};
use sha2::{Digest, Sha256};

use crate::error::{ApiError, Result};

/// The shortest token a configuration may hold.
pub const TOKEN_MIN_BYTES: usize = 16;

/// The longest token a configuration may hold.
pub const TOKEN_MAX_BYTES: usize = 4_096;

/// An operator or service role: each reaches its own routes only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    /// Evacuations.
    Operator,
    /// Migrations, evacuations and replica recoveries.
    Migrator,
    /// The warm-stock routes.
    WarmController,
    /// The node table and owner resolution, for the public ingress.
    DataPlane,
    /// The metrics route.
    MetricsScraper,
}

impl Role {
    /// The role's name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Role::Operator => "operator",
            Role::Migrator => "migrator",
            Role::WarmController => "warm_controller",
            Role::DataPlane => "data_plane",
            Role::MetricsScraper => "metrics_scraper",
        }
    }
}

/// Who a token proves the caller is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Credential {
    /// A tenant, under the credential epoch its token was configured at.
    Tenant { tenant: TenantId, epoch: u64 },
    /// A configured tenant the store has not registered yet: it waits for the store.
    PendingTenant { name: String },
    /// A tenant's caller of the E2B facade, under the same epoch.
    E2bKey { tenant: TenantId, epoch: u64 },
    /// A key of a configured tenant the store has not registered yet.
    PendingE2bKey { name: String },
    /// An operator or service role.
    Role(Role),
    /// A node, by the ID its identity token proves.
    Node(NodeId),
}

impl fmt::Display for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Credential::Tenant { tenant, epoch } => write!(f, "tenant {tenant} at epoch {epoch}"),
            Credential::PendingTenant { name } => write!(f, "tenant {name} (not registered)"),
            Credential::E2bKey { tenant, epoch } => {
                write!(f, "the E2B key of tenant {tenant} at epoch {epoch}")
            }
            Credential::PendingE2bKey { name } => {
                write!(f, "the E2B key of tenant {name} (not registered)")
            }
            Credential::Role(role) => write!(f, "the {} role", role.as_str()),
            Credential::Node(node) => write!(f, "node {node}"),
        }
    }
}

type TokenDigest = [u8; 32];

fn digest(token: &[u8]) -> TokenDigest {
    Sha256::digest(token).into()
}

/// The credential table, swapped whole on a reload.
#[derive(Clone, Default)]
pub struct Keyring {
    by_digest: AHashMap<TokenDigest, (Credential, u16)>,
    /// The tokens each identity has been given so far.
    given: AHashMap<Credential, u16>,
    forbidden: AHashMap<TokenDigest, String>,
}

impl fmt::Debug for Keyring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never a token or its digest.
        f.debug_struct("Keyring")
            .field("credentials", &self.by_digest.len())
            .finish_non_exhaustive()
    }
}

impl Keyring {
    /// An empty keyring.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a token that proves `credential`. A token already held by another identity, or held by
    /// a secret that must authenticate nobody, refuses the keyring.
    pub fn insert(&mut self, token: &[u8], credential: Credential) -> Result<()> {
        check_token(token)?;
        let key = digest(token);
        if let Some(what) = self.forbidden.get(&key) {
            return Err(ApiError::config(format!(
                "a token of {credential} is also {what}"
            )));
        }
        // A token that stands in its list twice has the first place.
        let given = self.given.entry(credential.clone()).or_default();
        let place = *given;
        *given = place.saturating_add(1);
        match self.by_digest.get(&key) {
            Some((held, _)) if *held != credential => Err(ApiError::config(format!(
                "one secret is held by two identities: {held} and {credential}"
            ))),
            Some(_) => Ok(()),
            None => {
                self.by_digest.insert(key, (credential, place));
                Ok(())
            }
        }
    }

    /// Records a secret the replica presents to others (the store token, a node control token):
    /// it must authenticate nobody here, and no identity may hold it.
    pub fn forbid(&mut self, token: &[u8], what: impl Into<String>) -> Result<()> {
        let what = what.into();
        let key = digest(token);
        if let Some((held, _)) = self.by_digest.get(&key) {
            return Err(ApiError::config(format!(
                "one secret is held by two identities: {held} and {what}"
            )));
        }
        if let Some(other) = self.forbidden.get(&key)
            && *other != what
        {
            return Err(ApiError::config(format!(
                "one secret is held by two identities: {other} and {what}"
            )));
        }
        self.forbidden.insert(key, what);
        Ok(())
    }

    /// The credential a token proves.
    pub fn authenticate(&self, token: &[u8]) -> Option<Credential> {
        self.place(token).map(|(credential, _)| credential.clone())
    }

    /// The credential a token proves, and the token's place among those of that credential, from
    /// 0, in the order they were inserted.
    pub fn place(&self, token: &[u8]) -> Option<(&Credential, u16)> {
        if token.is_empty() || token.len() > TOKEN_MAX_BYTES {
            return None;
        }
        let (credential, place) = self.by_digest.get(&digest(token))?;
        Some((credential, *place))
    }

    /// The credential the request's `Authorization: Bearer` header proves. No header, a header of
    /// another scheme, or a token that names nobody is `401 unauthenticated`.
    pub fn authenticate_headers(&self, headers: &HeaderMap) -> Result<Credential> {
        let token = bearer(headers).ok_or_else(|| {
            ApiError::refused(
                agentrun_error::PublicCode::Unauthenticated,
                "no bearer credential",
            )
        })?;
        self.authenticate(token).ok_or_else(|| {
            ApiError::refused(
                agentrun_error::PublicCode::Unauthenticated,
                "the credential does not verify",
            )
        })
    }

    /// The number of tokens that authenticate someone.
    pub fn len(&self) -> usize {
        self.by_digest.len()
    }

    /// Whether no token authenticates anyone.
    pub fn is_empty(&self) -> bool {
        self.by_digest.is_empty()
    }
}

/// The bearer token of a request's `Authorization` header.
pub fn bearer(headers: &HeaderMap) -> Option<&[u8]> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let bytes = value.as_bytes();
    let (scheme, token) = bytes.split_at_checked(7)?;
    if !scheme.eq_ignore_ascii_case(b"bearer ") {
        return None;
    }
    let token = token.trim_ascii();
    (!token.is_empty()).then_some(token)
}

/// Refuses a token that is not 16 to 4,096 bytes of visible ASCII.
pub fn check_token(token: &[u8]) -> Result<()> {
    if !(TOKEN_MIN_BYTES..=TOKEN_MAX_BYTES).contains(&token.len())
        || !token.iter().all(u8::is_ascii_graphic)
    {
        return Err(ApiError::config(format!(
            "a token is not {TOKEN_MIN_BYTES} to {TOKEN_MAX_BYTES} bytes of visible ASCII"
        )));
    }
    Ok(())
}

/// The tokens of a token file's text: one a line, surrounding whitespace ignored, blank lines
/// skipped; a file with none is refused.
pub fn tokens_of(what: &str, text: &[u8]) -> Result<Vec<Vec<u8>>> {
    let tokens: Vec<Vec<u8>> = text
        .split(|b| *b == b'\n')
        .map(<[u8]>::trim_ascii)
        .filter(|line| !line.is_empty())
        .map(<[u8]>::to_vec)
        .collect();
    if tokens.is_empty() {
        return Err(ApiError::config(format!("{what} holds no token")));
    }
    for token in &tokens {
        check_token(token).map_err(|_| {
            ApiError::config(format!(
                "{what}: a token is not {TOKEN_MIN_BYTES} to {TOKEN_MAX_BYTES} bytes of visible ASCII"
            ))
        })?;
    }
    Ok(tokens)
}

#[cfg(test)]
#[path = "keyring.test.rs"]
mod tests;
