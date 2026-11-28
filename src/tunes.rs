//! ECU tunes saved by name: each player's, kept by the server (with their account, in its
//! database; a guest's for the session). The game asks to save or delete one
//! (`ToServer::Tune`) and is told them all (`ToClient::Tunes`).

use crate::net::wire::{Blob, Reader, Wire};

/// Longest tune name.
const NAME_LENGTH: usize = 40;
/// The most tunes a player keeps, and the longest a tune's text may be (bytes).
pub const MOST_TUNES: usize = 50;
pub const LONGEST_TUNE: usize = 64 * 1024;

/// A tune name: letters, digits, spaces, `-` and `_`, trimmed. None if nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let name: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .take(NAME_LENGTH)
        .collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// A tune's text on the wire: up to `LONGEST_TUNE` bytes.
struct Text(String);

impl Wire for Text {
    fn put(&self, out: &mut Vec<u8>) {
        let mut end = self.0.len().min(LONGEST_TUNE);
        while !self.0.is_char_boundary(end) {
            end -= 1;
        }
        Blob(self.0.as_bytes()[..end].to_vec()).put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let Blob(bytes) = r.get()?;
        (bytes.len() <= LONGEST_TUNE).then_some(())?;
        String::from_utf8(bytes).ok().map(Self)
    }
}

/// A saved tune: its name and an ECU's tune as text (`Ecu::to_text`).
#[derive(Clone, Debug, PartialEq)]
pub struct Tune {
    pub name: String,
    pub text: String,
}

impl Wire for Tune {
    fn put(&self, out: &mut Vec<u8>) {
        self.name.put(out);
        Text(self.text.clone()).put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Self {
            name: r.get()?,
            text: r.get::<Text>()?.0,
        })
    }
}

/// What a player asks of their tunes.
#[derive(Clone, Debug, PartialEq)]
pub enum TuneAct {
    /// Saved (over one of that name).
    Save(Tune),
    Delete {
        name: String,
    },
}

impl Wire for TuneAct {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            TuneAct::Save(tune) => {
                0u8.put(out);
                tune.put(out);
            }
            TuneAct::Delete { name } => {
                1u8.put(out);
                name.put(out);
            }
        }
    }

    fn get(r: &mut Reader) -> Option<Self> {
        Some(match r.get::<u8>()? {
            0 => TuneAct::Save(r.get()?),
            1 => TuneAct::Delete { name: r.get()? },
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_clean() {
        assert_eq!(clean_name("  track day ").as_deref(), Some("track day"));
        assert_eq!(clean_name("../etc/passwd").as_deref(), Some("etcpasswd"));
        assert_eq!(clean_name(" /// "), None);
        assert_eq!(
            clean_name(&"x".repeat(100)).map(|n| n.len()),
            Some(NAME_LENGTH)
        );
    }

    #[test]
    fn acts_read_back() {
        use crate::net::wire::{decode, encode};
        for act in [
            TuneAct::Save(Tune {
                name: "Track".into(),
                text: "# car-sim ECU tune\n".repeat(1000),
            }),
            TuneAct::Delete {
                name: "Track".into(),
            },
        ] {
            assert_eq!(decode::<TuneAct>(&encode(&act)), Some(act));
        }
    }
}
