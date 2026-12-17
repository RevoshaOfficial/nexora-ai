//! The owner token (public #958): the app starts its brain with a fresh random
//! token in FREEFALL_OWNER_TOKEN. Such a brain serves only sessions that prove
//! the token (HMAC-SHA256 over a fresh nonce), and only the owner may turn on
//! Drive. The brain proves it back, so a program squatting on the port cannot
//! pose as Freefall's brain. Windows CNG does the hashing and the randomness.

use windows::Win32::Security::Cryptography::{
    BCRYPT_ALG_HANDLE, BCRYPT_ALG_HANDLE_HMAC_FLAG, BCRYPT_SHA256_ALGORITHM, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
    BCryptCloseAlgorithmProvider, BCryptGenRandom, BCryptHash, BCryptOpenAlgorithmProvider,
};
use windows::core::PCWSTR;

use crate::app::bridge::Secret;

pub const TOKEN_ENV: &str = "FREEFALL_OWNER_TOKEN";
const APP_ROLE: &[u8] = b"freefall owner app\n";
const BRAIN_ROLE: &[u8] = b"freefall owner brain\n";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `n` random bytes as hex (2n characters, letters and digits only).
pub fn random_hex(n: usize) -> Result<String, String> {
    let mut buf = vec![0u8; n];
    // SAFETY: fills our buffer from the system RNG.
    unsafe { BCryptGenRandom(None, &mut buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(|e| format!("random: {e}"))?;
    Ok(hex(&buf))
}

pub fn hmac_sha256_hex(key: &[u8], message: &[u8]) -> Result<String, String> {
    let mut alg = BCRYPT_ALG_HANDLE::default();
    let mut out = [0u8; 32];
    // SAFETY: open, hash into our buffer, close; the handle never leaves here.
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut alg,
            BCRYPT_SHA256_ALGORITHM,
            PCWSTR::null(),
            BCRYPT_ALG_HANDLE_HMAC_FLAG,
        )
        .ok()
        .map_err(|e| format!("hmac: {e}"))?;
        let hashed = BCryptHash(alg, Some(key), message, &mut out);
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
        hashed.ok().map_err(|e| format!("hmac: {e}"))?;
    }
    Ok(hex(&out))
}

/// The token the app started its brain with.
pub struct Owner {
    token: Secret,
}

impl Owner {
    pub fn new() -> Result<Owner, String> {
        Ok(Owner {
            token: Secret(random_hex(32)?),
        })
    }

    /// For the brain's environment only; never logged or written.
    pub fn token(&self) -> &str {
        &self.token.0
    }

    /// A fresh (nonce, proof) for one session.create.
    pub fn prove(&self) -> Result<(String, String), String> {
        let nonce = random_hex(32)?;
        let proof = hmac_sha256_hex(self.token.0.as_bytes(), &[APP_ROLE, nonce.as_bytes()].concat())?;
        Ok((nonce, proof))
    }

    /// Whether `answer` (session.created's owner_proof) is the brain's proof
    /// for `nonce`.
    pub fn brain_answered(&self, nonce: &str, answer: Option<&str>) -> bool {
        let Some(answer) = answer else { return false };
        let Ok(want) = hmac_sha256_hex(self.token.0.as_bytes(), &[BRAIN_ROLE, nonce.as_bytes()].concat()) else {
            return false;
        };
        // Not secret-dependent timing worth guarding: the answer is public.
        want == answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231_case_2() {
        assert_eq!(
            hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?").unwrap(),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn proofs_are_fresh_and_checkable() {
        let owner = Owner::new().unwrap();
        assert_eq!(owner.token().len(), 64);
        let (n1, p1) = owner.prove().unwrap();
        let (n2, p2) = owner.prove().unwrap();
        assert_ne!(n1, n2);
        assert_ne!(p1, p2);
        assert!(n1.len() >= 32 && n1.chars().all(|c| c.is_ascii_alphanumeric()));
        let brain = hmac_sha256_hex(owner.token().as_bytes(), &[BRAIN_ROLE, n1.as_bytes()].concat()).unwrap();
        assert!(owner.brain_answered(&n1, Some(&brain)));
        assert!(!owner.brain_answered(&n2, Some(&brain)), "another nonce");
        assert!(
            !owner.brain_answered(&n1, Some(&p1)),
            "the app's own proof is not the brain's"
        );
        assert!(!owner.brain_answered(&n1, None));
    }
}
