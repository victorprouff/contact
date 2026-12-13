//! Jeton horodaté signé (HMAC-SHA256) : `<timestamp>.<signature hex>`.
//!
//! Délivré par `GET <base>/<form>/token` au chargement de la page, il prouve
//! qu'un envoi arrive au moins `min_seconds` après l'affichage du formulaire
//! (les bots soumettent instantanément) et au plus `max_seconds` après.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, PartialEq, Eq)]
pub enum TokenError {
    Invalid,
    TooFast,
    Expired,
}

impl TokenError {
    pub fn code(&self) -> &'static str {
        match self {
            TokenError::Invalid => "token_invalid",
            TokenError::TooFast => "too_fast",
            TokenError::Expired => "token_expired",
        }
    }
}

pub struct Signer {
    key: Vec<u8>,
}

impl Signer {
    pub fn new(key: Vec<u8>) -> Self {
        Signer { key }
    }

    /// Clé aléatoire : les jetons émis deviennent invalides au redémarrage.
    pub fn random() -> Self {
        let mut key = vec![0u8; 32];
        getrandom::fill(&mut key).expect("générateur aléatoire indisponible");
        Signer { key }
    }

    fn mac(&self, form: &str, ts: u64) -> HmacSha256 {
        let mut mac = HmacSha256::new_from_slice(&self.key).expect("HMAC accepte toute taille de clé");
        mac.update(form.as_bytes());
        mac.update(b"\0");
        mac.update(ts.to_string().as_bytes());
        mac
    }

    pub fn issue(&self, form: &str, now: u64) -> String {
        format!("{now}.{}", to_hex(&self.mac(form, now).finalize().into_bytes()))
    }

    pub fn verify(&self, form: &str, token: &str, now: u64, min: u64, max: u64) -> Result<(), TokenError> {
        let (ts, sig) = token.split_once('.').ok_or(TokenError::Invalid)?;
        let ts: u64 = ts.parse().map_err(|_| TokenError::Invalid)?;
        let sig = from_hex(sig).ok_or(TokenError::Invalid)?;
        // Comparaison en temps constant.
        self.mac(form, ts).verify_slice(&sig).map_err(|_| TokenError::Invalid)?;
        let age = now.checked_sub(ts).ok_or(TokenError::Invalid)?;
        if age < min {
            return Err(TokenError::TooFast);
        }
        if age > max {
            return Err(TokenError::Expired);
        }
        Ok(())
    }
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xf) as usize] as char);
    }
    s
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() != 64 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_timing() {
        let s = Signer::new(b"0123456789abcdef0123456789abcdef".to_vec());
        let t = s.issue("main", 1000);
        assert_eq!(s.verify("main", &t, 1005, 3, 100), Ok(()));
        assert_eq!(s.verify("main", &t, 1001, 3, 100), Err(TokenError::TooFast));
        assert_eq!(s.verify("main", &t, 2000, 3, 100), Err(TokenError::Expired));
        assert_eq!(s.verify("main", &t, 999, 0, 100), Err(TokenError::Invalid));
    }

    #[test]
    fn rejects_tampering() {
        let s = Signer::random();
        let t = s.issue("main", 1000);
        assert_eq!(s.verify("other", &t, 1005, 3, 100), Err(TokenError::Invalid));
        let forged = t.replacen("1000", "990", 1);
        assert_eq!(s.verify("main", &forged, 1005, 3, 100), Err(TokenError::Invalid));
        assert_eq!(s.verify("main", "garbage", 1005, 3, 100), Err(TokenError::Invalid));
        assert_eq!(s.verify("main", "1000.zz", 1005, 3, 100), Err(TokenError::Invalid));
        assert!(Signer::random().verify("main", &t, 1005, 3, 100).is_err());
    }
}
