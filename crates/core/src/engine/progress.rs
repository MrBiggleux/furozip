//! Incremental parser for `-bsp1` output: `NN% <n> - <entry>`, redrawn in
//! place with backspaces (docs/engine.md, row 16). Fed raw chunks as they
//! arrive; emits a [`Progress`] whenever the percentage or entry changes.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub percent: u8,
    /// Entry being processed, for display only (lossy).
    pub current: Option<String>,
}

#[derive(Default)]
pub struct ProgressParser {
    line: Vec<u8>,
    last: Option<Progress>,
}

impl ProgressParser {
    pub fn feed(&mut self, chunk: &[u8], mut emit: impl FnMut(Progress)) {
        for &b in chunk {
            if matches!(b, b'\x08' | b'\r' | b'\n') {
                self.flush(&mut emit);
            } else {
                self.line.push(b);
            }
        }
    }

    pub fn finish(&mut self, mut emit: impl FnMut(Progress)) {
        self.flush(&mut emit);
    }

    fn flush(&mut self, emit: &mut impl FnMut(Progress)) {
        if self.line.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(&self.line);
        if let Some(progress) = parse_line(text.trim())
            && self.last.as_ref() != Some(&progress)
        {
            self.last = Some(progress.clone());
            emit(progress);
        }
        self.line.clear();
    }
}

fn parse_line(line: &str) -> Option<Progress> {
    let (number, rest) = line.split_once('%')?;
    let percent: u8 = number.trim().parse().ok().filter(|p| *p <= 100)?;
    // " 3 - name" / " 3 + name" / " 3 U name": counter, operation sign, entry
    let current = rest
        .trim_start()
        .split_once(' ')
        .and_then(|(_, after)| after.split_once(' '))
        .map(|(_, name)| name.to_owned())
        .filter(|n| !n.is_empty());
    Some(Progress { percent, current })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redraws_and_chunk_boundaries() {
        let raw = b"  0M Scan\x08\x08\x08\x08\x08\x08\x08\x08\x08         \x08\x08\x08\x08\x08\x08\x08\x08\x08  0%\x08\x08\x08\x08 24% 1 - big/one.bin\x08\x08\x08 61% 2 - big/t";
        let mut parser = ProgressParser::default();
        let mut seen = Vec::new();
        parser.feed(raw, |p| seen.push(p));
        parser.feed(b"wo.bin\x08\x08", |p| seen.push(p));
        parser.finish(|p| seen.push(p));
        assert_eq!(
            seen,
            [
                Progress {
                    percent: 0,
                    current: None
                },
                Progress {
                    percent: 24,
                    current: Some("big/one.bin".into())
                },
                Progress {
                    percent: 61,
                    current: Some("big/two.bin".into())
                },
            ]
        );
    }
}
