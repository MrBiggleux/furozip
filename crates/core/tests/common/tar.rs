//! Minimal TAR writer (GNU flavour) that accepts any path or link target,
//! including `../`, absolute paths and links pointing outside the archive.
//! Long names and link targets use GNU `././@LongLink` records.

pub enum Kind {
    File(Vec<u8>),
    Dir,
    Symlink(String),
    Hardlink(String),
}

pub struct TarEntry {
    pub path: String,
    pub kind: Kind,
}

impl TarEntry {
    pub fn file(path: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        TarEntry {
            path: path.into(),
            kind: Kind::File(data.into()),
        }
    }
    pub fn dir(path: impl Into<String>) -> Self {
        TarEntry {
            path: path.into(),
            kind: Kind::Dir,
        }
    }
    pub fn symlink(path: impl Into<String>, target: impl Into<String>) -> Self {
        TarEntry {
            path: path.into(),
            kind: Kind::Symlink(target.into()),
        }
    }
    pub fn hardlink(path: impl Into<String>, target: impl Into<String>) -> Self {
        TarEntry {
            path: path.into(),
            kind: Kind::Hardlink(target.into()),
        }
    }
}

pub fn write(entries: &[TarEntry]) -> Vec<u8> {
    write_with(entries, &[])
}

/// Each entry after an extended (PAX) header holding `records`.
pub fn write_with(entries: &[TarEntry], records: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for e in entries {
        if !records.is_empty() {
            let data: Vec<u8> = records.iter().flat_map(|(k, v)| record(k, v)).collect();
            out.extend_from_slice(&header(b"PaxHeader/x", 0o644, data.len() as u64, b'x', b""));
            push_padded(&mut out, &data);
        }
        let (flag, mode, data, link): (u8, u32, &[u8], &str) = match &e.kind {
            Kind::File(data) => (b'0', 0o644, data, ""),
            Kind::Dir => (b'5', 0o755, &[], ""),
            Kind::Symlink(t) => (b'2', 0o777, &[], t),
            Kind::Hardlink(t) => (b'1', 0o644, &[], t),
        };
        if e.path.len() > 99 {
            long_record(&mut out, b'L', e.path.as_bytes());
        }
        if link.len() > 99 {
            long_record(&mut out, b'K', link.as_bytes());
        }
        out.extend_from_slice(&header(
            e.path.as_bytes(),
            mode,
            data.len() as u64,
            flag,
            link.as_bytes(),
        ));
        push_padded(&mut out, data);
    }
    out.extend_from_slice(&[0u8; 1024]);
    out
}

/// « length key=value\n », the length counting itself.
fn record(key: &str, value: &[u8]) -> Vec<u8> {
    let rest = [b" ", key.as_bytes(), b"=", value, b"\n"].concat();
    let length = (1..)
        .map(|digits| rest.len() + digits)
        .find(|n| n.to_string().len() + rest.len() == *n)
        .unwrap();
    [length.to_string().into_bytes(), rest].concat()
}

fn long_record(out: &mut Vec<u8>, flag: u8, value: &[u8]) {
    let mut data = value.to_vec();
    data.push(0);
    out.extend_from_slice(&header(b"././@LongLink", 0, data.len() as u64, flag, b""));
    push_padded(out, &data);
}

fn push_padded(out: &mut Vec<u8>, data: &[u8]) {
    out.extend_from_slice(data);
    out.resize(out.len().div_ceil(512) * 512, 0);
}

fn header(name: &[u8], mode: u32, size: u64, flag: u8, link: &[u8]) -> [u8; 512] {
    let mut h = [0u8; 512];
    let copy = |h: &mut [u8; 512], at: usize, len: usize, v: &[u8]| {
        let n = v.len().min(len);
        h[at..at + n].copy_from_slice(&v[..n]);
    };
    copy(&mut h, 0, 100, name);
    copy(&mut h, 100, 8, format!("{mode:07o}\0").as_bytes());
    copy(&mut h, 108, 8, b"0000000\0");
    copy(&mut h, 116, 8, b"0000000\0");
    copy(&mut h, 124, 12, format!("{size:011o}\0").as_bytes());
    copy(
        &mut h,
        136,
        12,
        format!("{:011o}\0", 1_704_067_200u64).as_bytes(),
    ); // 2024-01-01
    h[156] = flag;
    copy(&mut h, 157, 100, link);
    copy(&mut h, 257, 8, b"ustar  \0"); // GNU magic + version
    h[148..156].fill(b' ');
    let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
    copy(&mut h, 148, 8, format!("{sum:06o}\0 ").as_bytes());
    h
}
