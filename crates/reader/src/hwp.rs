//! Text out of Hangul documents: HWPX body text and the preview old HWP files carry.
use crate::{cfb_stream, zip_entries, zip_read};
use std::io::{self, Read, Seek};

/// The text of an HWPX section (`Contents/sectionN.xml`): each paragraph on its own line, line
/// breaks and tabs kept, table cells as their own paragraphs, empty paragraphs dropped.
pub fn hwpx_body_text(xml: &str) -> String {
    let mut out = String::new();
    let mut in_text = false;
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        if in_text {
            out.push_str(&unescape(&rest[..open]));
        }
        let Some(close) = rest[open..].find('>') else {
            break;
        };
        let tag = &rest[open + 1..open + close];
        rest = &rest[open + close + 1..];
        let (end, empty) = (tag.starts_with('/'), tag.ends_with('/'));
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        match name.rsplit(':').next().unwrap_or(name) {
            "t" if !empty => in_text = !end,
            "lineBreak" if in_text => out.push('\n'),
            "tab" if in_text => out.push('\t'),
            "p" if end && !out.is_empty() && !out.ends_with('\n') => out.push('\n'),
            _ => {}
        }
    }
    out
}

/// `text` with XML's named and numeric character references replaced.
fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest.find(';').and_then(|semi| {
            let entity = &rest[1..semi];
            let c = match entity {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => entity
                    .strip_prefix("#x")
                    .map(|hex| u32::from_str_radix(hex, 16))
                    .or_else(|| entity.strip_prefix('#').map(str::parse))?
                    .ok()
                    .and_then(char::from_u32)?,
            };
            Some((c, semi))
        });
        match decoded {
            Some((c, semi)) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// An HWPX document's text: every `Contents/sectionN.xml` in number order, or, when there are
/// none, the saved preview text with `true` for "partial".
pub fn hwpx_text<R: Read + Seek>(file: &mut R) -> io::Result<(String, bool)> {
    let entries = zip_entries(file)?;
    let mut sections: Vec<(u32, _)> = entries
        .iter()
        .filter_map(|e| {
            let n = e
                .name
                .strip_prefix("Contents/section")?
                .strip_suffix(".xml")?;
            Some((n.parse().ok()?, e))
        })
        .collect();
    sections.sort_by_key(|(n, _)| *n);
    if !sections.is_empty() {
        let mut text = String::new();
        for (_, entry) in sections {
            text.push_str(&hwpx_body_text(&String::from_utf8_lossy(&zip_read(
                file, entry,
            )?)));
        }
        return Ok((text, false));
    }
    let preview = entries
        .iter()
        .find(|e| e.name == "Preview/PrvText.txt")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no HWPX text"))?;
    Ok((
        String::from_utf8_lossy(&zip_read(file, preview)?).into_owned(),
        true,
    ))
}

/// The text and picture an old HWP file saves for previews; `None` when it has neither.
pub fn hwp_preview(file: &[u8]) -> Option<(String, Option<Vec<u8>>)> {
    let text = cfb_stream(file, "PrvText").map(|raw| {
        let units: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|u| u16::from_le_bytes(*u))
            .collect();
        String::from_utf16_lossy(&units)
            .trim_end_matches('\0')
            .to_owned()
    });
    let image = cfb_stream(file, "PrvImage");
    if text.is_none() && image.is_none() {
        return None;
    }
    Some((text.unwrap_or_default(), image))
}
