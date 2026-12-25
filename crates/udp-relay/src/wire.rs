//! What goes over the line.
//!
//! A device says hello and gets a cookie for its address. It signs the cookie with the key of its
//! iroh endpoint, so nobody else can receive its packets, and proves that it knows the invite code
//! without sending it. The relay keeps nothing before that, and never answers with more than it got.
//!
//! Every packet starts with its kind. The kinds keep clear of QUIC (0x40 and above) and STUN (0 to 3).

use iroh_base::{PublicKey, SecretKey, Signature};

pub const VERSION: u8 = 1;

pub const HELLO: u8 = 0x21;
pub const CHALLENGE: u8 = 0x22;
pub const AUTH: u8 = 0x23;
pub const ACCEPT: u8 = 0x24;
pub const REFUSE: u8 = 0x25;
/// Kinds from here on carry the tag of the registration.
pub const PACKET: u8 = 0x26;
pub const REPAIR: u8 = 0x27;
pub const PING: u8 = 0x28;
pub const PONG: u8 = 0x29;
pub const FIND: u8 = 0x2a;
pub const FOUND: u8 = 0x2b;
/// The relay does not know this address, for example after a restart.
pub const UNKNOWN: u8 = 0x2c;
pub const BYE: u8 = 0x2d;

/// Larger packets are dropped, and QUIC settles below. With all headers this stays within 1400 bytes.
pub const MAX_PAYLOAD: usize = 1350;
/// Room for the largest packet.
pub const MAX_PACKET: usize = 1500;

const HELLO_LEN: usize = 64;

pub type Cookie = [u8; 16];

fn take<const N: usize>(from: &mut &[u8]) -> Option<[u8; N]> {
    let (head, rest) = from.split_first_chunk::<N>()?;
    *from = rest;
    Some(*head)
}

pub fn hello(id: &PublicKey) -> Vec<u8> {
    let mut p = vec![HELLO, VERSION];
    p.extend_from_slice(id.as_bytes());
    p.resize(HELLO_LEN, 0);
    p
}

/// The endpoint that wants to register.
pub fn parse_hello(p: &[u8]) -> Option<[u8; 32]> {
    let mut rest = p.strip_prefix(&[HELLO, VERSION]).filter(|_| p.len() >= HELLO_LEN)?;
    take(&mut rest)
}

pub fn challenge(cookie: &Cookie) -> Vec<u8> {
    [&[CHALLENGE, VERSION][..], cookie].concat()
}

pub fn parse_challenge(p: &[u8]) -> Option<Cookie> {
    take(&mut p.strip_prefix(&[CHALLENGE, VERSION])?)
}

/// A registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Auth {
    pub id: PublicKey,
    /// Stays the same while the program runs, so that a device keeps its place when its address changes.
    pub instance: [u8; 16],
    /// Tells a repeated packet from a new registration.
    pub attempt: u32,
    pub cookie: Cookie,
    pub proof: [u8; 16],
    /// Others may look for this device. Not set where it only calls others.
    pub listed: bool,
}

fn proof(invite: &str, cookie: &Cookie, id: &[u8; 32]) -> [u8; 16] {
    let key = blake3::derive_key("fastdesk udp relay v1 invite", invite.trim().as_bytes());
    let mut h = blake3::Hasher::new_keyed(&key);
    h.update(cookie).update(id);
    h.finalize().as_bytes()[..16].try_into().expect("16 bytes")
}

impl Auth {
    pub fn new(key: &SecretKey, instance: [u8; 16], attempt: u32, cookie: Cookie, invite: Option<&str>, listed: bool) -> Self {
        let id = key.public();
        let proof = invite.map_or([0; 16], |code| proof(code, &cookie, id.as_bytes()));
        Self { id, instance, attempt, cookie, proof, listed }
    }

    fn fields(&self) -> Vec<u8> {
        let attempt = self.attempt.to_be_bytes();
        [&self.id.as_bytes()[..], &self.instance, &attempt, &self.cookie, &self.proof, &[self.listed.into()]].concat()
    }

    fn signed(&self) -> Vec<u8> {
        [&b"fastdesk udp relay v1 register"[..], &self.fields()].concat()
    }

    pub fn encode(&self, key: &SecretKey) -> Vec<u8> {
        let mut p = vec![AUTH, VERSION];
        p.extend_from_slice(&self.fields());
        p.extend_from_slice(&key.sign(&self.signed()).to_bytes());
        p
    }

    /// `known` checks the cookie before the costly signature.
    pub fn parse(p: &[u8], known: impl FnOnce(&[u8; 32], &Cookie) -> bool) -> Option<Self> {
        let mut rest = p.strip_prefix(&[AUTH, VERSION])?;
        let id = take::<32>(&mut rest)?;
        let instance = take(&mut rest)?;
        let attempt = u32::from_be_bytes(take(&mut rest)?);
        let cookie = take(&mut rest)?;
        let proof = take(&mut rest)?;
        let [listed] = take(&mut rest)?;
        let signature = Signature::from_bytes(&take::<64>(&mut rest)?);
        if !known(&id, &cookie) {
            return None;
        }
        let auth = Self { id: PublicKey::from_bytes(&id).ok()?, instance, attempt, cookie, proof, listed: listed == 1 };
        auth.id.verify(&auth.signed(), &signature).ok()?;
        Some(auth)
    }

    pub fn knows(&self, invite: &str) -> bool {
        proof(invite, &self.cookie, self.id.as_bytes()) == self.proof
    }

    /// The number other devices send to. Nobody can guess it, because the instance is random.
    pub fn link(&self) -> u64 {
        let mut h = blake3::Hasher::new_derive_key("fastdesk udp relay v1 link");
        h.update(self.id.as_bytes()).update(&self.instance);
        u64::from_be_bytes(h.finalize().as_bytes()[..8].try_into().expect("8 bytes")).max(1)
    }
}

pub fn accept(attempt: u32, tag: u32) -> Vec<u8> {
    [&[ACCEPT, VERSION][..], &attempt.to_be_bytes(), &tag.to_be_bytes()].concat()
}

/// The attempt and the tag for all further packets.
pub fn parse_accept(p: &[u8]) -> Option<(u32, u32)> {
    let mut rest = p.strip_prefix(&[ACCEPT, VERSION])?;
    Some((u32::from_be_bytes(take(&mut rest)?), u32::from_be_bytes(take(&mut rest)?)))
}

/// Unknown invite code, or nothing left of its allowance.
pub fn refuse(attempt: u32) -> Vec<u8> {
    [&[REFUSE, VERSION][..], &attempt.to_be_bytes()].concat()
}

pub fn parse_refuse(p: &[u8]) -> Option<u32> {
    take(&mut p.strip_prefix(&[REFUSE, VERSION])?).map(u32::from_be_bytes)
}

/// A packet with a tag and further fields.
pub fn tagged(kind: u8, tag: u32, fields: &[&[u8]]) -> Vec<u8> {
    let mut p = vec![kind];
    p.extend_from_slice(&tag.to_be_bytes());
    fields.iter().for_each(|f| p.extend_from_slice(f));
    p
}

/// Kind, tag and the rest of a packet from a registered device.
pub fn split_tag(p: &[u8]) -> Option<(u8, u32, &[u8])> {
    let (kind, mut rest) = p.split_first()?;
    let tag = u32::from_be_bytes(take(&mut rest)?);
    (PACKET..=BYE).contains(kind).then_some((*kind, tag, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registration_holds_only_for_its_cookie_and_key() {
        let key = SecretKey::from_bytes(&[7; 32]);
        let cookie = [3; 16];
        let auth = Auth::new(&key, [1; 16], 5, cookie, Some(" CODE "), true);
        let packet = auth.encode(&key);
        assert_eq!(Auth::parse(&packet, |id, c| id == key.public().as_bytes() && *c == cookie), Some(auth.clone()));
        assert_eq!(Auth::parse(&packet, |_, _| false), None);
        assert!(auth.knows("CODE") && !auth.knows("OTHER"));
        assert!(!Auth::new(&key, [1; 16], 5, cookie, None, true).knows("CODE"));
        // The proof is worth nothing with another cookie.
        assert_ne!(auth.proof, Auth::new(&key, [1; 16], 5, [4; 16], Some("CODE"), true).proof);
        for i in 2..packet.len() {
            let mut forged = packet.clone();
            forged[i] ^= 1;
            assert_eq!(Auth::parse(&forged, |_, _| true), None, "byte {i}");
        }
        assert_eq!(Auth::parse(&auth.encode(&SecretKey::from_bytes(&[8; 32])), |_, _| true), None);
        assert_eq!(auth.link(), Auth::new(&key, [1; 16], 9, [4; 16], None, false).link());
        assert_ne!(auth.link(), Auth::new(&key, [2; 16], 5, cookie, None, true).link());
    }

    #[test]
    fn answers_are_smaller_than_questions() {
        let key = SecretKey::from_bytes(&[7; 32]);
        let hello = hello(&key.public());
        assert_eq!(parse_hello(&hello), Some(*key.public().as_bytes()));
        assert_eq!(parse_hello(&hello[..40]), None);
        assert!(challenge(&[0; 16]).len() < hello.len());
        assert_eq!(parse_challenge(&challenge(&[9; 16])), Some([9; 16]));
        assert!(accept(1, 2).len() < Auth::new(&key, [0; 16], 0, [0; 16], None, false).encode(&key).len());
        assert_eq!(parse_accept(&accept(1, 2)), Some((1, 2)));
        assert_eq!(parse_refuse(&refuse(1)), Some(1));
        assert_eq!(split_tag(&tagged(PING, 6, &[b"ab"])), Some((PING, 6, &b"ab"[..])));
        assert_eq!(split_tag(&hello), None);
    }
}
