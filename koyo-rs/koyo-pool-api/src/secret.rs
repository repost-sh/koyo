//! A code (`docs/remote.md` 4, Joining, and 10.1): the showing gateway's address and a one-time
//! secret, eight decimal digits; drawn for a phone to scan and written for a person to read.

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// The port a gateway listens on unless told another, which a code leaves out.
pub const DEFAULT_PORT: u16 = 6278;

/// Eight decimal digits, as a number below 10⁸.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(u32);

/// One more than the greatest secret.
const BOUND: u32 = 100_000_000;
/// The greatest multiple of [`BOUND`] a `u32` holds: random numbers from it up are drawn
/// again, so every secret is as likely as every other.
const FAIR: u32 = (u32::MAX / BOUND) * BOUND;

impl Secret {
    /// A secret from the system's secure random source.
    pub fn new() -> io::Result<Secret> {
        loop {
            let draw = u32::from_le_bytes(crate::device::random()?);
            if draw < FAIR {
                return Ok(Secret(draw % BOUND));
            }
        }
    }
}

impl Secret {
    /// Its eight digits, as ASCII, as a join's SPAKE2 takes it for its password: `48219937`.
    pub fn digits(self) -> String {
        format!("{:08}", self.0)
    }
}

/// "4821 9937".
impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04} {:04}", self.0 / 10_000, self.0 % 10_000)
    }
}

/// Never the digits, so a log line can't leak one.
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl FromStr for Secret {
    type Err = String;

    /// Eight digits as a person types them, spaces anywhere.
    fn from_str(typed: &str) -> Result<Secret, String> {
        let digits: String = typed.chars().filter(|c| !c.is_whitespace()).collect();
        if digits.len() != 8 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("a code's secret is eight digits".to_owned());
        }
        digits
            .parse()
            .map(Secret)
            .map_err(|error| error.to_string())
    }
}

/// A code as a device presents it: the address of the gateway that showed it, and its secret.
///
/// `{:#}` writes what a QR code carries, `KOYO:100.101.102.103:6278/48219937`: uppercase, so
/// that the whole of it is in QR's alphanumeric set, and an IPv6 address in brackets,
/// `KOYO:[FD7A:115C:A1E0::7B01:6F2C]:6278/48219937`. `{}` writes what a person reads,
/// "100.101.102.103 · 4821 9937", the port shown only when it isn't [`DEFAULT_PORT`]:
/// "100.101.102.103:7000 · 4821 9937", "`[fd7a:115c:a1e0::7b01:6f2c]:7000` · 4821 9937".
/// Parsing takes exactly what either writes; [`JoinCode::typed`], what a person types of either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JoinCode {
    pub address: SocketAddr,
    pub secret: Secret,
}

/// What a QR code's text starts with.
const SCANNED: &str = "KOYO:";
/// Between the address and the secret, written.
const BETWEEN: &str = " · ";

impl fmt::Display for JoinCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            let address = self.address.to_string().to_ascii_uppercase();
            write!(f, "{SCANNED}{address}/{:08}", self.secret.0)
        } else if self.address.port() == DEFAULT_PORT {
            write!(f, "{}{BETWEEN}{}", self.address.ip(), self.secret)
        } else {
            write!(f, "{}{BETWEEN}{}", self.address, self.secret)
        }
    }
}

impl FromStr for JoinCode {
    type Err = String;

    fn from_str(text: &str) -> Result<JoinCode, String> {
        let code = match text.strip_prefix(SCANNED) {
            Some(scanned) => scanned_code(scanned).filter(|code| format!("{code:#}") == text),
            None => written_code(text).filter(|code| code.to_string() == text),
        };
        code.ok_or_else(misread)
    }
}

impl JoinCode {
    /// The code `typed` gives, as a person types what a device shows of one: the address, its
    /// port shown or not, then the secret's eight digits, the dot between the two typed or
    /// not and spaces anywhere between and in them, "100.101.102.103 · 4821 9937" as
    /// "100.101.102.103 48219937"; or the code whole, as a QR code carries it.
    pub fn typed(typed: &str) -> Result<JoinCode, String> {
        let words: Vec<&str> = typed
            .split(|c: char| c.is_whitespace() || BETWEEN.contains(c))
            .filter(|word| !word.is_empty())
            .collect();
        let code = match words.as_slice() {
            [whole] => return whole.parse(),
            [address, secret @ ..] => socket_address(address).zip(secret.concat().parse().ok()),
            [] => None,
        };
        code.map(|(address, secret)| JoinCode { address, secret })
            .ok_or_else(misread)
    }

    /// The code the spec shows, to say what one looks like.
    fn placeholder() -> JoinCode {
        JoinCode {
            address: SocketAddr::from(([100, 101, 102, 103], DEFAULT_PORT)),
            secret: Secret(48_219_937),
        }
    }
}

/// What a code reads as, said of a text that doesn't read as one.
fn misread() -> String {
    let example = JoinCode::placeholder();
    format!("a code reads as {example}, or scanned, {example:#}")
}

/// `100.101.102.103:6278/48219937`, what follows `KOYO:`.
fn scanned_code(text: &str) -> Option<JoinCode> {
    let (address, digits) = text.rsplit_once('/')?;
    Some(JoinCode {
        address: address.to_ascii_lowercase().parse().ok()?,
        secret: digits.parse().ok()?,
    })
}

/// `100.101.102.103 · 4821 9937`, or with the port when it isn't the default.
fn written_code(text: &str) -> Option<JoinCode> {
    let (address, secret) = text.split_once(BETWEEN)?;
    Some(JoinCode {
        address: socket_address(address)?,
        secret: secret.parse().ok()?,
    })
}

/// `100.101.102.103:7000`, or `100.101.102.103` at [`DEFAULT_PORT`].
fn socket_address(text: &str) -> Option<SocketAddr> {
    (text.parse().ok()).or_else(|| Some(SocketAddr::new(text.parse().ok()?, DEFAULT_PORT)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_reads_back_as_typed_and_never_shows_in_debug() {
        let secret: Secret = "0482 1993".parse().unwrap();
        assert_eq!(secret.to_string(), "0482 1993");
        assert_eq!("04821993".parse::<Secret>(), Ok(secret));
        assert_eq!(format!("{secret:?}"), "Secret(..)");
        assert!("4821 993".parse::<Secret>().is_err());
        assert!("4821 99a7".parse::<Secret>().is_err());
        let drawn = Secret::new().unwrap();
        assert_eq!(drawn.to_string().parse::<Secret>(), Ok(drawn));
    }

    /// QR's alphanumeric set: what a code in alphanumeric mode may hold.
    const ALPHANUMERIC: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

    fn code(address: &str) -> JoinCode {
        JoinCode {
            address: address.parse().unwrap(),
            secret: "4821 9937".parse().unwrap(),
        }
    }

    #[test]
    fn a_code_is_scanned_and_written_in_both_forms_and_reads_back() {
        let forms = [
            (
                "100.101.102.103:6278",
                "KOYO:100.101.102.103:6278/48219937",
                "100.101.102.103 · 4821 9937",
            ),
            (
                "100.101.102.103:7000",
                "KOYO:100.101.102.103:7000/48219937",
                "100.101.102.103:7000 · 4821 9937",
            ),
            (
                "[fd7a:115c:a1e0::7b01:6f2c]:6278",
                "KOYO:[FD7A:115C:A1E0::7B01:6F2C]:6278/48219937",
                "fd7a:115c:a1e0::7b01:6f2c · 4821 9937",
            ),
            (
                "[fd7a:115c:a1e0::7b01:6f2c]:7000",
                "KOYO:[FD7A:115C:A1E0::7B01:6F2C]:7000/48219937",
                "[fd7a:115c:a1e0::7b01:6f2c]:7000 · 4821 9937",
            ),
        ];
        for (address, scanned, written) in forms {
            let code = code(address);
            assert_eq!(format!("{code:#}"), scanned);
            assert_eq!(code.to_string(), written);
            assert_eq!(scanned.parse::<JoinCode>(), Ok(code));
            assert_eq!(written.parse::<JoinCode>(), Ok(code));
        }
        let drawn = JoinCode {
            address: "100.64.0.9:6278".parse().unwrap(),
            secret: Secret::new().unwrap(),
        };
        assert_eq!(format!("{drawn:#}").parse::<JoinCode>(), Ok(drawn));
        assert_eq!(drawn.to_string().parse::<JoinCode>(), Ok(drawn));
        assert_eq!(format!("{drawn:?}").matches("Secret(..)").count(), 1);
    }

    #[test]
    fn what_a_qr_code_carries_is_in_its_alphanumeric_set_but_an_ipv6_addresss_brackets() {
        let ipv4 = format!("{:#}", code("100.101.102.103:6278"));
        assert!(ipv4.chars().all(|c| ALPHANUMERIC.contains(c)), "{ipv4}");
        let ipv6 = format!("{:#}", code("[fd7a:115c:a1e0::7b01:6f2c]:6278"));
        let outside: String = ipv6
            .chars()
            .filter(|c| !ALPHANUMERIC.contains(*c))
            .collect();
        assert_eq!(outside, "[]");
    }

    #[test]
    fn a_code_is_typed_as_a_device_shows_it_its_dot_and_spaces_or_not() {
        let default = code("100.101.102.103:6278");
        let other_port = code("100.101.102.103:7000");
        let ipv6 = code("[fd7a:115c:a1e0::7b01:6f2c]:6278");
        let ipv6_port = code("[fd7a:115c:a1e0::7b01:6f2c]:7000");
        for (typed, code) in [
            ("100.101.102.103 · 4821 9937", default),
            ("100.101.102.103 4821 9937", default),
            ("100.101.102.103 48219937", default),
            ("100.101.102.103·48219937", default),
            (" 100.101.102.103  ·  48 21 99 37 ", default),
            ("100.101.102.103:6278 4821 9937", default),
            ("100.101.102.103:7000 · 4821 9937", other_port),
            ("100.101.102.103:7000 48219937", other_port),
            ("fd7a:115c:a1e0::7b01:6f2c · 4821 9937", ipv6),
            ("FD7A:115C:A1E0::7B01:6F2C 4821 9937", ipv6),
            ("[fd7a:115c:a1e0::7b01:6f2c]:7000 · 4821 9937", ipv6_port),
            ("KOYO:100.101.102.103:6278/48219937", default),
            (" KOYO:[FD7A:115C:A1E0::7B01:6F2C]:6278/48219937\n", ipv6),
        ] {
            assert_eq!(JoinCode::typed(typed), Ok(code), "{typed:?}");
        }
    }

    #[test]
    fn what_isnt_an_address_then_eight_digits_isnt_typed_as_a_code() {
        let misread = "".parse::<JoinCode>().unwrap_err();
        for typed in [
            "",
            "   ",
            "100.101.102.103",
            "100.101.102.103 · ",
            "100.101.102.103 4821 993",
            "100.101.102.103 4821 99370",
            "100.101.102.103 4821 99a7",
            "100.101.102.103 - 4821 9937",
            "100.101.102 4821 9937",
            "koyo-studio · 4821 9937",
            "4821 9937 100.101.102.103",
            "4821 9937",
            "koyo:100.101.102.103:6278/48219937",
            "KOYO:100.101.102.103:6278/4821 9937",
        ] {
            assert_eq!(JoinCode::typed(typed), Err(misread.clone()), "{typed:?}");
        }
    }

    #[test]
    fn a_code_reads_only_as_it_is_written() {
        for refused in [
            "koyo:100.101.102.103:6278/48219937",
            "KOYO:100.101.102.103/48219937",
            "KOYO:100.101.102.103:6278/4821 9937",
            "KOYO:100.101.102.103:6278/4821993",
            "KOYO:100.101.102.103:6278/482199370",
            "KOYO:[fd7a:115c:a1e0::7b01:6f2c]:6278/48219937",
            "KOYO:[FD7A:115C:A1E0:0:0:0:7B01:6F2C]:6278/48219937",
            "KOYO:FD7A:115C:A1E0::7B01:6F2C:6278/48219937",
            " KOYO:100.101.102.103:6278/48219937",
            "100.101.102.103:6278 · 4821 9937",
            "[fd7a:115c:a1e0::7b01:6f2c]:6278 · 4821 9937",
            "FD7A:115C:A1E0::7B01:6F2C · 4821 9937",
            "fd7a:115c:a1e0:0:0:0:7b01:6f2c · 4821 9937",
            "100.101.102.103 · 48219937",
            "100.101.102.103 - 4821 9937",
            "100.101.102.103 ·  4821 9937",
            "100.101.102.103 · 4821 9937 ",
            "100.101.102.103",
            "",
        ] {
            assert!(
                refused.parse::<JoinCode>().is_err(),
                "{refused:?} was taken"
            );
        }
    }
}
