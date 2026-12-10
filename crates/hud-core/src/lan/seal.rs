//! End-to-end payload sealing. A relay only ever sees the ciphertext.

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, X25519};
use ring::rand::{SecureRandom, SystemRandom};

pub struct Sealed {
    pub nonce: [u8; 12],
    pub ciphertext: Vec<u8>,
}

pub fn agree(private: EphemeralPrivateKey, peer_public: &[u8]) -> Result<[u8; 32], String> {
    let peer = UnparsedPublicKey::new(&X25519, peer_public);
    agree_ephemeral(private, &peer, |material| {
        let mut key = [0u8; 32];
        let take = material.len().min(32);
        key[..take].copy_from_slice(&material[..take]);
        key
    })
    .map_err(|_| "X25519 agreement failed.".to_owned())
}

pub fn ephemeral() -> Result<(EphemeralPrivateKey, Vec<u8>), String> {
    let rng = SystemRandom::new();
    let private = EphemeralPrivateKey::generate(&X25519, &rng).map_err(|_| "Could not generate an X25519 key.".to_owned())?;
    let public = private.compute_public_key().map_err(|_| "Could not publish the X25519 key.".to_owned())?;
    Ok((private, public.as_ref().to_vec()))
}

pub fn seal(key: &[u8; 32], plaintext: &[u8]) -> Result<Sealed, String> {
    let rng = SystemRandom::new();
    let mut nonce = [0u8; 12];
    rng.fill(&mut nonce).map_err(|_| "Could not generate a nonce.".to_owned())?;
    let unbound = UnboundKey::new(&AES_256_GCM, key).map_err(|_| "Invalid AES key.".to_owned())?;
    let mut body = plaintext.to_vec();
    LessSafeKey::new(unbound)
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut body)
        .map_err(|_| "Could not seal the payload.".to_owned())?;
    Ok(Sealed { nonce, ciphertext: body })
}

pub fn open(key: &[u8; 32], nonce: [u8; 12], mut ciphertext: Vec<u8>) -> Result<Vec<u8>, String> {
    let unbound = UnboundKey::new(&AES_256_GCM, key).map_err(|_| "Invalid AES key.".to_owned())?;
    let plain = LessSafeKey::new(unbound)
        .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::empty(), ciphertext.as_mut_slice())
        .map_err(|_| "Could not open the payload.".to_owned())?;
    Ok(plain.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_sees_only_ciphertext() {
        let (alice_private, alice_public) = ephemeral().unwrap();
        let (bob_private, bob_public) = ephemeral().unwrap();
        let alice_key = agree(alice_private, &bob_public).unwrap();
        let bob_key = agree(bob_private, &alice_public).unwrap();
        assert_eq!(alice_key, bob_key);
        let sealed = seal(&alice_key, b"diff and prompt").unwrap();
        assert!(!sealed.ciphertext.windows(4).any(|window| window == b"diff"));
        let opened = open(&bob_key, sealed.nonce, sealed.ciphertext).unwrap();
        assert_eq!(opened, b"diff and prompt");
    }
}
