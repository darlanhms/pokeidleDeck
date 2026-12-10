//! A cifra entre o deck e o celular (docs/companion.md): ECDH P-256, HKDF-SHA256 e AES-256-GCM.

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use p256::{ecdh::diffie_hellman, elliptic_curve::sec1::ToEncodedPoint, PublicKey, SecretKey};
use rand_core::{OsRng, RngCore};
use sha2::Sha256;

pub const INFO: &[u8] = b"pokeidle-companion/1";
pub const TO_PHONE: &[u8] = b"d2p";
pub const TO_DECK: &[u8] = b"p2d";

pub fn b64u(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn from_b64u(text: &str) -> Result<Vec<u8>, String> {
    URL_SAFE_NO_PAD.decode(text.trim_end_matches('=')).map_err(|e| e.to_string())
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

pub fn new_secret() -> SecretKey {
    SecretKey::random(&mut OsRng)
}

pub fn secret_from_b64u(text: &str) -> Result<SecretKey, String> {
    SecretKey::from_slice(&from_b64u(text)?).map_err(|e| e.to_string())
}

pub fn secret_to_b64u(secret: &SecretKey) -> String {
    b64u(&secret.to_bytes())
}

/// 65 bytes, não comprimida.
pub fn public_raw(public: &PublicKey) -> Vec<u8> {
    public.to_encoded_point(false).as_bytes().to_vec()
}

pub fn parse_public(raw: &[u8]) -> Result<PublicKey, String> {
    PublicKey::from_sec1_bytes(raw).map_err(|e| e.to_string())
}

pub fn ecdh(secret: &SecretKey, public: &PublicKey) -> [u8; 32] {
    let shared = diffie_hellman(secret.to_nonzero_scalar(), public.as_affine());
    let mut out = [0u8; 32];
    out.copy_from_slice(shared.raw_secret_bytes());
    out
}

pub fn proof_ok(pairing_secret: &[u8], phone_public: &[u8], proof: &[u8]) -> bool {
    let Ok(mut mac) = <Hmac<Sha256> as Mac>::new_from_slice(pairing_secret) else { return false };
    mac.update(phone_public);
    mac.verify_slice(proof).is_ok()
}

pub fn session_key(shared: &[u8], room: &[u8], n_deck: &[u8], n_phone: &[u8]) -> [u8; 32] {
    let info = [INFO, n_deck, n_phone].concat();
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(Some(room), shared)
        .expand(&info, &mut key)
        .expect("32 bytes cabem no HKDF");
    key
}

/// Uma sessão com um celular: a chave e os contadores de cada sentido (o `seq` barra repetição pelo relay).
pub struct Session {
    cipher: Aes256Gcm,
    sent: u64,
    received: u64,
}

impl Session {
    pub fn new(key: &[u8; 32]) -> Self {
        Self { cipher: Aes256Gcm::new(key.into()), sent: 0, received: 0 }
    }

    pub fn seal(&mut self, message: &serde_json::Value) -> String {
        self.sent += 1;
        let mut body = message.clone();
        if let Some(map) = body.as_object_mut() {
            map.insert("seq".into(), self.sent.into());
        }
        seal(&self.cipher, &serde_json::to_vec(&body).unwrap_or_default(), TO_PHONE)
    }

    pub fn open(&mut self, sealed: &str) -> Option<serde_json::Value> {
        let plain = open(&self.cipher, sealed, TO_DECK)?;
        let message: serde_json::Value = serde_json::from_slice(&plain).ok()?;
        let seq = message.get("seq")?.as_u64()?;
        if seq <= self.received {
            return None;
        }
        self.received = seq;
        Some(message)
    }
}

pub fn seal(cipher: &Aes256Gcm, plain: &[u8], aad: &[u8]) -> String {
    let iv: [u8; 12] = random();
    let sealed = cipher
        .encrypt(Nonce::from_slice(&iv), Payload { msg: plain, aad })
        .expect("AES-GCM não falha ao cifrar");
    b64u(&[&iv[..], &sealed].concat())
}

pub fn open(cipher: &Aes256Gcm, sealed: &str, aad: &[u8]) -> Option<Vec<u8>> {
    let bytes = from_b64u(sealed).ok()?;
    if bytes.len() < 12 + 16 {
        return None;
    }
    let (iv, body) = bytes.split_at(12);
    cipher.decrypt(Nonce::from_slice(iv), Payload { msg: body, aad }).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_reach_the_same_key_and_reject_replays() {
        let deck = new_secret();
        let phone = new_secret();
        let room: [u8; 16] = random();
        let (nd, np): ([u8; 16], [u8; 16]) = (random(), random());
        let k_deck = session_key(&ecdh(&deck, &phone.public_key()), &room, &nd, &np);
        let k_phone = session_key(&ecdh(&phone, &deck.public_key()), &room, &nd, &np);
        assert_eq!(k_deck, k_phone);

        let phone_cipher = Aes256Gcm::new((&k_phone).into());
        let mut session = Session::new(&k_deck);
        let first = seal(&phone_cipher, br#"{"t":"oi","seq":1}"#, TO_DECK);
        assert_eq!(session.open(&first).unwrap()["t"], "oi");
        assert!(session.open(&first).is_none());
        let wrong_way = seal(&phone_cipher, br#"{"t":"oi","seq":2}"#, TO_PHONE);
        assert!(session.open(&wrong_way).is_none());

        let to_phone = session.seal(&serde_json::json!({ "t": "config" }));
        let plain = open(&phone_cipher, &to_phone, TO_PHONE).unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&plain).unwrap()["seq"], 1);
    }

    #[test]
    fn pairing_proof_needs_the_qr_secret() {
        let secret: [u8; 16] = random();
        let phone = public_raw(&new_secret().public_key());
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&secret).unwrap();
        mac.update(&phone);
        let proof = mac.finalize().into_bytes();
        assert!(proof_ok(&secret, &phone, &proof));
        assert!(!proof_ok(&random::<16>(), &phone, &proof));
    }
    /// Gerado pelo `companion/public/crypto.js` (a PWA): o deck precisa abrir o que o celular cifra.
    #[test]
    fn opens_what_the_pwa_sealed() {
        let deck = secret_from_b64u("Bu8phqcuGq-EJKKy-wTl_VcdJTyE5aSfbUGhuw3dd4k").unwrap();
        let phone_raw = from_b64u("BHK8DUg6v6iqqws5CrpRsbDxXFMPPv4cRQGJOKBcGdJz5mxFheazwGkAeq_EgV99RRyWhnfp2bUpFAfyswmJRfE").unwrap();
        let phone = parse_public(&phone_raw).unwrap();
        let [room, nd, np, p] = ["tPkNsFCwvPPGAeKAX3Ef_w", "2ruDA5wUkr97aTY-20yfag", "KRDECjDmHyHeid0d3bOWqw", "jUMmBeFfBvCKbQEmCUgB_Q"]
            .map(|v| from_b64u(v).unwrap());
        let proof = from_b64u("cWod54I7y6PYyqyAhI1YzZqRRft1x4f26-eZoiK2bVU").unwrap();
        assert!(proof_ok(&p, &phone_raw, &proof));
        let key = session_key(&ecdh(&deck, &phone), &room, &nd, &np);
        let message = Session::new(&key)
            .open("ZQJbjykY5-vLVC0sSgPIjdg5x8a51rXaeaEZgs5kqJ7CQtLpMR_bN6S9gtxxutsyLLeo7susGMkwTmJlaLwTJq8m872K1I2RttUJG1eX")
            .unwrap();
        assert_eq!(message["t"], "alertas");
        assert_eq!(message["notaMin"], 3.5);
    }
}
