use crate::error::AnsibleError;
use aes::cipher::{KeyIvInit, StreamCipher};
use aes::Aes256;
use ctr::Ctr128BE;
use hmac::{Hmac, Mac};
use pbkdf2::pbkdf2_hmac;
use sha2::Sha256;
use std::fs;
use std::path::Path;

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

/// Returns true if the input starts with an `$ANSIBLE_VAULT;` header.
pub fn is_vault_encrypted(data: &str) -> bool {
    data.trim_start().starts_with(VAULT_HEADER_PREFIX)
}

/// Read a vault password from a file, stripping trailing `\r` and `\n` (matching Ansible's `FileVaultSecret`).
pub fn read_vault_password_file(path: &Path) -> Result<String, AnsibleError> {
    let raw =
        fs::read_to_string(path).map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
    Ok(raw.trim_end_matches(['\r', '\n']).to_string())
}

/// Encrypt raw bytes into the exact upstream `$ANSIBLE_VAULT;1.1;AES256` format.
pub fn encrypt_bytes(plaintext: &[u8], password: &str) -> Result<String, AnsibleError> {
    let mut salt = [0u8; SALT_LEN];
    getrandom::getrandom(&mut salt)
        .map_err(|e| AnsibleError::Vault(format!("failed to generate cryptographic salt: {e}")))?;
    encrypt_bytes_with_salt(plaintext, password, &salt)
}

/// Encrypt raw bytes using a caller-supplied 32-byte salt (useful for deterministic tests).
pub fn encrypt_bytes_with_salt(
    plaintext: &[u8],
    password: &str,
    salt: &[u8; SALT_LEN],
) -> Result<String, AnsibleError> {
    if password.is_empty() {
        return Err(AnsibleError::Vault(
            "vault password cannot be empty".to_string(),
        ));
    }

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
        VAULT_HEADER_V1_1.len() + 1 + outer_hex.len() + (outer_hex.len() / LINE_WRAP) + 2,
    );
    out.push_str(VAULT_HEADER_V1_1);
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
