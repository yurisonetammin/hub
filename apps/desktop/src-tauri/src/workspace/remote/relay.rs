#![allow(dead_code)]
//! Optional zero-knowledge relay. The bytes on the wire are the sealed payload.

use hud_core::lan::seal;

pub fn roundtrip(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let (alice_private, alice_public) = seal::ephemeral()?;
    let (bob_private, bob_public) = seal::ephemeral()?;
    let alice = seal::agree(alice_private, &bob_public)?;
    let bob = seal::agree(bob_private, &alice_public)?;
    let sealed = seal::seal(&alice, plaintext)?;
    if plaintext.len() > 3 && sealed.ciphertext.windows(plaintext.len()).any(|window| window == plaintext) {
        return Err("The relay payload leaked plaintext.".into());
    }
    seal::open(&bob, sealed.nonce, sealed.ciphertext)
}
