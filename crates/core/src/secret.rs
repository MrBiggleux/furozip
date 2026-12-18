//! Passwords live here, and only here, until the archive is closed.
//!
//! - kept in a `SecretString` (zeroed on drop, redacted in `Debug`);
//! - handed to 7zz as one stdin line from a `Zeroizing` buffer, never in argv;
//! - never serialised back out.

use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use zeroize::Zeroizing;

use crate::error::{AppError, Result};

#[derive(Deserialize)]
#[serde(transparent)]
pub struct Password(SecretString);

impl Password {
    /// Takes ownership of the string: no copy is left behind.
    pub fn new(password: String) -> Result<Self> {
        let password = Password(SecretString::from(password));
        password.validate()?;
        Ok(password)
    }

    /// 7zz reads one line: a line break would cut the password short.
    pub fn validate(&self) -> Result<()> {
        let text = self.0.expose_secret();
        if text.is_empty() || text.contains(['\n', '\r', '\0']) {
            return Err(AppError::InvalidPassword);
        }
        Ok(())
    }

    /// ZIP through 7zz on Unix accepts printable ASCII only (docs/engine.md, row 11).
    pub fn usable_for_zip(&self) -> bool {
        self.0
            .expose_secret()
            .bytes()
            .all(|b| (0x20..0x7f).contains(&b))
    }

    /// The exact bytes written to 7zz's stdin, wiped when dropped.
    pub(crate) fn stdin_line(&self) -> Zeroizing<Vec<u8>> {
        let text = self.0.expose_secret();
        let mut line = Zeroizing::new(Vec::with_capacity(text.len() + 1));
        line.extend_from_slice(text.as_bytes());
        line.push(b'\n');
        line
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password([redacted])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_what_7zz_cannot_read() {
        for bad in ["", "two\nlines", "cr\r", "nul\0"] {
            assert_eq!(
                Password::new(bad.into()).unwrap_err(),
                AppError::InvalidPassword,
                "{bad:?}"
            );
        }
    }

    #[test]
    fn zip_needs_ascii() {
        assert!(
            Password::new("correct horse".into())
                .unwrap()
                .usable_for_zip()
        );
        assert!(!Password::new("café".into()).unwrap().usable_for_zip());
    }

    #[test]
    fn never_shows_up_in_debug() {
        let p = Password::new("hunter2".into()).unwrap();
        assert!(!format!("{p:?}").contains("hunter2"));
    }

    #[test]
    fn deserialises_from_ipc_json() {
        let p: Password = serde_json::from_str(r#""s3cret""#).unwrap();
        assert_eq!(&*p.stdin_line(), b"s3cret\n");
    }
}
