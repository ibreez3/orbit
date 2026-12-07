use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::Aes256Gcm;
use anyhow::{anyhow, bail, Result};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use rand_bytes::fill_random;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const ENVELOPE_FORMAT: &str = "ORBSYNC1";
pub const ENVELOPE_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_KDF_ITERATIONS: u32 = 600_000;

mod rand_bytes {
    use aes_gcm::aead::rand_core::RngCore;
    use aes_gcm::aead::OsRng;

    pub fn fill_random(dest: &mut [u8]) {
        OsRng.fill_bytes(dest);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EncryptedEnvelope {
    pub format: String,
    pub schema_version: u32,
    pub kdf: String,
    pub iterations: u32,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
}

fn envelope_aad(format: &str, schema_version: u32, iterations: u32) -> Vec<u8> {
    format!("{format}:v{schema_version}:{iterations}").into_bytes()
}

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut k_block = [0u8; BLOCK];
    if key.len() > BLOCK {
        let digest = Sha256::digest(key);
        k_block[..32].copy_from_slice(&digest);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let outer_hash = outer.finalize();

    let mut out = [0u8; 32];
    out.copy_from_slice(&outer_hash);
    out
}

pub fn pbkdf2_hmac_sha256(passphrase: &[u8], salt: &[u8], iterations: u32) -> Result<[u8; 32]> {
    if iterations == 0 {
        bail!("PBKDF2 迭代次数必须大于 0");
    }
    let mut key = [0u8; 32];
    let rc = unsafe {
        openssl_sys::PKCS5_PBKDF2_HMAC(
            passphrase.as_ptr() as *const std::os::raw::c_char,
            passphrase.len() as std::os::raw::c_int,
            salt.as_ptr(),
            salt.len() as std::os::raw::c_int,
            iterations as std::os::raw::c_int,
            openssl_sys::EVP_sha256(),
            key.len() as std::os::raw::c_int,
            key.as_mut_ptr(),
        )
    };
    if rc != 1 {
        bail!("PBKDF2-HMAC-SHA256 密钥派生失败");
    }
    Ok(key)
}

pub fn seal_payload_with_iterations(
    plaintext: &[u8],
    passphrase: &str,
    iterations: u32,
) -> Result<Vec<u8>> {
    if passphrase.is_empty() {
        bail!("同步口令不能为空");
    }
    let mut salt = [0u8; 32];
    let mut nonce = [0u8; 12];
    fill_random(&mut salt);
    fill_random(&mut nonce);

    let key = pbkdf2_hmac_sha256(passphrase.as_bytes(), &salt, iterations)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| anyhow!("初始化 AES-256-GCM 失败"))?;
    let aad = envelope_aad(ENVELOPE_FORMAT, ENVELOPE_SCHEMA_VERSION, iterations);
    let ciphertext = cipher
        .encrypt(
            aes_gcm::Nonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| anyhow!("加密同步载荷失败"))?;

    let env = EncryptedEnvelope {
        format: ENVELOPE_FORMAT.to_string(),
        schema_version: ENVELOPE_SCHEMA_VERSION,
        kdf: "PBKDF2-HMAC-SHA256".to_string(),
        iterations,
        salt_b64: BASE64.encode(salt),
        nonce_b64: BASE64.encode(nonce),
        ciphertext_b64: BASE64.encode(ciphertext),
    };
    Ok(serde_json::to_vec(&env)?)
}

pub fn seal_payload(plaintext: &[u8], passphrase: &str) -> Result<Vec<u8>> {
    seal_payload_with_iterations(plaintext, passphrase, DEFAULT_KDF_ITERATIONS)
}

pub fn open_payload(envelope_bytes: &[u8], passphrase: &str) -> Result<Vec<u8>> {
    if passphrase.is_empty() {
        bail!("同步口令不能为空");
    }
    let env: EncryptedEnvelope = serde_json::from_slice(envelope_bytes)
        .map_err(|_| anyhow!("备份或同步包格式损坏（非有效的 ORBSYNC1 信封）"))?;
    if env.format != ENVELOPE_FORMAT {
        bail!("不支持的同步格式版本: {}", env.format);
    }
    if env.schema_version != ENVELOPE_SCHEMA_VERSION {
        bail!("不支持的同步数据结构版本: {}", env.schema_version);
    }
    if env.kdf != "PBKDF2-HMAC-SHA256" || env.iterations < 1_000 {
        bail!("不受支持的密钥派生参数");
    }
    let salt = BASE64
        .decode(&env.salt_b64)
        .map_err(|_| anyhow!("同步包 salt 解码失败"))?;
    let nonce = BASE64
        .decode(&env.nonce_b64)
        .map_err(|_| anyhow!("同步包 nonce 解码失败"))?;
    let ciphertext = BASE64
        .decode(&env.ciphertext_b64)
        .map_err(|_| anyhow!("同步包密文解码失败"))?;
    if nonce.len() != 12 || salt.len() < 16 {
        bail!("同步包加密参数长度无效");
    }

    let key = pbkdf2_hmac_sha256(passphrase.as_bytes(), &salt, env.iterations)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| anyhow!("初始化 AES-256-GCM 失败"))?;
    let aad = envelope_aad(&env.format, env.schema_version, env.iterations);
    cipher
        .decrypt(
            aes_gcm::Nonce::from_slice(&nonce),
            Payload {
                msg: &ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| anyhow!("解密失败：同步口令错误或数据已被篡改"))
}
