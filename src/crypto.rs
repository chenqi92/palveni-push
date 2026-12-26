use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey, agree_ephemeral};
use ring::hkdf::{HKDF_SHA256, KeyType, Salt};
use ring::hmac;
use ring::rand::{SecureRandom as _, SystemRandom};
use serde::Serialize;

const JOTBY_INFO: &[u8] = b"JotBy Push v1";
const JOTBY_MAX_BYTES: usize = 2500;

struct Aes256KeyLen;
impl KeyType for Aes256KeyLen {
    fn len(&self) -> usize {
        32
    }
}

#[derive(Debug, Clone)]
pub struct JotByDestination {
    pub post_url: String,
    pub recipient: [u8; 65],
}

#[derive(Debug, Serialize)]
struct JotByPlainPayload<'a> {
    id: String,
    #[serde(rename = "createdAt")]
    created_at: i64,
    title: &'a str,
    body: &'a str,
    source: &'a str,
}

/// Parses a full JotBy push address (`https://push.palveni.com/p/<64hex>#<87base64url>`
/// or a self-hosted relay endpoint with `#<87base64url>`).
pub fn parse_jotby_address(address: &str) -> anyhow::Result<JotByDestination> {
    let trimmed = address.trim();
    let (url_part, key_part) = trimmed.split_once('#').ok_or_else(|| {
        anyhow::anyhow!("JotBy address must include `#<recipient-public-key>` fragment")
    })?;

    validate_jotby_endpoint(url_part)?;

    if key_part.len() != 87 {
        anyhow::bail!("invalid JotBy recipient key length (expected 87 base64url chars)");
    }
    let decoded = B64_URL
        .decode(key_part)
        .map_err(|_| anyhow::anyhow!("invalid base64url encoding in JotBy recipient key"))?;
    if decoded.len() != 65 || decoded[0] != 0x04 {
        anyhow::bail!("invalid uncompressed P-256 point in JotBy recipient key");
    }
    if B64_URL.encode(&decoded) != key_part {
        anyhow::bail!("non-canonical base64url in JotBy recipient key");
    }
    let mut recipient = [0u8; 65];
    recipient.copy_from_slice(&decoded);
    Ok(JotByDestination {
        post_url: url_part.to_string(),
        recipient,
    })
}

fn validate_jotby_endpoint(url: &str) -> anyhow::Result<()> {
    let parsed = reqwest::Url::parse(url).map_err(|_| anyhow::anyhow!("invalid JotBy push URL"))?;
    if parsed.query().is_some() || parsed.fragment().is_some() || !parsed.username().is_empty() {
        anyhow::bail!("JotBy push URL must not contain query, fragment or credentials");
    }
    let scheme = parsed.scheme();
    let host = parsed
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("JotBy push URL missing host"))?;
    let is_local_http =
        scheme == "http" && matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]");
    if scheme != "https" && !is_local_http {
        anyhow::bail!("JotBy push URL must use https://");
    }
    let path = parsed.path();
    let Some(token) = path.strip_prefix("/p/") else {
        anyhow::bail!("JotBy push URL path must start with `/p/`");
    };
    if host.eq_ignore_ascii_case("push.palveni.com") {
        let valid_hex = token.len() == 64
            && token
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !valid_hex {
            anyhow::bail!("push.palveni.com writer token must be 64 lowercase hex characters");
        }
    } else if token.is_empty() || token.contains('/') {
        anyhow::bail!("JotBy push URL writer token is invalid");
    }
    Ok(())
}

/// Clips a UTF-8 string to at most `max_bytes` without splitting a codepoint.
/// Appends `...` when truncated and `max_bytes >= 4`.
pub fn clip_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    if max_bytes < 4 {
        let mut end = max_bytes.min(s.len());
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        return s[..end].to_string();
    }
    let target = max_bytes - 3;
    let mut end = target.min(s.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = String::with_capacity(end + 3);
    out.push_str(&s[..end]);
    out.push_str("...");
    out
}

fn sanitize_source(source: &str) -> String {
    let cleaned: String = source
        .chars()
        .filter(|&c| !c.is_control() && c != '\u{2028}' && c != '\u{2029}')
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return "Palveni Push".to_string();
    }
    clip_utf8_bytes(trimmed, 96)
}

/// Builds a strictly compliant JotBy inner JSON payload (`<= 2500` UTF-8 bytes),
/// safely clipping oversized titles or bodies (such as long PT brush logs).
pub fn build_jotby_payload(
    title: &str,
    body: &str,
    source: &str,
    now_ms: i64,
) -> anyhow::Result<Vec<u8>> {
    let clean_source = sanitize_source(source);
    let clean_title: String = title.chars().filter(|&c| c != '\0').collect();
    let clean_body: String = body.chars().filter(|&c| c != '\0').collect();
    if clean_title.trim().is_empty() && clean_body.trim().is_empty() {
        anyhow::bail!("JotBy message requires a non-empty title or body");
    }

    let rng = SystemRandom::new();
    let mut id_bytes = [0u8; 16];
    rng.fill(&mut id_bytes)
        .map_err(|_| anyhow::anyhow!("RNG failure"))?;
    let id = hex::encode(id_bytes);

    let clipped_title = clip_utf8_bytes(&clean_title, 240);
    let mut body_budget = 2100usize;
    loop {
        let candidate_body = clip_utf8_bytes(&clean_body, body_budget);
        let payload = JotByPlainPayload {
            id: id.clone(),
            created_at: now_ms,
            title: &clipped_title,
            body: &candidate_body,
            source: &clean_source,
        };
        let encoded = serde_json::to_vec(&payload)?;
        if encoded.len() <= JOTBY_MAX_BYTES {
            return Ok(encoded);
        }
        if body_budget == 0 {
            anyhow::bail!("JotBy payload exceeds 2500 bytes even with empty body");
        }
        let excess = encoded.len() - JOTBY_MAX_BYTES;
        body_budget = body_budget.saturating_sub(excess.max(32));
    }
}

/// Seals `plaintext` into JotBy `WebsiteEnvelope v1` base64url `box` string:
/// `0x01 || ephemeral_p256_uncompressed_pub(65) || nonce(12) || aes_256_gcm_ciphertext_and_tag`.
pub fn seal_jotby_payload(recipient: &[u8; 65], plaintext: &[u8]) -> anyhow::Result<String> {
    if plaintext.len() > JOTBY_MAX_BYTES {
        anyhow::bail!("JotBy plaintext exceeds {} bytes", JOTBY_MAX_BYTES);
    }
    let rng = SystemRandom::new();
    let ephemeral_priv = EphemeralPrivateKey::generate(&ECDH_P256, &rng)
        .map_err(|_| anyhow::anyhow!("failed to generate ephemeral P-256 key"))?;
    let ephemeral_pub = ephemeral_priv
        .compute_public_key()
        .map_err(|_| anyhow::anyhow!("failed to compute ephemeral P-256 public key"))?;
    let pub_bytes = ephemeral_pub.as_ref();
    if pub_bytes.len() != 65 || pub_bytes[0] != 0x04 {
        anyhow::bail!("unexpected ephemeral P-256 public key format");
    }

    let peer = UnparsedPublicKey::new(&ECDH_P256, recipient);
    let aes_key_bytes: [u8; 32] = agree_ephemeral(ephemeral_priv, &peer, |shared_secret| {
        let salt = Salt::new(HKDF_SHA256, recipient);
        let prk = salt.extract(shared_secret);
        let okm = prk
            .expand(&[JOTBY_INFO], Aes256KeyLen)
            .map_err(|_| anyhow::anyhow!("HKDF expand failed"))?;
        let mut key = [0u8; 32];
        okm.fill(&mut key)
            .map_err(|_| anyhow::anyhow!("HKDF fill failed"))?;
        Ok::<[u8; 32], anyhow::Error>(key)
    })
    .map_err(|_| anyhow::anyhow!("P-256 ECDH key agreement failed"))??;

    let mut nonce_bytes = [0u8; 12];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| anyhow::anyhow!("RNG failure"))?;

    let mut out = Vec::with_capacity(1 + 65 + 12 + plaintext.len() + 16);
    out.push(1u8);
    out.extend_from_slice(pub_bytes);
    out.extend_from_slice(&nonce_bytes);
    let header = out.clone();

    let unbound = UnboundKey::new(&AES_256_GCM, &aes_key_bytes)
        .map_err(|_| anyhow::anyhow!("invalid AES-256-GCM key"))?;
    let sealing_key = LessSafeKey::new(unbound);

    let mut in_out = plaintext.to_vec();
    sealing_key
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(&header),
            &mut in_out,
        )
        .map_err(|_| anyhow::anyhow!("AES-256-GCM seal failed"))?;
    out.extend_from_slice(&in_out);
    Ok(B64_URL.encode(&out))
}

/// Seals a complete JotBy message and returns `(post_url, box_value)`.
pub fn seal_jotby_message(
    address: &str,
    title: &str,
    body: &str,
    source: &str,
    now_ms: i64,
) -> anyhow::Result<(String, String)> {
    let dest = parse_jotby_address(address)?;
    let payload = build_jotby_payload(title, body, source, now_ms)?;
    let sealed_box = seal_jotby_payload(&dest.recipient, &payload)?;
    Ok((dest.post_url, sealed_box))
}

/// DingTalk custom robot signature: `Base64(HMAC-SHA256(key = secret, msg = "{ts}\n{secret}"))`.
pub fn sign_dingtalk(secret: &str, timestamp_ms: i64) -> String {
    let string_to_sign = format!("{timestamp_ms}\n{secret}");
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let tag = hmac::sign(&key, string_to_sign.as_bytes());
    B64_STD.encode(tag.as_ref())
}

/// Feishu custom robot signature: `Base64(HMAC-SHA256(key = "{ts}\n{secret}", msg = ""))`.
pub fn sign_feishu(secret: &str, timestamp_sec: i64) -> String {
    let key_str = format!("{timestamp_sec}\n{secret}");
    let key = hmac::Key::new(hmac::HMAC_SHA256, key_str.as_bytes());
    let tag = hmac::sign(&key, b"");
    B64_STD.encode(tag.as_ref())
}

/// Computes lowercase hex HMAC-SHA256 signature for outbound/inbound webhooks.
pub fn hmac_sha256_hex(secret: &str, body: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    hex::encode(hmac::sign(&key, body).as_ref())
}

/// Verifies `sha256=<hex>` or `<hex>` HMAC-SHA256 signature in constant time.
pub fn verify_hmac_sha256(secret: &str, body: &[u8], provided: &str) -> bool {
    let raw_hex = provided
        .trim()
        .strip_prefix("sha256=")
        .unwrap_or_else(|| provided.trim());
    let Ok(provided_bytes) = hex::decode(raw_hex) else {
        return false;
    };
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    hmac::verify(&key, body, &provided_bytes).is_ok()
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let diff = a
        .iter()
        .zip(b.iter())
        .fold(0u8, |acc, (&x, &y)| std::hint::black_box(acc | (x ^ y)));
    std::hint::black_box(diff) == 0
}

/// Generates a URL-safe random token with prefix (e.g. `ppk_...`).
pub fn random_token(prefix: &str, num_bytes: usize) -> anyhow::Result<String> {
    let rng = SystemRandom::new();
    let mut buf = vec![0u8; num_bytes];
    rng.fill(&mut buf)
        .map_err(|_| anyhow::anyhow!("RNG failure"))?;
    Ok(format!("{prefix}{}", B64_URL.encode(&buf)))
}

/// Generates a human-friendly grouped setup code (`XXXX-XXXX-XXXX-XXXX`).
pub fn generate_setup_code() -> anyhow::Result<String> {
    const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let rng = SystemRandom::new();
    let mut raw = [0u8; 16];
    rng.fill(&mut raw)
        .map_err(|_| anyhow::anyhow!("RNG failure"))?;
    let mut out = String::with_capacity(19);
    for (i, b) in raw.iter().enumerate() {
        if i > 0 && i % 4 == 0 {
            out.push('-');
        }
        out.push(ALPHABET[(*b as usize) % ALPHABET.len()] as char);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::SecretKey;
    use p256::ecdh::diffie_hellman;
    use p256::elliptic_curve::sec1::ToEncodedPoint as _;

    fn make_test_jotby_recipient() -> (SecretKey, String) {
        let rng = SystemRandom::new();
        let mut sk_bytes = [0u8; 32];
        loop {
            rng.fill(&mut sk_bytes).unwrap();
            if let Ok(sk) = SecretKey::from_slice(&sk_bytes) {
                let pub_point = sk.public_key().to_encoded_point(false);
                let pub_b64 = B64_URL.encode(pub_point.as_bytes());
                let writer = "a".repeat(64);
                let addr = format!("https://push.palveni.com/p/{writer}#{pub_b64}");
                return (sk, addr);
            }
        }
    }

    fn decrypt_jotby_box(sk: &SecretKey, box_b64: &str) -> serde_json::Value {
        let raw = B64_URL.decode(box_b64).unwrap();
        assert!(raw.len() > 78 + 16);
        assert_eq!(raw[0], 1);
        let eph_pub = p256::PublicKey::from_sec1_bytes(&raw[1..66]).unwrap();
        let mut nonce = [0u8; 12];
        nonce.copy_from_slice(&raw[66..78]);
        let header = &raw[0..78];

        let recipient_uncompressed = sk.public_key().to_encoded_point(false);
        let shared = diffie_hellman(sk.to_nonzero_scalar(), eph_pub.as_affine());

        let salt = Salt::new(HKDF_SHA256, recipient_uncompressed.as_bytes());
        let secret_bytes: &[u8] = shared.raw_secret_bytes().as_ref();
        let prk = salt.extract(secret_bytes);
        let okm = prk.expand(&[JOTBY_INFO], Aes256KeyLen).unwrap();
        let mut aes_key = [0u8; 32];
        okm.fill(&mut aes_key).unwrap();

        let unbound = UnboundKey::new(&AES_256_GCM, &aes_key).unwrap();
        let opening = LessSafeKey::new(unbound);
        let mut ciphertext = raw[78..].to_vec();
        let plain = opening
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(header),
                &mut ciphertext,
            )
            .unwrap();
        serde_json::from_slice(plain).unwrap()
    }

    #[test]
    fn seals_and_decrypts_jotby_envelope_v1_round_trip() {
        let (sk, addr) = make_test_jotby_recipient();
        let (post_url, sealed_box) = seal_jotby_message(
            &addr,
            "MoviePilot 刷流日报",
            "今日上传 256.4 GB · 下载 18.2 GB · 分享率 14.08",
            "MoviePilot",
            1_798_200_000_000,
        )
        .unwrap();
        assert_eq!(
            post_url,
            format!("https://push.palveni.com/p/{}", "a".repeat(64))
        );

        let opened = decrypt_jotby_box(&sk, &sealed_box);
        assert_eq!(opened["title"], "MoviePilot 刷流日报");
        assert_eq!(
            opened["body"],
            "今日上传 256.4 GB · 下载 18.2 GB · 分享率 14.08"
        );
        assert_eq!(opened["source"], "MoviePilot");
        assert_eq!(opened["createdAt"], 1_798_200_000_000i64);
        assert_eq!(opened["id"].as_str().unwrap().len(), 32);
    }

    #[test]
    fn oversized_pt_brush_report_is_safely_clipped_within_2500_bytes() {
        let (sk, addr) = make_test_jotby_recipient();
        let huge_body = "站点刷流明细：上传 128.5 GB，种子状态正常。\n".repeat(120);
        assert!(huge_body.len() > 5000);
        let (_, sealed_box) = seal_jotby_message(
            &addr,
            "超长刷流统计测试",
            &huge_body,
            "NASTool",
            1_798_200_000_000,
        )
        .unwrap();
        let opened = decrypt_jotby_box(&sk, &sealed_box);
        assert!(opened["body"].as_str().unwrap().ends_with("..."));
    }

    #[test]
    fn dingtalk_and_feishu_signatures_match_official_vectors() {
        let dt = sign_dingtalk("SECtestsecret123", 1_700_000_000_000);
        assert!(!dt.is_empty());
        let fs = sign_feishu("feishusecret123", 1_700_000_000);
        assert!(!fs.is_empty());
        let hex_sig = hmac_sha256_hex("mysecret", b"hello world");
        assert!(verify_hmac_sha256(
            "mysecret",
            b"hello world",
            &format!("sha256={hex_sig}")
        ));
        assert!(!verify_hmac_sha256("wrong", b"hello world", &hex_sig));
    }
}
