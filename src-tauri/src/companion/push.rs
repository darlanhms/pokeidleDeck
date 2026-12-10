//! Web Push direto do deck: VAPID (RFC 8292) e corpo cifrado em aes128gcm (RFC 8291). O serviço de push só vê
//! bytes cifrados; nenhum servidor nosso participa.

use super::crypto::{b64u, ecdh, from_b64u, new_secret, parse_public, public_raw, random};
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes128Gcm, Nonce,
};
use hkdf::Hkdf;
use p256::{
    ecdsa::{signature::Signer, Signature, SigningKey},
    SecretKey,
};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

const SUBJECT: &str = "https://github.com/darlanhms/pokeidleDeck";
const RECORD_SIZE: u32 = 4096;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Subscription {
    pub endpoint: String,
    pub keys: SubscriptionKeys,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubscriptionKeys {
    pub p256dh: String,
    pub auth: String,
}

pub enum Outcome {
    Sent,
    /// 404/410: o celular desfez a assinatura.
    Gone,
    Failed(String),
}

pub fn encrypt(sub: &Subscription, plain: &[u8]) -> Result<Vec<u8>, String> {
    let ua_public_raw = from_b64u(&sub.keys.p256dh)?;
    let ua_public = parse_public(&ua_public_raw)?;
    let auth = from_b64u(&sub.keys.auth)?;
    let local = new_secret();
    let as_public = public_raw(&local.public_key());
    let shared = ecdh(&local, &ua_public);

    let key_info = [b"WebPush: info\0".as_slice(), &ua_public_raw, &as_public].concat();
    let mut ikm = [0u8; 32];
    Hkdf::<Sha256>::new(Some(&auth), &shared).expand(&key_info, &mut ikm).map_err(|e| e.to_string())?;

    let salt: [u8; 16] = random();
    let prk = Hkdf::<Sha256>::new(Some(&salt), &ikm);
    let mut cek = [0u8; 16];
    let mut nonce = [0u8; 12];
    prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek).map_err(|e| e.to_string())?;
    prk.expand(b"Content-Encoding: nonce\0", &mut nonce).map_err(|e| e.to_string())?;

    let record = [plain, &[2u8]].concat();
    let sealed = Aes128Gcm::new((&cek).into())
        .encrypt(Nonce::from_slice(&nonce), record.as_slice())
        .map_err(|e| e.to_string())?;

    let mut body = Vec::with_capacity(16 + 4 + 1 + as_public.len() + sealed.len());
    body.extend_from_slice(&salt);
    body.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    body.push(as_public.len() as u8);
    body.extend_from_slice(&as_public);
    body.extend_from_slice(&sealed);
    Ok(body)
}

pub fn vapid_header(vapid: &SecretKey, endpoint: &str, now_secs: u64) -> Result<String, String> {
    let origin = origin(endpoint)?;
    let header = b64u(br#"{"typ":"JWT","alg":"ES256"}"#);
    let claims = serde_json::json!({ "aud": origin, "exp": now_secs + 12 * 3600, "sub": SUBJECT });
    let unsigned = format!("{header}.{}", b64u(claims.to_string().as_bytes()));
    let signature: Signature = SigningKey::from(vapid).sign(unsigned.as_bytes());
    let public = b64u(&public_raw(&vapid.public_key()));
    Ok(format!("vapid t={unsigned}.{}, k={public}", b64u(&signature.to_bytes())))
}

fn origin(endpoint: &str) -> Result<String, String> {
    let rest = endpoint.strip_prefix("https://").ok_or("o endpoint do push não é https")?;
    let host = rest.split('/').next().unwrap_or_default();
    if host.is_empty() {
        return Err("endpoint sem host".into());
    }
    Ok(format!("https://{host}"))
}

/// Bloqueia: chamar fora do runtime assíncrono.
pub fn send(vapid: &SecretKey, sub: &Subscription, message: &serde_json::Value) -> Outcome {
    let now = crate::deck::now_ms() / 1000;
    let result = encrypt(sub, message.to_string().as_bytes()).and_then(|body| {
        let auth = vapid_header(vapid, &sub.endpoint, now)?;
        crate::live_check::agent()
            .post(&sub.endpoint)
            .set("TTL", "86400")
            .set("Urgency", "high")
            .set("Content-Encoding", "aes128gcm")
            .set("Content-Type", "application/octet-stream")
            .set("Authorization", &auth)
            .send_bytes(&body)
            .map_err(|err| match err {
                ureq::Error::Status(code, _) if code == 404 || code == 410 => "gone".to_owned(),
                ureq::Error::Status(code, resp) => format!("{code} {}", resp.into_string().unwrap_or_default()),
                other => other.to_string(),
            })
    });
    match result {
        Ok(_) => Outcome::Sent,
        Err(err) if err == "gone" => Outcome::Gone,
        Err(err) => Outcome::Failed(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::{signature::Verifier, VerifyingKey};

    /// Decifra como o navegador faria (RFC 8291 do lado do celular).
    fn decrypt(ua: &SecretKey, auth: &[u8], body: &[u8]) -> Vec<u8> {
        let (salt, rest) = body.split_at(16);
        let id_len = rest[4] as usize;
        let as_public = &rest[5..5 + id_len];
        let sealed = &rest[5 + id_len..];
        let shared = ecdh(ua, &parse_public(as_public).unwrap());
        let key_info = [b"WebPush: info\0".as_slice(), &public_raw(&ua.public_key()), as_public].concat();
        let mut ikm = [0u8; 32];
        Hkdf::<Sha256>::new(Some(auth), &shared).expand(&key_info, &mut ikm).unwrap();
        let prk = Hkdf::<Sha256>::new(Some(salt), &ikm);
        let (mut cek, mut nonce) = ([0u8; 16], [0u8; 12]);
        prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek).unwrap();
        prk.expand(b"Content-Encoding: nonce\0", &mut nonce).unwrap();
        let mut plain = Aes128Gcm::new((&cek).into()).decrypt(Nonce::from_slice(&nonce), sealed).unwrap();
        assert_eq!(plain.pop(), Some(2));
        plain
    }

    #[test]
    fn the_browser_side_can_read_the_payload() {
        let ua = new_secret();
        let auth: [u8; 16] = random();
        let sub = Subscription {
            endpoint: "https://web.push.apple.com/abc".into(),
            keys: SubscriptionKeys { p256dh: b64u(&public_raw(&ua.public_key())), auth: b64u(&auth) },
        };
        let body = encrypt(&sub, br#"{"title":"oi"}"#).unwrap();
        assert_eq!(&body[16..20], &4096u32.to_be_bytes());
        assert_eq!(decrypt(&ua, &auth, &body), br#"{"title":"oi"}"#);
    }

    #[test]
    fn vapid_token_is_signed_for_the_push_origin() {
        let vapid = new_secret();
        let header = vapid_header(&vapid, "https://fcm.googleapis.com/fcm/send/xyz", 1000).unwrap();
        let token = header.strip_prefix("vapid t=").unwrap().split(", k=").next().unwrap();
        let parts: Vec<&str> = token.split('.').collect();
        let claims: serde_json::Value = serde_json::from_slice(&from_b64u(parts[1]).unwrap()).unwrap();
        assert_eq!(claims["aud"], "https://fcm.googleapis.com");
        assert_eq!(claims["exp"], 1000 + 12 * 3600);
        let signature = Signature::from_slice(&from_b64u(parts[2]).unwrap()).unwrap();
        let unsigned = format!("{}.{}", parts[0], parts[1]);
        assert!(VerifyingKey::from(vapid.public_key()).verify(unsigned.as_bytes(), &signature).is_ok());
    }
}
