//! Encrypted server-side connector credentials (INT-03, D18).
//!
//! Credentials are encrypted at rest with AES-256-GCM using `ring` and bound
//! to the connector identifier via additional authenticated data (AAD). Plaintext
//! tokens are never formatted in `Debug` output or audit logs.

use std::fmt;

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom as _, SystemRandom};
use serde::{Deserialize, Serialize};

use super::ConnectorError;

/// Length of a symmetric credential-encryption key in bytes (256 bits).
pub const KEY_LEN: usize = 32;

/// Maximum serialized credential payload size in bytes.
pub const MAX_SECRET_BYTES: usize = 8 * 1024;

/// A 256-bit symmetric key used to seal and open connector credentials.
#[derive(Clone)]
pub struct SecretKey([u8; KEY_LEN]);

impl SecretKey {
    /// Creates a key from raw bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self(bytes)
    }

    /// Parses a 64-character hex string (e.g. from `AEGIS_SECRET_KEY`) into a 256-bit key.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError::InvalidInput`] if `hex` is not 64 valid hex digits.
    pub fn from_hex(hex: &str) -> Result<Self, ConnectorError> {
        let s = hex.trim();
        if s.len() != KEY_LEN * 2 {
            return Err(ConnectorError::InvalidInput(
                "secret key must be 64 hex characters (32 bytes)",
            ));
        }
        let mut bytes = [0_u8; KEY_LEN];
        for (i, chunk) in s.as_bytes().as_chunks::<2>().0.iter().enumerate() {
            let pair = std::str::from_utf8(chunk)
                .map_err(|_| ConnectorError::InvalidInput("secret key must be ASCII hex"))?;
            bytes[i] = u8::from_str_radix(pair, 16)
                .map_err(|_| ConnectorError::InvalidInput("secret key must be valid hex"))?;
        }
        Ok(Self(bytes))
    }

    /// Derives a domain-separated 256-bit key from a 64-character hex master
    /// secret using HKDF-SHA-256 (`ring::hkdf`), preventing key reuse across
    /// independent AES-256-GCM domains.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError::InvalidInput`] if `hex` is invalid, or
    /// [`ConnectorError::Crypto`] if HKDF expansion fails.
    pub fn derive_from_master_hex(hex: &str, domain: &[u8]) -> Result<Self, ConnectorError> {
        let master = Self::from_hex(hex)?;
        let salt = ring::hkdf::Salt::new(ring::hkdf::HKDF_SHA256, b"aegis-tara-master-kdf-v1");
        let prk = salt.extract(&master.0);
        let info = [domain];
        let okm = prk
            .expand(&info, ring::hkdf::HKDF_SHA256)
            .map_err(|_| ConnectorError::Crypto)?;
        let mut derived = [0_u8; 32];
        okm.fill(&mut derived).map_err(|_| ConnectorError::Crypto)?;
        Ok(Self(derived))
    }

    /// Generates a fresh random key from the OS CSPRNG.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError::Crypto`] if the CSPRNG fails.
    pub fn generate() -> Result<Self, ConnectorError> {
        let rng = SystemRandom::new();
        let mut bytes = [0_u8; KEY_LEN];
        rng.fill(&mut bytes).map_err(|_| ConnectorError::Crypto)?;
        Ok(Self(bytes))
    }

    fn less_safe_key(&self) -> Result<LessSafeKey, ConnectorError> {
        let unbound = UnboundKey::new(&AES_256_GCM, &self.0).map_err(|_| ConnectorError::Crypto)?;
        Ok(LessSafeKey::new(unbound))
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey([REDACTED])")
    }
}

impl Drop for SecretKey {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

/// Encrypted connector credentials stored by the server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedSecret {
    /// 96-bit random AES-GCM nonce.
    pub nonce: [u8; NONCE_LEN],
    /// Ciphertext with appended 128-bit GCM authentication tag.
    pub ciphertext: Vec<u8>,
}

/// Plaintext credentials for a supported connector.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectorCredentials {
    /// Jira Cloud API token paired with the account email (HTTP Basic).
    JiraCloud {
        /// Account email address.
        email: String,
        /// Atlassian API token.
        api_token: String,
    },
    /// Jira Data Center / Server personal access token (HTTP Bearer).
    JiraDataCenter {
        /// Personal access token.
        personal_access_token: String,
    },
}

impl ConnectorCredentials {
    /// Validates that required fields are present and contain no control characters.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError::InvalidInput`] if any field is empty or contains
    /// control characters.
    pub fn validate(&self) -> Result<(), ConnectorError> {
        let valid_text = |s: &str| !s.trim().is_empty() && !s.chars().any(char::is_control);
        match self {
            Self::JiraCloud { email, api_token } => {
                if !valid_text(email) || !email.contains('@') || !valid_text(api_token) {
                    return Err(ConnectorError::InvalidInput(
                        "Jira Cloud credentials require a valid email and API token",
                    ));
                }
            }
            Self::JiraDataCenter {
                personal_access_token,
            } => {
                if !valid_text(personal_access_token) {
                    return Err(ConnectorError::InvalidInput(
                        "Jira Data Center credentials require a personal access token",
                    ));
                }
            }
        }
        Ok(())
    }
}

impl fmt::Debug for ConnectorCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::JiraCloud { email, .. } => f
                .debug_struct("JiraCloud")
                .field("email", email)
                .field("api_token", &"[REDACTED]")
                .finish(),
            Self::JiraDataCenter { .. } => f
                .debug_struct("JiraDataCenter")
                .field("personal_access_token", &"[REDACTED]")
                .finish(),
        }
    }
}

/// Encrypts `creds` under `key`, authenticated with `connector_id` as AAD.
///
/// # Errors
///
/// Returns [`ConnectorError::InvalidInput`] if `creds` fail validation or exceed
/// [`MAX_SECRET_BYTES`], or [`ConnectorError::Crypto`] if encryption fails.
pub fn seal_credentials(
    key: &SecretKey,
    connector_id: &str,
    creds: &ConnectorCredentials,
) -> Result<SealedSecret, ConnectorError> {
    creds.validate()?;
    let mut buf = serde_json::to_vec(creds).map_err(|_| ConnectorError::Crypto)?;
    if buf.len() > MAX_SECRET_BYTES {
        return Err(ConnectorError::InvalidInput(
            "credentials payload exceeds maximum size",
        ));
    }
    let rng = SystemRandom::new();
    let mut nonce_bytes = [0_u8; NONCE_LEN];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| ConnectorError::Crypto)?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let sealing_key = key.less_safe_key()?;
    sealing_key
        .seal_in_place_append_tag(nonce, Aad::from(connector_id.as_bytes()), &mut buf)
        .map_err(|_| ConnectorError::Crypto)?;
    Ok(SealedSecret {
        nonce: nonce_bytes,
        ciphertext: buf,
    })
}

/// Decrypts and authenticates `sealed` under `key` with `connector_id` as AAD.
///
/// # Errors
///
/// Returns [`ConnectorError::Crypto`] if decryption, authentication, or
/// deserialization fails.
pub fn open_credentials(
    key: &SecretKey,
    connector_id: &str,
    sealed: &SealedSecret,
) -> Result<ConnectorCredentials, ConnectorError> {
    if sealed.ciphertext.len() > MAX_SECRET_BYTES + 64 {
        return Err(ConnectorError::Crypto);
    }
    let mut buf = sealed.ciphertext.clone();
    let nonce = Nonce::assume_unique_for_key(sealed.nonce);
    let opening_key = key.less_safe_key()?;
    let plaintext = opening_key
        .open_in_place(nonce, Aad::from(connector_id.as_bytes()), &mut buf)
        .map_err(|_| ConnectorError::Crypto)?;
    serde_json::from_slice(plaintext).map_err(|_| ConnectorError::Crypto)
}
