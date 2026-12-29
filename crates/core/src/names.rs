//! Entry names: turning what 7zz lists into something to display, and
//! comparing names the way people expect.
//!
//! Legacy ZIP names (MS-DOS code page, no UTF-8 flag) are never converted by
//! 7zz (docs/engine.md, row 21):
//! - on Linux it prints the raw bytes, which are not valid UTF-8;
//! - on macOS it maps each invalid byte `b` to U+EF00 + `b`.
//!
//! Both are undone here and the original bytes decoded as CP437, the code page
//! 7-Zip for Windows assumes. The listed form is kept for talking to 7zz.

use std::cmp::Ordering;

use unicode_normalization::UnicodeNormalization;

/// Display form of one path component, and whether it was a legacy name.
pub fn display(listed: &[u8]) -> (String, bool) {
    if let Ok(text) = std::str::from_utf8(listed) {
        if !text.chars().any(is_escaped_byte) {
            return (text.to_owned(), false);
        }
        let mut bytes = Vec::with_capacity(listed.len());
        for c in text.chars() {
            if is_escaped_byte(c) {
                bytes.push((u32::from(c) - 0xEF00) as u8);
            } else {
                let mut buf = [0u8; 4];
                bytes.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
        return (cp437(&bytes), true);
    }
    (cp437(listed), true)
}

fn is_escaped_byte(c: char) -> bool {
    (0xEF80..=0xEFFF).contains(&u32::from(c))
}

fn cp437(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b < 0x80 {
                char::from(b)
            } else {
                CP437_HIGH[usize::from(b - 0x80)]
            }
        })
        .collect()
}

/// Search and sort key: lowercase, without diacritics, so "ete" finds "Été"
/// whether the name is stored precomposed (NFC) or decomposed (NFD, macOS).
pub fn fold(name: &str) -> String {
    name.nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Natural order on folded names: "file2" < "file10".
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let na = take_number(&mut a);
                let nb = take_number(&mut b);
                // compare by value: strip leading zeros, then length, then digits
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let ord = ta
                    .len()
                    .cmp(&tb.len())
                    .then_with(|| ta.cmp(tb))
                    .then_with(|| na.len().cmp(&nb.len()));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

/// Whether two names are the same once both are in NFC: macOS may hand out
/// « é » decomposed where an archive stores it composed.
pub fn same(a: &str, b: &str) -> bool {
    a == b || a.nfc().eq(b.nfc())
}

/// A name typed for an entry, ready to be stored: without the spaces around
/// it. `None`: no archive could hold it, or extracting it would fail.
pub fn typed(name: &str) -> Option<&str> {
    let name = name.trim();
    let usable = !name.is_empty()
        && name != "."
        && name != ".."
        && name.len() <= 255
        && !name.chars().any(|c| c == '/' || c.is_control());
    usable.then_some(name)
}

/// What only macOS uses, and other systems show as clutter: the Finder's
/// `.DS_Store`, the AppleDouble `._name` files that carry a file's extended
/// attributes on disks without them (FAT, exFAT, SMB), and the `__MACOSX`
/// folder where the Finder's own archiver stores those.
pub fn is_mac_extra(name: &str, is_dir: bool) -> bool {
    if is_dir {
        name == "__MACOSX"
    } else {
        name == ".DS_Store" || (name.len() > 2 && name.starts_with("._"))
    }
}

fn take_number(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut digits = String::new();
    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
        digits.push(c);
        it.next();
    }
    digits
}

/// CP437, bytes 0x80..=0xFF (generated from Python's `cp437` codec).
#[rustfmt::skip]
const CP437_HIGH: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å',
    'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ',
    'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»',
    '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐',
    '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧',
    '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐', '▀',
    'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩',
    '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{a0}',
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_names_are_untouched() {
        assert_eq!(
            display("été café.txt".as_bytes()),
            ("été café.txt".into(), false)
        );
        assert_eq!(
            display("e\u{301}te\u{301}".as_bytes()).0,
            "e\u{301}te\u{301}"
        );
    }

    #[test]
    fn linux_raw_legacy_bytes_are_decoded() {
        assert_eq!(
            display(b"\x82t\x82 caf\x82.txt"),
            ("été café.txt".into(), true)
        );
        assert_eq!(display(b"\x9a\x81ber"), ("Üüber".into(), true));
    }

    #[test]
    fn macos_escaped_legacy_bytes_are_decoded() {
        let listed = "\u{ef82}t\u{ef82} caf\u{ef82}.txt";
        assert_eq!(display(listed.as_bytes()), ("été café.txt".into(), true));
    }

    #[test]
    fn fold_ignores_case_and_accents_in_both_forms() {
        assert_eq!(fold("Été Café"), "ete cafe");
        assert_eq!(fold("E\u{301}te\u{301}"), "ete");
        assert_eq!(fold("ÑANDÚ"), "nandu");
    }

    #[test]
    fn mac_extras() {
        assert!(is_mac_extra(".DS_Store", false));
        assert!(is_mac_extra("._photo.jpg", false));
        assert!(is_mac_extra("__MACOSX", true));
        assert!(!is_mac_extra("__MACOSX", false));
        assert!(!is_mac_extra(".DS_Store", true));
        assert!(!is_mac_extra("._", false));
        assert!(!is_mac_extra(".gitignore", false));
        assert!(!is_mac_extra("photo._jpg", false));
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["file10", "file2", "file1", "file02", "a", "file"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["a", "file", "file1", "file2", "file02", "file10"]);
    }
}
