//! Minimal ZIP writer (stored entries only) that writes names as raw bytes,
//! so tests can produce legacy code-page names, missing UTF-8 flags,
//! `../` paths, absolute paths and Unix symlinks.

pub struct ZipEntry {
    pub name: Vec<u8>,
    pub data: Vec<u8>,
    /// General purpose bit 11: "file name is UTF-8".
    pub utf8_flag: bool,
    /// Unix mode stored in the external attributes (`0o120777` = symlink).
    pub unix_mode: Option<u32>,
}

impl ZipEntry {
    pub fn file(name: impl Into<Vec<u8>>, data: impl Into<Vec<u8>>) -> Self {
        ZipEntry {
            name: name.into(),
            data: data.into(),
            utf8_flag: false,
            unix_mode: None,
        }
    }
    pub fn utf8(mut self) -> Self {
        self.utf8_flag = true;
        self
    }
    /// A Unix symlink: the target is the entry's data.
    pub fn symlink(name: impl Into<Vec<u8>>, target: impl Into<Vec<u8>>) -> Self {
        ZipEntry {
            name: name.into(),
            data: target.into(),
            utf8_flag: false,
            unix_mode: Some(0o120777),
        }
    }
}

pub fn write(entries: &[ZipEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for e in entries {
        let offset = out.len() as u32;
        let crc = crc32fast::hash(&e.data);
        let flags: u16 = if e.utf8_flag { 0x0800 } else { 0 };
        let size = e.data.len() as u32;
        let name_len = e.name.len() as u16;
        // DOS time 00:00, date 2024-01-01
        let (time, date) = (0u16, ((2024 - 1980) << 9 | 1 << 5 | 1) as u16);

        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        for v in [20u16, flags, 0, time, date] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [crc, size, size] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&e.name);
        out.extend_from_slice(&e.data);

        let (made_by, external) = match e.unix_mode {
            Some(mode) => ((3u16 << 8) | 20, mode << 16), // host 3 = Unix
            None => (20u16, 0u32),
        };
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        for v in [made_by, 20, flags, 0, time, date] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        for v in [crc, size, size] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        for v in [name_len, 0, 0, 0, 0] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        central.extend_from_slice(&external.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(&e.name);
    }
    let central_offset = out.len() as u32;
    let central_len = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    let count = entries.len() as u16;
    for v in [0u16, 0, count, count] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&central_len.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}
