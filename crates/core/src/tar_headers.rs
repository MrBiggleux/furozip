//! TAR headers 7zz reads with a warning, and then refuses to rewrite.
//!
//! macOS puts a binary attribute (`com.apple.provenance`) on nearly every
//! file, and its `tar` stores it twice in the extended (PAX) header: encoded,
//! as `LIBARCHIVE.xattr.…`, and as raw bytes, as `SCHILY.xattr.…`. A zero
//! among those bytes makes 7zz give up on the whole header: « Headers Error »
//! when it lists, `E_NOTIMPL` when it should change anything. So the raw
//! copies are left out of the archive 7zz works on; the encoded ones stay.

use std::collections::HashSet;
use std::io::{self, Read, Seek, SeekFrom, Write};

/// How 7zz takes the headers of an archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Headers {
    #[default]
    Sound,
    /// It would refuse to change it, unless [`tidy`] goes first.
    RawAttributes,
    /// It refuses, and nothing safe can be done about it.
    Damaged,
}

const BLOCK: usize = 512;
/// As in 7zz: an extended header larger than this is not one.
const LARGEST_HEADER: u64 = 1 << 26;
const RAW: &[u8] = b"SCHILY.xattr.";
const ENCODED: &[u8] = b"LIBARCHIVE.xattr.";

/// What is wrong with the headers of a TAR 7zz listed with a warning.
pub fn inspect(tar: impl Read + Seek) -> Headers {
    match walk(tar, None::<&mut io::Sink>) {
        Ok(Some(dropped)) if dropped > 0 => Headers::RawAttributes,
        _ => Headers::Damaged,
    }
}

/// Copies `tar` without the raw attributes. Everything else is byte for byte.
pub fn tidy(tar: impl Read + Seek, out: &mut impl Write) -> io::Result<()> {
    match walk(tar, Some(out))? {
        Some(_) => Ok(()),
        None => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// Goes from header to header, copying to `out` if there is one. Returns how
/// many records were left out; `None` if a header is not understood, or could
/// not lose its raw attributes without losing something else.
fn walk<W: Write>(mut tar: impl Read + Seek, mut out: Option<&mut W>) -> io::Result<Option<u64>> {
    let mut dropped = 0;
    let mut extended: Option<Extended> = None;
    let mut header = [0; BLOCK];
    loop {
        match tar.read_exact(&mut header) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(Some(dropped)),
            read => read?,
        }
        if header.iter().all(|b| *b == 0) {
            // the end: padding, copied as it is
            if let Some(out) = &mut out {
                out.write_all(&header)?;
                io::copy(&mut tar, out)?;
            }
            return Ok(Some(dropped));
        }
        let Some(mut size) = number(&header[124..136]) else {
            return Ok(None);
        };
        let kind = header[156];
        // an old sparse file: more header blocks may follow
        if kind == b'S' && header[482] != 0 {
            return Ok(None);
        }
        if kind == b'x' {
            if size > LARGEST_HEADER {
                return Ok(None);
            }
            let mut data = vec![0; padded(size) as usize];
            tar.read_exact(&mut data)?;
            data.truncate(size as usize);
            let Some(found) = Extended::read(&data) else {
                return Ok(None);
            };
            dropped += found.dropped;
            if let Some(out) = &mut out {
                write_extended(*out, header, &data, &found)?;
            }
            extended = Some(found);
            continue;
        }
        // what the extended header says about this entry; a long name of GNU
        // tar in between is not the entry yet
        if !matches!(kind, b'g' | b'L' | b'K')
            && let Some(found) = extended.take()
        {
            // 7zz ignored that header: the entry was listed by its plain name
            if found.dropped > 0 && !found.agrees_with(&header, size) {
                return Ok(None);
            }
            size = found.size.unwrap_or(size);
        }
        let data = padded(size);
        match &mut out {
            Some(out) => {
                out.write_all(&header)?;
                if io::copy(&mut (&mut tar).take(data), *out)? != data {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
            }
            None => {
                let by = i64::try_from(data).map_err(|_| io::ErrorKind::InvalidData)?;
                tar.seek(SeekFrom::Current(by))?;
            }
        }
    }
}

/// The records of an extended header that matter here.
#[derive(Default)]
struct Extended {
    kept: Vec<u8>,
    dropped: u64,
    path: Option<Vec<u8>>,
    link: Option<Vec<u8>>,
    size: Option<u64>,
}

impl Extended {
    /// `None`: not records, or a raw attribute that is nowhere else.
    fn read(data: &[u8]) -> Option<Self> {
        let mut records = Vec::new();
        let mut rest = data;
        while !rest.is_empty() {
            // « length key=value\n », the length counting itself
            let space = rest.iter().take(20).position(|b| *b == b' ')?;
            let length: usize = std::str::from_utf8(&rest[..space]).ok()?.parse().ok()?;
            if length < space + 3 || length > rest.len() || rest[length - 1] != b'\n' {
                return None;
            }
            let (record, after) = rest.split_at(length);
            let body = &record[space + 1..length - 1];
            let equals = body.iter().position(|b| *b == b'=')?;
            records.push((record, &body[..equals], &body[equals + 1..]));
            rest = after;
        }
        let encoded: HashSet<Vec<u8>> = records
            .iter()
            .filter_map(|(_, key, _)| key.strip_prefix(ENCODED).map(unescape))
            .collect();
        let mut found = Extended::default();
        for (record, key, value) in records {
            if value.contains(&0) {
                let twin = key
                    .strip_prefix(RAW)
                    .is_some_and(|name| encoded.contains(name));
                if !twin {
                    return None;
                }
                found.dropped += 1;
                continue;
            }
            match key {
                b"path" => found.path = Some(value.to_vec()),
                b"linkpath" => found.link = Some(value.to_vec()),
                b"size" => found.size = Some(std::str::from_utf8(value).ok()?.parse().ok()?),
                _ => {}
            }
            found.kept.extend_from_slice(record);
        }
        Some(found)
    }

    /// Whether the plain header alone gives the same name, link and size.
    fn agrees_with(&self, header: &[u8; BLOCK], size: u64) -> bool {
        let mut name = text(&header[..100]).to_vec();
        // the « prefix » field exists in POSIX headers only
        let prefix = text(&header[345..500]);
        if &header[257..263] == b"ustar\0" && !prefix.is_empty() {
            name = [prefix, b"/", &name].concat();
        }
        let trim = |path: &[u8]| path.strip_suffix(b"/").unwrap_or(path).to_vec();
        self.path.as_ref().is_none_or(|p| trim(p) == trim(&name))
            && self
                .link
                .as_ref()
                .is_none_or(|l| l == text(&header[157..257]))
            && self.size.is_none_or(|s| s == size)
    }
}

/// The header and its records, without those left out. Left empty, it goes too.
fn write_extended(
    out: &mut impl Write,
    mut header: [u8; BLOCK],
    data: &[u8],
    found: &Extended,
) -> io::Result<()> {
    if found.kept.is_empty() {
        return Ok(());
    }
    let mut records = data;
    if found.dropped > 0 {
        records = &found.kept;
        header[124..136].copy_from_slice(format!("{:011o}\0", records.len()).as_bytes());
        // the sum of the header, its own field read as spaces
        header[148..156].fill(b' ');
        let sum: u32 = header.iter().map(|b| u32::from(*b)).sum();
        header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    }
    out.write_all(&header)?;
    out.write_all(records)?;
    let padding = padded(records.len() as u64) as usize - records.len();
    out.write_all(&[0; BLOCK][..padding])
}

fn padded(size: u64) -> u64 {
    size.div_ceil(BLOCK as u64).saturating_mul(BLOCK as u64)
}

fn text(field: &[u8]) -> &[u8] {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    &field[..end]
}

/// Octal, or for what does not fit, binary with the top bit set.
fn number(field: &[u8]) -> Option<u64> {
    if field[0] == 0x80 {
        return field[1..]
            .iter()
            .try_fold(0u64, |n, b| n.checked_mul(256)?.checked_add(u64::from(*b)));
    }
    let digits = std::str::from_utf8(text(field)).ok()?.trim();
    if digits.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(digits, 8).ok()
}

/// libarchive writes `%XX` for what may not be in a key.
fn unescape(name: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(name.len());
    let mut rest = name;
    while let [first, after @ ..] = rest {
        let code = (*first == b'%')
            .then(|| after.get(..2))
            .flatten()
            .and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        plain.push(code.unwrap_or(*first));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    plain
}
