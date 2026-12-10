use crate::Page;
use std::str;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    /// Detect from the first page, independently of the file name.
    pub fn detect(first: &Page) -> Option<Self> {
        if first.offset != 0 {
            return None;
        }
        let candidate = match first.bytes() {
            [0xff, 0xfe, ..] => Self::Utf16Le,
            [0xfe, 0xff, ..] => Self::Utf16Be,
            _ => Self::Utf8,
        };
        candidate.decode(first).map(|_| candidate)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
        }
    }

    /// Each scalar belongs to the page containing its first byte.
    pub fn decode(self, page: &Page) -> Option<String> {
        let data = &page.data;
        let start = self.boundary(data, page.body.start);
        let end = self.boundary(data, page.body.end);
        let bytes = &data[start..end];
        let bom: &[u8] = match self {
            Self::Utf8 => &[0xef, 0xbb, 0xbf],
            Self::Utf16Le => &[0xff, 0xfe],
            Self::Utf16Be => &[0xfe, 0xff],
        };
        let bytes = if page.offset == 0 {
            bytes.strip_prefix(bom).unwrap_or(bytes)
        } else {
            bytes
        };
        let text = match self {
            Self::Utf8 => str::from_utf8(bytes).ok()?.to_owned(),
            Self::Utf16Le | Self::Utf16Be => {
                let (pairs, remainder) = bytes.as_chunks::<2>();
                if !remainder.is_empty() {
                    return None;
                }
                let units = pairs.iter().map(|&pair| self.unit(pair));
                char::decode_utf16(units)
                    .collect::<Result<String, _>>()
                    .ok()?
            }
        };
        text.chars()
            .all(|c| !c.is_control() || matches!(c, '\t' | '\r' | '\n' | '\u{000c}'))
            .then_some(text)
    }

    fn boundary(self, data: &[u8], cut: usize) -> usize {
        match self {
            Self::Utf8 => {
                // Advance only across a *valid* split scalar. Malformed bytes stay visible to the decoder.
                for i in cut.saturating_sub(3)..cut {
                    let width = match data[i] {
                        0xc2..=0xdf => 2,
                        0xe0..=0xef => 3,
                        0xf0..=0xf4 => 4,
                        _ => continue,
                    };
                    let end = i + width;
                    if end > cut && data.get(i..end).is_some_and(|s| str::from_utf8(s).is_ok()) {
                        return end;
                    }
                }
            }
            Self::Utf16Le | Self::Utf16Be if cut >= 2 && cut + 2 <= data.len() => {
                let prev = self.unit([data[cut - 2], data[cut - 1]]);
                let next = self.unit([data[cut], data[cut + 1]]);
                if (0xd800..=0xdbff).contains(&prev) && (0xdc00..=0xdfff).contains(&next) {
                    return cut + 2;
                }
            }
            _ => {}
        }
        cut
    }

    fn unit(self, pair: [u8; 2]) -> u16 {
        match self {
            Self::Utf16Be => u16::from_be_bytes(pair),
            _ => u16::from_le_bytes(pair),
        }
    }
}
