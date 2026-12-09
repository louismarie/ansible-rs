use crate::error::AnsibleError;
use aes::cipher::{KeyIvInit, StreamCipher};
use aes::Aes256;
use ctr::Ctr128BE;
use hmac::{Hmac, Mac};
use pbkdf2::pbkdf2_hmac;
use sha2::Sha256;
use std::fmt;
use std::fs;
use std::path::Path;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

type Aes256Ctr = Ctr128BE<Aes256>;
type HmacSha256 = Hmac<Sha256>;

const VAULT_HEADER_PREFIX: &str = "$ANSIBLE_VAULT;";
const VAULT_HEADER_V1_1: &str = "$ANSIBLE_VAULT;1.1;AES256";
const PBKDF2_ITERATIONS: u32 = 10_000;
const SALT_LEN: usize = 32;
const KEY_LEN: usize = 32;
const IV_LEN: usize = 16;
const DERIVED_LEN: usize = KEY_LEN + KEY_LEN + IV_LEN; // 80 bytes
const AES_BLOCK_SIZE: usize = 16;
const LINE_WRAP: usize = 80;

/// A single labeled Ansible Vault secret (`--vault-id label@file` or default `--vault-password-file`).
#[derive(Clone, PartialEq, Eq)]
pub struct VaultSecret {
    pub id: String,
    pub password: String,
}

impl fmt::Debug for VaultSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VaultSecret")
            .field("id", &self.id)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

/// Collection of labeled Ansible Vault secrets supporting multi-vault `--vault-id` resolution.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct VaultKeyring {
    secrets: Vec<VaultSecret>,
}

impl fmt::Debug for VaultKeyring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ids: Vec<&str> = self.secrets.iter().map(|s| s.id.as_str()).collect();
        f.debug_struct("VaultKeyring").field("ids", &ids).finish()
    }
}

impl VaultKeyring {
    pub fn new() -> Self {
        Self {
            secrets: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.secrets.is_empty()
    }

    pub fn len(&self) -> usize {
        self.secrets.len()
    }

    pub fn from_password(password: impl Into<String>) -> Self {
        let mut kr = Self::new();
        kr.add("default", password);
        kr
    }

    pub fn from_optional_password(password: Option<&str>) -> Self {
        match password {
            Some(pw) if !pw.is_empty() => Self::from_password(pw),
            _ => Self::new(),
        }
    }

    pub fn add(&mut self, id: impl Into<String>, password: impl Into<String>) {
        self.secrets.push(VaultSecret {
            id: id.into(),
            password: password.into(),
        });
    }

    pub fn secrets(&self) -> &[VaultSecret] {
        &self.secrets
    }

    /// Add a default-labeled secret from a password file (or executable password script).
    pub fn add_password_file(&mut self, path: &Path) -> Result<(), AnsibleError> {
        let pw = read_vault_password_file(path)?;
        self.add("default", pw);
        Ok(())
    }

    /// Parse and load an Ansible `--vault-id` spec: `label@path` or `path`.
    pub fn add_vault_id_spec(&mut self, spec: &str) -> Result<(), AnsibleError> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return Err(AnsibleError::Vault(
                "vault-id specification cannot be empty".to_string(),
            ));
        }
        let (label, source) = match trimmed.split_once('@') {
            Some((lbl, src)) => {
                let l = lbl.trim();
                let id = if l.is_empty() { "default" } else { l };
                (id, src.trim())
            }
            None => ("default", trimmed),
        };
        if source.is_empty() {
            return Err(AnsibleError::Vault(format!(
                "vault-id '{spec}' has empty password source"
            )));
        }
        validate_vault_id_label(label)?;
        let pw = read_vault_password_file(Path::new(source))?;
        self.add(label, pw);
        Ok(())
    }

    /// Find the first secret matching `id`.
    pub fn secret_for_id(&self, id: &str) -> Option<&VaultSecret> {
        self.secrets.iter().find(|s| s.id == id)
    }

    /// Select the secret to use for encryption, honoring optional `--encrypt-vault-id`.
    pub fn select_encrypt_secret(
        &self,
        encrypt_vault_id: Option<&str>,
    ) -> Result<&VaultSecret, AnsibleError> {
        if self.secrets.is_empty() {
            return Err(AnsibleError::Vault(
                "no vault secrets configured for encryption".to_string(),
            ));
        }
        if let Some(id) = encrypt_vault_id {
            self.secret_for_id(id).ok_or_else(|| {
                AnsibleError::Vault(format!(
                    "encrypt vault ID '{id}' not found in configured vault secrets"
                ))
            })
        } else {
            self.secrets.first().ok_or_else(|| {
                AnsibleError::Vault("no vault secrets configured for encryption".to_string())
            })
        }
    }

    /// Decrypt raw bytes trying matching vault ID secret(s) first, then falling back to all others.
    pub fn decrypt_bytes(&self, vault_text: &str) -> Result<Vec<u8>, AnsibleError> {
        if self.secrets.is_empty() {
            return Err(AnsibleError::Vault(
                "vault payload encountered but no vault password or --vault-id was provided"
                    .to_string(),
            ));
        }
        let header_id = parse_vault_header_id(vault_text);

        // Try matching label first (matching upstream Ansible VaultLib precedence).
        if let Some(ref wanted_id) = header_id {
            for sec in &self.secrets {
                if &sec.id == wanted_id {
                    if let Ok(plain) = decrypt_bytes(vault_text, &sec.password) {
                        return Ok(plain);
                    }
                }
            }
        }

        // Fall back to trying remaining secrets in configured order.
        let mut last_err: Option<AnsibleError> = None;
        for sec in &self.secrets {
            if header_id.as_deref() == Some(sec.id.as_str()) {
                continue;
            }
            match decrypt_bytes(vault_text, &sec.password) {
                Ok(plain) => return Ok(plain),
                Err(e) => last_err = Some(e),
            }
        }

        Err(last_err.unwrap_or_else(|| {
            AnsibleError::Vault(
                "decryption failed: no vault secret matched (wrong password or vault ID)"
                    .to_string(),
            )
        }))
    }

    /// Decrypt a vaulted payload into a UTF-8 string using this keyring.
    pub fn decrypt_string(&self, vault_text: &str) -> Result<String, AnsibleError> {
        let bytes = self.decrypt_bytes(vault_text)?;
        String::from_utf8(bytes)
            .map_err(|e| AnsibleError::Vault(format!("decrypted vault payload is not UTF-8: {e}")))
    }

    /// Encrypt raw bytes using this keyring (emits 1.2 header with label when labeled != "default"
    /// or when `encrypt_vault_id` is explicitly provided; 1.1 otherwise).
    pub fn encrypt_bytes(
        &self,
        plaintext: &[u8],
        encrypt_vault_id: Option<&str>,
    ) -> Result<String, AnsibleError> {
        let sec = self.select_encrypt_secret(encrypt_vault_id)?;
        let label = if encrypt_vault_id.is_some() || sec.id != "default" {
            Some(sec.id.as_str())
        } else {
            None
        };
        encrypt_bytes_with_label(plaintext, &sec.password, label)
    }

    /// Re-encrypt a vaulted payload from `self` (old secrets) to `new_keyring` (new secret).
    pub fn rekey_bytes(
        &self,
        vault_text: &str,
        new_keyring: &VaultKeyring,
        new_encrypt_vault_id: Option<&str>,
    ) -> Result<String, AnsibleError> {
        let plaintext = self.decrypt_bytes(vault_text)?;
        new_keyring.encrypt_bytes(&plaintext, new_encrypt_vault_id)
    }
}

fn validate_vault_id_label(label: &str) -> Result<(), AnsibleError> {
    if label.is_empty() || label.contains(';') || label.contains('\n') || label.contains('\r') {
        return Err(AnsibleError::Vault(format!(
            "invalid vault ID label '{label}'"
        )));
    }
    Ok(())
}

/// Extract the `<label>` from a `$ANSIBLE_VAULT;1.2;AES256;<label>` header if present.
pub fn parse_vault_header_id(vault_text: &str) -> Option<String> {
    let header = vault_text.trim().lines().next()?.trim();
    let fields: Vec<&str> = header.split(';').collect();
    if fields.len() == 4
        && fields.first() == Some(&"$ANSIBLE_VAULT")
        && fields.get(1) == Some(&"1.2")
    {
        let id = fields.get(3)?.trim();
        if !id.is_empty() {
            return Some(id.to_string());
        }
    }
    None
}

/// Returns true if the input starts with an `$ANSIBLE_VAULT;` header.
pub fn is_vault_encrypted(data: &str) -> bool {
    data.trim_start().starts_with(VAULT_HEADER_PREFIX)
}

/// Read a vault password from a file (or executable script with `#!` shebang),
/// stripping trailing `\r` and `\n` (matching Ansible's `FileVaultSecret` / `ScriptVaultSecret`).
pub fn read_vault_password_file(path: &Path) -> Result<String, AnsibleError> {
    #[cfg(unix)]
    {
        if let Ok(meta) = fs::metadata(path) {
            if meta.is_file() && (meta.permissions().mode() & 0o111 != 0) {
                if let Ok(bytes) = fs::read(path) {
                    if bytes.starts_with(b"#!") {
                        let out = std::process::Command::new(path).output().map_err(|e| {
                            AnsibleError::Vault(format!(
                                "failed to run vault password script '{}': {e}",
                                path.display()
                            ))
                        })?;
                        if !out.status.success() {
                            return Err(AnsibleError::Vault(format!(
                                "vault password script '{}' exited with status {:?}",
                                path.display(),
                                out.status.code()
                            )));
                        }
                        let text = String::from_utf8(out.stdout).map_err(|e| {
                            AnsibleError::Vault(format!(
                                "vault password script '{}' produced non-UTF-8 output: {e}",
                                path.display()
                            ))
                        })?;
                        return Ok(text.trim_end_matches(['\r', '\n']).to_string());
                    }
                }
            }
        }
    }
    let raw =
        fs::read_to_string(path).map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
    Ok(raw.trim_end_matches(['\r', '\n']).to_string())
}

/// Encrypt raw bytes into the exact upstream `$ANSIBLE_VAULT;1.1;AES256` format.
pub fn encrypt_bytes(plaintext: &[u8], password: &str) -> Result<String, AnsibleError> {
    encrypt_bytes_with_label(plaintext, password, None)
}

/// Encrypt raw bytes into `$ANSIBLE_VAULT;1.1;AES256` (if `label` is `None`) or
/// `$ANSIBLE_VAULT;1.2;AES256;<label>` (if `label` is `Some`).
pub fn encrypt_bytes_with_label(
    plaintext: &[u8],
    password: &str,
    label: Option<&str>,
) -> Result<String, AnsibleError> {
    let mut salt = [0u8; SALT_LEN];
    getrandom::getrandom(&mut salt)
        .map_err(|e| AnsibleError::Vault(format!("failed to generate cryptographic salt: {e}")))?;
    encrypt_bytes_with_salt_and_label(plaintext, password, &salt, label)
}

/// Encrypt raw bytes using a caller-supplied 32-byte salt (useful for deterministic tests).
pub fn encrypt_bytes_with_salt(
    plaintext: &[u8],
    password: &str,
    salt: &[u8; SALT_LEN],
) -> Result<String, AnsibleError> {
    encrypt_bytes_with_salt_and_label(plaintext, password, salt, None)
}

/// Encrypt raw bytes using a caller-supplied 32-byte salt and optional 1.2 vault label.
pub fn encrypt_bytes_with_salt_and_label(
    plaintext: &[u8],
    password: &str,
    salt: &[u8; SALT_LEN],
    label: Option<&str>,
) -> Result<String, AnsibleError> {
    if password.is_empty() {
        return Err(AnsibleError::Vault(
            "vault password cannot be empty".to_string(),
        ));
    }
    let header = match label {
        Some(lbl) => {
            validate_vault_id_label(lbl)?;
            format!("$ANSIBLE_VAULT;1.2;AES256;{lbl}")
        }
        None => VAULT_HEADER_V1_1.to_string(),
    };

    let (aes_key, hmac_key, iv) = derive_keys(password.as_bytes(), salt);

    // PKCS7 pad plaintext to 16-byte AES block boundary.
    let pad_len = AES_BLOCK_SIZE - (plaintext.len() % AES_BLOCK_SIZE);
    let mut ciphertext = Vec::with_capacity(plaintext.len() + pad_len);
    ciphertext.extend_from_slice(plaintext);
    ciphertext.resize(plaintext.len() + pad_len, pad_len as u8);

    // Encrypt with AES-256-CTR (128-bit big-endian counter, matching Python cryptography CTR).
    let mut cipher = Aes256Ctr::new(&aes_key.into(), &iv.into());
    cipher.apply_keystream(&mut ciphertext);

    // Compute HMAC-SHA256 over the ciphertext.
    let mut mac = HmacSha256::new_from_slice(&hmac_key)
        .map_err(|e| AnsibleError::Vault(format!("HMAC initialization failed: {e}")))?;
    mac.update(&ciphertext);
    let hmac_bytes = mac.finalize().into_bytes();

    // Inner payload: "<salt_hex>\n<hmac_hex>\n<ciphertext_hex>"
    let inner = format!(
        "{}\n{}\n{}",
        hex::encode(salt),
        hex::encode(hmac_bytes),
        hex::encode(&ciphertext)
    );

    // Outer body: hex-encoded inner payload wrapped at 80 chars/line.
    let outer_hex = hex::encode(inner.as_bytes());
    let mut out = String::with_capacity(
        header.len() + 1 + outer_hex.len() + (outer_hex.len() / LINE_WRAP) + 2,
    );
    out.push_str(&header);
    out.push('\n');
    for chunk in outer_hex.as_bytes().chunks(LINE_WRAP) {
        if let Ok(line) = std::str::from_utf8(chunk) {
            out.push_str(line);
            out.push('\n');
        }
    }
    Ok(out)
}

/// Encrypt a UTF-8 string into `$ANSIBLE_VAULT;1.1;AES256` format.
pub fn encrypt_string(plaintext: &str, password: &str) -> Result<String, AnsibleError> {
    encrypt_bytes(plaintext.as_bytes(), password)
}

/// Decrypt an `$ANSIBLE_VAULT;1.1;AES256` or `$ANSIBLE_VAULT;1.2;AES256;<id>` payload into raw bytes.
pub fn decrypt_bytes(vault_text: &str, password: &str) -> Result<Vec<u8>, AnsibleError> {
    if password.is_empty() {
        return Err(AnsibleError::Vault(
            "vault password cannot be empty".to_string(),
        ));
    }

    let trimmed = vault_text.trim();
    let mut lines = trimmed.lines();
    let Some(header) = lines.next() else {
        return Err(AnsibleError::Vault("empty vault payload".to_string()));
    };

    validate_header(header.trim())?;

    let body_hex: String = lines.map(str::trim).collect();
    if body_hex.is_empty() {
        return Err(AnsibleError::Vault(
            "vault payload body is empty".to_string(),
        ));
    }

    let inner_bytes = hex::decode(&body_hex)
        .map_err(|e| AnsibleError::Vault(format!("invalid hex in vault body: {e}")))?;
    let inner_str = String::from_utf8(inner_bytes)
        .map_err(|e| AnsibleError::Vault(format!("invalid UTF-8 in vault envelope: {e}")))?;

    let inner_trimmed = inner_str.trim_end_matches(['\r', '\n']);
    let parts: Vec<&str> = inner_trimmed.split('\n').collect();
    if parts.len() != 3 {
        return Err(AnsibleError::Vault(
            "malformed vault envelope: expected exactly salt, hmac, and ciphertext lines"
                .to_string(),
        ));
    }
    let (Some(salt_hex), Some(hmac_hex), Some(cipher_hex)) =
        (parts.first(), parts.get(1), parts.get(2))
    else {
        return Err(AnsibleError::Vault(
            "malformed vault envelope: expected salt, hmac, and ciphertext lines".to_string(),
        ));
    };

    let salt = hex::decode(salt_hex.trim())
        .map_err(|e| AnsibleError::Vault(format!("invalid salt hex: {e}")))?;
    if salt.is_empty() {
        return Err(AnsibleError::Vault(
            "vault salt cannot be empty".to_string(),
        ));
    }
    let expected_hmac = hex::decode(hmac_hex.trim())
        .map_err(|e| AnsibleError::Vault(format!("invalid HMAC hex: {e}")))?;
    if expected_hmac.len() != KEY_LEN {
        return Err(AnsibleError::Vault(
            "invalid vault HMAC length: expected 32 bytes".to_string(),
        ));
    }
    let mut ciphertext = hex::decode(cipher_hex.trim())
        .map_err(|e| AnsibleError::Vault(format!("invalid ciphertext hex: {e}")))?;

    if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(AES_BLOCK_SIZE) {
        return Err(AnsibleError::Vault(
            "invalid ciphertext length: must be a non-empty multiple of 16 bytes".to_string(),
        ));
    }

    let (aes_key, hmac_key, iv) = derive_keys(password.as_bytes(), &salt);

    // Constant-time HMAC verification BEFORE decryption.
    let mut mac = HmacSha256::new_from_slice(&hmac_key)
        .map_err(|e| AnsibleError::Vault(format!("HMAC initialization failed: {e}")))?;
    mac.update(&ciphertext);
    mac.verify_slice(&expected_hmac).map_err(|_| {
        AnsibleError::Vault(
            "decryption failed: HMAC verification mismatch (wrong password or corrupted data)"
                .to_string(),
        )
    })?;

    // Decrypt AES-256-CTR.
    let mut cipher = Aes256Ctr::new(&aes_key.into(), &iv.into());
    cipher.apply_keystream(&mut ciphertext);

    // Validate and remove PKCS7 padding.
    let Some(&last_byte) = ciphertext.last() else {
        return Err(AnsibleError::Vault("empty decrypted buffer".to_string()));
    };
    let pad_len = last_byte as usize;
    if pad_len == 0 || pad_len > AES_BLOCK_SIZE || pad_len > ciphertext.len() {
        return Err(AnsibleError::Vault(
            "invalid PKCS7 padding length".to_string(),
        ));
    }
    let split_idx = ciphertext.len() - pad_len;
    let Some(pad_slice) = ciphertext.get(split_idx..) else {
        return Err(AnsibleError::Vault(
            "invalid PKCS7 padding bounds".to_string(),
        ));
    };
    if !pad_slice.iter().all(|&b| b as usize == pad_len) {
        return Err(AnsibleError::Vault(
            "invalid PKCS7 padding bytes".to_string(),
        ));
    }
    ciphertext.truncate(split_idx);
    Ok(ciphertext)
}

/// Decrypt an Ansible Vault string into a UTF-8 string.
pub fn decrypt_string(vault_text: &str, password: &str) -> Result<String, AnsibleError> {
    let bytes = decrypt_bytes(vault_text, password)?;
    String::from_utf8(bytes)
        .map_err(|e| AnsibleError::Vault(format!("decrypted vault payload is not UTF-8: {e}")))
}

fn validate_header(header: &str) -> Result<(), AnsibleError> {
    let fields: Vec<&str> = header.split(';').collect();
    let (Some(&magic), Some(&version), Some(&cipher)) =
        (fields.first(), fields.get(1), fields.get(2))
    else {
        return Err(AnsibleError::Vault(format!(
            "invalid vault header '{header}'"
        )));
    };
    if magic != "$ANSIBLE_VAULT" {
        return Err(AnsibleError::Vault(format!(
            "invalid vault magic '{magic}', expected '$ANSIBLE_VAULT'"
        )));
    }
    if version != "1.1" && version != "1.2" {
        return Err(AnsibleError::Vault(format!(
            "unsupported vault format version '{version}' (supported: 1.1, 1.2)"
        )));
    }
    if version == "1.1" && fields.len() != 3 {
        return Err(AnsibleError::Vault(format!(
            "invalid vault 1.1 header '{header}': expected 3 fields"
        )));
    }
    if version == "1.2"
        && (fields.len() != 4 || fields.get(3).is_none_or(|id| id.trim().is_empty()))
    {
        return Err(AnsibleError::Vault(format!(
            "invalid vault 1.2 header '{header}': expected non-empty vault ID"
        )));
    }
    if cipher != "AES256" {
        return Err(AnsibleError::Vault(format!(
            "unsupported vault cipher '{cipher}' (supported: AES256)"
        )));
    }
    Ok(())
}

fn derive_keys(password: &[u8], salt: &[u8]) -> ([u8; KEY_LEN], [u8; KEY_LEN], [u8; IV_LEN]) {
    let mut derived = [0u8; DERIVED_LEN];
    pbkdf2_hmac::<Sha256>(password, salt, PBKDF2_ITERATIONS, &mut derived);

    let mut aes_key = [0u8; KEY_LEN];
    let mut hmac_key = [0u8; KEY_LEN];
    let mut iv = [0u8; IV_LEN];
    aes_key.copy_from_slice(&derived[0..32]);
    hmac_key.copy_from_slice(&derived[32..64]);
    iv.copy_from_slice(&derived[64..80]);
    (aes_key, hmac_key, iv)
}
