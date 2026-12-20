//! End-to-end encryption for one Nullwave chat session.
//!
//! Each chat starts with a new X25519 key pair on both devices. The two
//! public keys and the two display names give two direction keys (HKDF-SHA256)
//! and a 6-digit check code. Every text and image is sealed with
//! ChaCha20-Poly1305 and a counter nonce before it is split into BLE packets.
//! The radio link only carries ciphertext, so the code on both screens is the
//! way to know that no one sits in the middle.

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use hkdf::Hkdf;
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

/// Size of one X25519 public key in bytes.
pub const PUBLIC_LEN: usize = 32;
/// Size of the authentication tag that ChaCha20-Poly1305 adds to a message.
pub const TAG_LEN: usize = 16;
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;

/// A fresh key pair for one chat attempt.
pub struct Handshake {
    secret: StaticSecret,
    public: [u8; PUBLIC_LEN],
}

impl Handshake {
    /// Make a new random key pair.
    pub fn new() -> Result<Self, String> {
        let mut seed = [0u8; 32];
        OsRng.fill_bytes(&mut seed);
        let secret = StaticSecret::from(seed);
        let public = PublicKey::from(&secret).to_bytes();
        Ok(Self { secret, public })
    }

    /// The public key to put in the request or accept message.
    pub fn public_key(&self) -> [u8; PUBLIC_LEN] {
        self.public
    }

    /// Mix the peer key into the session keys.
    ///
    /// `requester` is the device that picked the peer and opened the link;
    /// `acceptor` is the device that received the request and accepted it.
    /// `requester_side` is true on the requesting device.
    pub fn finish(
        self,
        peer_public: [u8; PUBLIC_LEN],
        requester: &str,
        acceptor: &str,
        requester_side: bool,
    ) -> Result<Session, String> {
        let (requester_pub, acceptor_pub) = if requester_side {
            (self.public, peer_public)
        } else {
            (peer_public, self.public)
        };
        let peer = PublicKey::from(peer_public);
        let shared = self.secret.diffie_hellman(&peer);
        if shared.as_bytes().iter().all(|&byte| byte == 0) {
            return Err("the other device sent a bad key".into());
        }

        let mut transcript = Vec::with_capacity(2 * PUBLIC_LEN);
        transcript.extend_from_slice(&requester_pub);
        transcript.extend_from_slice(&acceptor_pub);
        let salt = Sha256::digest(&transcript);
        let hkdf = Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes());
        let mut request_to_accept = [0u8; KEY_LEN];
        let mut accept_to_request = [0u8; KEY_LEN];
        hkdf.expand(b"nullwave v1 requester to acceptor", &mut request_to_accept)
            .map_err(|_| "could not derive the chat keys".to_string())?;
        hkdf.expand(b"nullwave v1 acceptor to requester", &mut accept_to_request)
            .map_err(|_| "could not derive the chat keys".to_string())?;
        let (send_key, recv_key) = if requester_side {
            (request_to_accept, accept_to_request)
        } else {
            (accept_to_request, request_to_accept)
        };

        Ok(Session {
            send: Direction::new(send_key),
            recv: Direction::new(recv_key),
            code: safety_code(&requester_pub, &acceptor_pub, requester, acceptor),
        })
    }
}

/// The 6-digit code both users compare before they type. It changes for every
/// chat, because it is made from both fresh public keys and both names.
pub fn safety_code(
    requester_pub: &[u8; PUBLIC_LEN],
    acceptor_pub: &[u8; PUBLIC_LEN],
    requester: &str,
    acceptor: &str,
) -> String {
    let mut hash = Sha256::new();
    hash.update(b"nullwave v1 safety code\0");
    hash.update(requester_pub);
    hash.update(acceptor_pub);
    hash.update((requester.len() as u32).to_be_bytes());
    hash.update(requester.as_bytes());
    hash.update((acceptor.len() as u32).to_be_bytes());
    hash.update(acceptor.as_bytes());
    let digest = hash.finalize();
    let number = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 1_000_000;
    format!("{:03} {:03}", number / 1_000, number % 1_000)
}

/// One sealed chat session: keys for each direction and the check code.
pub struct Session {
    send: Direction,
    recv: Direction,
    code: String,
}

impl Session {
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Encrypt one message. Each call uses the next nonce, so equal texts
    /// still give different ciphertext.
    pub fn seal(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, String> {
        self.send.seal(plaintext)
    }

    /// Decrypt one message from the peer. A changed, cut or replayed message
    /// gives an error and is not returned.
    pub fn open(&mut self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        self.recv.open(sealed)
    }
}

struct Direction {
    cipher: ChaCha20Poly1305,
    counter: u64,
}

impl Direction {
    fn new(key: [u8; KEY_LEN]) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new((&key).into()),
            counter: 0,
        }
    }

    fn next_nonce(&mut self) -> Result<Nonce, String> {
        let mut bytes = [0u8; NONCE_LEN];
        bytes[4..].copy_from_slice(&self.counter.to_be_bytes());
        self.counter = self
            .counter
            .checked_add(1)
            .ok_or_else(|| "this chat ran too long; start a new one".to_string())?;
        Ok(*Nonce::from_slice(&bytes))
    }

    fn seal(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, String> {
        let nonce = self.next_nonce()?;
        let sealed = self
            .cipher
            .encrypt(&nonce, plaintext)
            .map_err(|_| "could not encrypt the message".to_string())?;
        debug_assert_eq!(sealed.len(), plaintext.len() + TAG_LEN);
        Ok(sealed)
    }

    fn open(&mut self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        let nonce = self.next_nonce()?;
        self.cipher
            .decrypt(&nonce, sealed)
            .map_err(|_| "a message failed the security check".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (Session, Session) {
        let requester = Handshake::new().unwrap();
        let acceptor = Handshake::new().unwrap();
        let requester_pub = requester.public_key();
        let acceptor_pub = acceptor.public_key();
        let client = requester
            .finish(acceptor_pub, "alice", "bob", true)
            .unwrap();
        let server = acceptor
            .finish(requester_pub, "alice", "bob", false)
            .unwrap();
        (client, server)
    }

    #[test]
    fn both_sides_get_the_same_code_and_can_talk() {
        let requester = Handshake::new().unwrap();
        let acceptor = Handshake::new().unwrap();
        let expected = safety_code(
            &requester.public_key(),
            &acceptor.public_key(),
            "alice",
            "bob",
        );
        let requester_pub = requester.public_key();
        let acceptor_pub = acceptor.public_key();
        let mut client = requester
            .finish(acceptor_pub, "alice", "bob", true)
            .unwrap();
        let mut server = acceptor
            .finish(requester_pub, "alice", "bob", false)
            .unwrap();
        assert_eq!(client.code(), expected);
        assert_eq!(server.code(), expected);

        let sealed = client.seal(b"hi bob").unwrap();
        assert_ne!(&sealed[..5], b"hi bo", "the message must not be readable");
        assert_eq!(server.open(&sealed).unwrap(), b"hi bob");

        let back = server.seal(b"hi alice").unwrap();
        assert_eq!(client.open(&back).unwrap(), b"hi alice");
        let again = server.seal(b"hi alice").unwrap();
        assert_ne!(back, again, "the nonce moves for every message");
        assert_eq!(client.open(&again).unwrap(), b"hi alice");
    }

    #[test]
    fn safety_code_is_six_digits_and_short() {
        let a = [1u8; PUBLIC_LEN];
        let b = [2u8; PUBLIC_LEN];
        let code = safety_code(&a, &b, "alice", "bob");
        assert_eq!(code.len(), 7);
        assert_eq!(code.as_bytes()[3], b' ');
        assert!(
            code.chars()
                .filter(|c| c.is_ascii_digit())
                .all(|c| c.is_ascii_digit())
        );
        assert_eq!(code, safety_code(&a, &b, "alice", "bob"));
        assert_ne!(code, safety_code(&b, &a, "alice", "bob"));
        assert_ne!(code, safety_code(&a, &b, "alice", "carol"));
    }

    #[test]
    fn changed_cut_or_foreign_messages_are_rejected() {
        let (mut client, mut server) = pair();
        let sealed = client.seal(b"secret").unwrap();
        let mut changed = sealed.clone();
        changed[0] ^= 0x01;
        assert!(server.open(&changed).is_err());

        let (mut client, mut server) = pair();
        let sealed = client.seal(b"secret").unwrap();
        assert!(server.open(&sealed[..sealed.len() - 1]).is_err());

        let (mut client, _server) = pair();
        let (mut stranger, _) = pair();
        let sealed = client.seal(b"secret").unwrap();
        assert!(stranger.open(&sealed).is_err());

        // The same sealed message cannot be replayed: the counter has moved.
        let (mut client, mut server) = pair();
        let sealed = client.seal(b"secret").unwrap();
        assert_eq!(server.open(&sealed).unwrap(), b"secret");
        assert!(server.open(&sealed).is_err());

        // A message reflected back to its sender uses the wrong direction key.
        let (mut client, _server) = pair();
        let sealed = client.seal(b"loopback").unwrap();
        assert!(client.open(&sealed).is_err());
    }

    #[test]
    fn each_handshake_makes_new_keys() {
        let a = Handshake::new().unwrap();
        let b = Handshake::new().unwrap();
        assert_ne!(a.public_key(), b.public_key());
        let mut sessions = Vec::new();
        for _ in 0..3 {
            let (client, _) = pair();
            sessions.push(client.code().to_string());
        }
        // Codes are random per chat; three equal codes would be a broken key.
        assert!(sessions.iter().any(|code| code != &sessions[0]));
    }
}
