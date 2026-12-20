//! Device identity: the login user name of this machine and a per-run radio id.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::proto::{ADV_PREFIX, ADV_SHORT_HEX, sanitize_username};

/// How many characters of the user name go into the advertisement name.
const ADV_NAME_CHARS: usize = 10;

#[derive(Debug, Clone)]
pub struct Identity {
    /// Display name. It comes from this device, not from an account.
    pub username: String,
    /// Random id for this run. The INFO panel shows it as the node id.
    pub id: u64,
}

impl Identity {
    pub fn from_device() -> Self {
        Self {
            username: device_username(),
            id: random_id(),
        }
    }

    /// Eight hex digits that tell two devices with the same user name apart.
    pub fn short_id(&self) -> String {
        format!("{:08x}", (self.id & 0xffff_ffff) as u32)
    }

    /// Name put in the BLE advertisement, e.g. `nw-1a2b3c4d-alice`.
    pub fn adv_name(&self) -> String {
        format!(
            "{ADV_PREFIX}{}-{}",
            self.short_id(),
            adv_username(&self.username)
        )
    }
}

/// The operating system login name. No account, no sign-up.
pub fn device_username() -> String {
    for key in ["USER", "USERNAME", "LOGNAME"] {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim();
            if !value.is_empty() {
                return sanitize_username(value);
            }
        }
    }
    "user".to_string()
}

fn random_id() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    hasher.write_u128(nanos);
    hasher.write_u32(std::process::id());
    let id = hasher.finish();
    if id == 0 { 1 } else { id }
}

/// Short, plain ASCII name for the small advertisement. Everything else
/// becomes `_`, so the packet stays small and safe to show.
fn adv_username(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .take(ADV_NAME_CHARS)
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '_' || c == '-');
    if trimmed.is_empty() {
        "user".to_string()
    } else {
        trimmed.to_string()
    }
}

/// What one Nullwave advertisement says: the short id and the display name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announce {
    pub short: String,
    pub name: String,
}

/// Read a Nullwave advertisement name, e.g. `nw-1a2b3c4d-alice`.
///
/// Returns `None` for other devices. A name with no readable user name (for
/// example when a stack hides the second half) still counts as Nullwave.
pub fn parse_adv_name(name: &str) -> Option<Announce> {
    let rest = name.strip_prefix(ADV_PREFIX)?;
    let (short, tail) = match rest.split_once('-') {
        Some((short, tail)) => (short, Some(tail)),
        None => (rest, None),
    };
    if short.len() != ADV_SHORT_HEX || !short.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let display = tail
        .map(sanitize_username)
        .filter(|name| !name.is_empty() && name != "user");
    Some(Announce {
        short: short.to_ascii_lowercase(),
        name: display.unwrap_or_else(|| "Nullwave device".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adv_name_round_trip() {
        let name = format!("{ADV_PREFIX}1a2b3c4d-alice");
        assert_eq!(
            parse_adv_name(&name),
            Some(Announce {
                short: "1a2b3c4d".into(),
                name: "alice".into()
            })
        );
        assert_eq!(
            parse_adv_name("nw-1A2B3C4D"),
            Some(Announce {
                short: "1a2b3c4d".into(),
                name: "Nullwave device".into()
            })
        );
        assert_eq!(parse_adv_name("OtherDevice"), None);
        assert_eq!(parse_adv_name("nw-xyz-alice"), None);
        assert_eq!(
            parse_adv_name("nw-1a2b3c4d-"),
            Some(Announce {
                short: "1a2b3c4d".into(),
                name: "Nullwave device".into()
            })
        );
    }

    #[test]
    fn identity_makes_a_short_plain_advertisement() {
        let identity = Identity {
            username: "al ice ☃".into(),
            id: 0x0123_4567_89ab_cdef,
        };
        assert_eq!(identity.short_id(), "89abcdef");
        let name = identity.adv_name();
        assert_eq!(name, "nw-89abcdef-al_ice");
        assert!(name.len() <= 22, "advertisement name stays small: {name}");
        let parsed = parse_adv_name(&name).unwrap();
        assert_eq!(parsed.short, "89abcdef");
        assert_eq!(parsed.name, "al_ice");
        assert_eq!(adv_username("☃☃☃"), "user");
    }

    #[test]
    fn username_is_sanitized() {
        assert_eq!(sanitize_username("  alice\n"), "alice");
        assert_eq!(sanitize_username(""), "user");
        assert_eq!(
            sanitize_username("a-very-long-device-login-name-1234567890")
                .chars()
                .count(),
            24
        );
    }
}
