//! Parser for `7zz l -slt`.
//!
//! ```text
//! (banner, "Listing archive: …")
//! --
//! Path = x.7z            <- archive block
//! Type = 7z
//! ----------
//! Path = dir/file.txt    <- one block per entry, blank-line separated
//! Size = 5
//! Packed Size =          <- empty values have no trailing space
//! ```
//!
//! Values are kept as bytes where they are names (paths and link targets may
//! not be UTF-8, see `names`). The parser is a single pass over the output and
//! allocates only what the tree keeps.

/// What the archive block tells us.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ArchiveInfo {
    /// `Type`: 7z, zip, tar, gzip, Rar5, Iso…
    pub format: String,
    /// 7zz read it, but something in the headers is not right. It still
    /// answers « OK » (exit 0), and may refuse to change the archive.
    pub warned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
}

/// Cipher of one entry, from its `Method` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cipher {
    #[default]
    None,
    ZipCrypto,
    Aes,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawEntry {
    /// `Path` as listed. `None` for single-stream formats (bzip2, xz) that store no name.
    pub path: Option<Vec<u8>>,
    pub kind: EntryKind,
    pub size: Option<u64>,
    pub packed: Option<u64>,
    /// Wall-clock time as printed by 7zz, in seconds since 1970-01-01 read as UTC.
    pub modified: Option<i64>,
    pub encrypted: bool,
    pub cipher: Cipher,
    /// Symlink target, when the format lists it (TAR). ZIP and 7z keep it in the data.
    pub link: Option<Vec<u8>>,
    /// Hard link target, root-relative (TAR).
    pub hardlink: Option<Vec<u8>>,
    /// `Method` as listed ("Deflate", "LZMA2:24", "AES-256 Deflate"…), for display.
    pub method: Option<String>,
    pub crc: Option<u32>,
    /// Unix permission bits (`0o7777` at most), from `Mode` or `Attributes`.
    pub mode: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub info: ArchiveInfo,
    pub entries: Vec<RawEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unexpected 7zz listing output")]
pub struct ParseError;

#[derive(Default)]
struct Fields {
    path: Option<Vec<u8>>,
    folder: Option<bool>,
    size: Option<u64>,
    packed: Option<u64>,
    modified: Option<i64>,
    attributes: Option<Vec<u8>>,
    mode: Option<Vec<u8>>,
    encrypted: bool,
    cipher: Cipher,
    method: Option<Vec<u8>>,
    crc: Option<u32>,
    link: Option<Vec<u8>>,
    hardlink: Option<Vec<u8>>,
    any: bool,
    /// Last key seen, for values that run over several lines (a name with '\n').
    last: Option<Key>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Path,
    Link,
    Hardlink,
    Other,
}

pub fn parse(output: &[u8]) -> Result<Listing, ParseError> {
    enum State {
        Preamble,
        Archive,
        Entries,
    }
    let mut state = State::Preamble;
    let mut info = ArchiveInfo::default();
    let mut entries = Vec::new();
    let mut current = Fields::default();

    for line in output.split(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        match state {
            State::Preamble => {
                if line == b"--" {
                    state = State::Archive;
                }
            }
            State::Archive => {
                if line == b"----------" {
                    state = State::Entries;
                } else if let Some((b"Type", value)) = split(line) {
                    info.format = String::from_utf8_lossy(value).into_owned();
                } else if line == b"WARNINGS:" {
                    info.warned = true;
                }
            }
            State::Entries => {
                if line.is_empty() {
                    if current.any {
                        entries.push(finish(std::mem::take(&mut current)));
                    }
                } else if let Some((key, value)) = split(line) {
                    current.set(key, value);
                } else {
                    current.continue_value(line);
                }
            }
        }
    }
    if current.any {
        entries.push(finish(current));
    }
    match state {
        State::Preamble => Err(ParseError),
        _ => Ok(Listing { info, entries }),
    }
}

/// `Key = value` or `Key =` (empty value, no trailing space).
fn split(line: &[u8]) -> Option<(&[u8], &[u8])> {
    if let Some(at) = find(line, b" = ") {
        return Some((&line[..at], &line[at + 3..]));
    }
    line.strip_suffix(b" =").map(|key| (key, &b""[..]))
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

impl Fields {
    fn set(&mut self, key: &[u8], value: &[u8]) {
        self.any = true;
        let non_empty = || (!value.is_empty()).then(|| value.to_vec());
        self.last = Some(Key::Other);
        match key {
            b"Path" => {
                self.path = Some(value.to_vec());
                self.last = Some(Key::Path);
            }
            b"Folder" => self.folder = Some(value == b"+"),
            b"Size" => self.size = number(value),
            b"Packed Size" => self.packed = number(value),
            b"Modified" => self.modified = timestamp(value),
            b"Attributes" => self.attributes = non_empty(),
            b"Mode" => self.mode = non_empty(),
            b"Encrypted" => self.encrypted = value == b"+",
            b"Method" => {
                self.cipher = cipher(value);
                self.method = non_empty();
            }
            b"CRC" => {
                self.crc = std::str::from_utf8(value)
                    .ok()
                    .and_then(|v| u32::from_str_radix(v, 16).ok());
            }
            b"Symbolic Link" => {
                self.link = non_empty();
                self.last = Some(Key::Link);
            }
            b"Hard Link" => {
                self.hardlink = non_empty();
                self.last = Some(Key::Hardlink);
            }
            _ => {}
        }
    }

    /// A line without `=` inside an entry: the previous value contained a line break.
    fn continue_value(&mut self, line: &[u8]) {
        let target = match self.last {
            Some(Key::Path) => self.path.as_mut(),
            Some(Key::Link) => self.link.as_mut(),
            Some(Key::Hardlink) => self.hardlink.as_mut(),
            _ => None,
        };
        if let Some(value) = target {
            value.push(b'\n');
            value.extend_from_slice(line);
        }
    }
}

fn finish(f: Fields) -> RawEntry {
    let token = unix_token(f.mode.as_deref()).or_else(|| unix_token(f.attributes.as_deref()));
    let unix = token.map(|t| t[0]);
    let windows_dir = f
        .attributes
        .as_deref()
        .and_then(|a| a.split(|b| *b == b' ').next())
        .is_some_and(|first| {
            !first.is_empty() && first.iter().all(u8::is_ascii_uppercase) && first.contains(&b'D')
        });
    let kind = if f.folder == Some(true) || windows_dir || unix == Some(b'd') {
        EntryKind::Dir
    } else if unix == Some(b'l') || f.link.is_some() {
        EntryKind::Symlink
    } else {
        EntryKind::File
    };
    RawEntry {
        path: f.path,
        kind,
        size: f.size,
        packed: f.packed,
        modified: f.modified,
        encrypted: f.encrypted,
        cipher: f.cipher,
        link: f.link,
        hardlink: f.hardlink,
        method: f.method.map(|m| String::from_utf8_lossy(&m).into_owned()),
        crc: f.crc,
        mode: token.map(permissions),
    }
}

/// The `drwxr-xr-x`-style token inside `Mode` or `Attributes`.
fn unix_token(field: Option<&[u8]>) -> Option<&[u8]> {
    field?
        .split(|b| *b == b' ')
        .find(|token| token.len() == 10 && token[1..].iter().all(|b| b"rwxsStT-".contains(b)))
}

/// `-rwsr-xr-T` → `0o5755`.
fn permissions(token: &[u8]) -> u16 {
    let mut mode = 0u16;
    for (i, c) in token[1..].iter().enumerate() {
        let bit = 1 << (8 - i);
        match c {
            b'r' | b'w' | b'x' => mode |= bit,
            b's' | b't' => mode |= bit | special(i),
            b'S' | b'T' => mode |= special(i),
            _ => {}
        }
    }
    mode
}

/// setuid, setgid or sticky, by the position of the execute letter it replaces.
fn special(position: usize) -> u16 {
    match position {
        2 => 0o4000,
        5 => 0o2000,
        _ => 0o1000,
    }
}

fn number(value: &[u8]) -> Option<u64> {
    std::str::from_utf8(value).ok()?.parse().ok()
}

fn cipher(method: &[u8]) -> Cipher {
    let has = |needle: &[u8]| find(method, needle).is_some();
    if has(b"ZipCrypto") {
        Cipher::ZipCrypto
    } else if has(b"AES") {
        // "AES-256 Deflate" (zip) and "7zAES" (7z)
        Cipher::Aes
    } else {
        Cipher::None
    }
}

/// `YYYY-MM-DD HH:MM:SS[.fraction]` -> seconds, the wall-clock time read as UTC.
fn timestamp(value: &[u8]) -> Option<i64> {
    let text = std::str::from_utf8(value).ok()?;
    let (date, time) = text.split_once(' ')?;
    let mut d = date.split('-').map(str::parse::<i64>);
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let time = time.split('.').next()?;
    let mut t = time.split(':').map(str::parse::<i64>);
    let (h, min, s) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    Some(days_from_civil(y, m, day) * 86_400 + h * 3600 + min * 60 + s)
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEVEN_Z: &str = "\n7-Zip (z) 26.06 (x64)\n\nListing archive: x.7z\n\n--\nPath = x.7z\nType = 7z\nPhysical Size = 236\n\n----------\nPath = src\nSize = 0\nPacked Size = 0\nModified = 2026-12-17 14:48:15.8997624\nAttributes = D drwxr-xr-x\nCRC = \nEncrypted = -\nMethod = \nBlock = \n\nPath = src/a.txt\nSize = 2\nPacked Size = 12\nModified = 2026-12-17 14:48:15\nAttributes = A -rw-r--r--\nEncrypted = +\nMethod = LZMA2:12 7zAES:19\n\n";

    #[test]
    fn parses_a_7z_listing() {
        let listing = parse(SEVEN_Z.as_bytes()).unwrap();
        assert_eq!(listing.info.format, "7z");
        assert_eq!(listing.entries.len(), 2);
        let dir = &listing.entries[0];
        assert_eq!(dir.path.as_deref(), Some(&b"src"[..]));
        assert_eq!(dir.kind, EntryKind::Dir);
        let file = &listing.entries[1];
        assert_eq!(
            (file.kind, file.size, file.packed),
            (EntryKind::File, Some(2), Some(12))
        );
        assert!(file.encrypted);
        assert_eq!(file.cipher, Cipher::Aes);
        assert_eq!(file.modified, dir.modified);
        assert_eq!(file.method.as_deref(), Some("LZMA2:12 7zAES:19"));
        assert_eq!(file.mode, Some(0o644));
        assert_eq!(
            (dir.method.as_deref(), dir.crc, dir.mode),
            (None, None, Some(0o755))
        );
    }

    #[test]
    fn details_for_the_inspector() {
        let out = b"--\nType = zip\n----------\nPath = a\nCRC = 1A2b3C4D\nMethod = Deflate\nAttributes = A -rwsr-x--T\n\n";
        let e = &parse(out).unwrap().entries[0];
        assert_eq!(e.crc, Some(0x1A2B_3C4D));
        assert_eq!(e.method.as_deref(), Some("Deflate"));
        assert_eq!(e.mode, Some(0o5750));
        assert_eq!(permissions(b"drwxr-sr-x"), 0o2755);
        assert_eq!(permissions(b"-rw-r--r--"), 0o644);
    }

    #[test]
    fn timestamps() {
        assert_eq!(timestamp(b"1970-01-01 00:00:00"), Some(0));
        assert_eq!(timestamp(b"2024-01-01 00:00:00.123"), Some(1_704_067_200));
        assert_eq!(timestamp(b""), None);
        assert_eq!(timestamp(b"garbage"), None);
    }

    #[test]
    fn kinds_from_every_format_flavour() {
        let entry = |fields: &str| {
            parse(format!("--\nType = x\n----------\n{fields}\n").as_bytes())
                .unwrap()
                .entries[0]
                .clone()
        };
        assert_eq!(entry("Path = a\nFolder = +").kind, EntryKind::Dir); // zip, tar
        assert_eq!(entry("Path = a\nMode = drwxr-xr-x").kind, EntryKind::Dir); // tar
        assert_eq!(
            entry("Path = a\nAttributes =  lrwxrwxrwx").kind,
            EntryKind::Symlink
        ); // zip
        assert_eq!(
            entry("Path = a\nAttributes = A lrwxrwxrwx").kind,
            EntryKind::Symlink
        ); // 7z
        assert_eq!(
            entry("Path = a\nSymbolic Link = ../b").kind,
            EntryKind::Symlink
        ); // tar
        assert_eq!(
            entry("Path = a\nSymbolic Link = \nMode = -rw-r--r--").kind,
            EntryKind::File
        );
        assert_eq!(
            entry("Path = a\nAttributes = A -rw-r--r--").kind,
            EntryKind::File
        );
    }

    #[test]
    fn ciphers() {
        let c = |m: &str| cipher(m.as_bytes());
        assert_eq!(c("ZipCrypto Deflate"), Cipher::ZipCrypto);
        assert_eq!(c("AES-256 Deflate"), Cipher::Aes);
        assert_eq!(c("LZMA2:12 7zAES:19"), Cipher::Aes);
        assert_eq!(c("Deflate"), Cipher::None);
    }

    #[test]
    fn names_with_line_breaks_and_equals_signs() {
        let out = b"--\nType = tar\n----------\nPath = a = b\nline2\nSize = 1\n\n";
        let listing = parse(out).unwrap();
        assert_eq!(
            listing.entries[0].path.as_deref(),
            Some(&b"a = b\nline2"[..])
        );
        assert_eq!(listing.entries[0].size, Some(1));
    }

    #[test]
    fn nameless_stream_and_empty_archive() {
        let out = b"--\nPath = x.tar.bz2\nType = bzip2\n\n----------\nSize = \nPacked Size = \n";
        let listing = parse(out).unwrap();
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(listing.entries[0].path, None);
        assert_eq!(listing.entries[0].size, None);
        assert!(
            parse(b"--\nType = zip\n\n----------\n")
                .unwrap()
                .entries
                .is_empty()
        );
        assert_eq!(parse(b"ERROR: nope\n"), Err(ParseError));
    }
}
