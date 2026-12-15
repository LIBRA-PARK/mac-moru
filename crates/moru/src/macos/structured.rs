//! Preview for structured text: JSON and XML are re-indented, YAML is only coloured (its
//! indentation is its meaning), CSV and TSV become tables. The text view keeps the raw file.

use super::markdown;
use super::strings::strings;
use moru_reader::ZipEntry;
use objc2::AnyThread;
use objc2_foundation::{NSString, NSXMLDocument, NSXMLNodeOptions};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Json,
    Xml,
    Yaml,
    Csv,
    Tsv,
}

impl Kind {
    pub fn for_extension(ext: &str) -> Option<Self> {
        Some(match ext.to_ascii_lowercase().as_str() {
            "json" | "geojson" => Self::Json,
            // SVG stays with Quick Look, which draws the picture.
            "xml" | "plist" | "xsd" | "xsl" | "xslt" => Self::Xml,
            "yml" | "yaml" => Self::Yaml,
            "csv" => Self::Csv,
            "tsv" | "tab" => Self::Tsv,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Xml => "XML",
            Self::Yaml => "YAML",
            Self::Csv => "CSV",
            Self::Tsv => "TSV",
        }
    }
}

// shortcut: a table this long is slow to lay out in WebKit; page it if people open bigger ones.
const MAX_TABLE_ROWS: usize = 10_000;

/// A whole HTML page for the preview, in the markdown preview's look.
pub(super) fn render_html(kind: Kind, source: &str) -> String {
    let broken = |line: usize, column: usize| {
        format!(
            "<p class=\"broken\">{}</p>",
            escape(&(strings().parse_error)(kind.label(), line, column))
        )
    };
    let body = match kind {
        Kind::Json => match pretty_json(source) {
            Ok(pretty) => code(&highlight_json(&pretty)),
            Err((line, column)) => broken(line, column) + &code(&highlight_json(source)),
        },
        Kind::Xml => match pretty_xml(source) {
            Ok(pretty) => code(&highlight_xml(&pretty)),
            Err(message) => {
                format!("<p class=\"broken\">{}</p>", escape(&message))
                    + &code(&highlight_xml(source))
            }
        },
        Kind::Yaml => code(&highlight_yaml(source)),
        Kind::Csv | Kind::Tsv => table(&parse_table(
            source,
            if kind == Kind::Csv { b',' } else { b'\t' },
        )),
    };
    page(&body)
}

/// The preview of a Hangul document: its picture if it has one, then its text.
pub(super) fn hwp_html(text: &str, image: Option<&[u8]>, partial: bool) -> String {
    let mut body = String::new();
    if partial {
        body.push_str(&format!(
            "<p class=\"broken\">{}</p>",
            escape(strings().hwp_partial)
        ));
    }
    if let Some((mime, bytes)) = image.and_then(|b| Some((image_type(b)?, b))) {
        body.push_str(&format!(
            "<img class=\"prv\" src=\"data:{mime};base64,{}\">",
            base64(bytes)
        ));
    }
    body.push_str(&format!("<div class=\"doc\">{}</div>", escape(text)));
    page(&body)
}

/// The type of a picture from its first bytes, for the formats HWP previews use.
fn image_type(bytes: &[u8]) -> Option<&'static str> {
    Some(match bytes.get(..4)? {
        [0x89, b'P', b'N', b'G'] => "image/png",
        [b'G', b'I', b'F', b'8'] => "image/gif",
        [0xff, 0xd8, 0xff, _] => "image/jpeg",
        [b'B', b'M', _, _] => "image/bmp",
        _ => return None,
    })
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            let digit = ABC[(n >> (18 - 6 * i)) as usize & 63] as char;
            out.push(if i <= chunk.len() { digit } else { '=' });
        }
    }
    out
}

/// A whole HTML page around `body`, in the markdown preview's look.
fn page(body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:\">\
         <style>{}{DATA_STYLE}</style></head><body class=\"data\">\n{body}</body></html>\n",
        markdown::STYLE
    )
}

/// The preview of a ZIP archive: a summary line and a table of its entries.
pub(super) fn zip_html(entries: &[ZipEntry]) -> String {
    let s = strings();
    let folders = entries.iter().filter(|e| e.is_folder()).count();
    let total = entries.iter().map(|e| e.size).sum();
    let mut rows = vec![s.zip_columns.map(str::to_owned).to_vec()];
    rows.extend(entries.iter().map(|e| {
        let size = |n| {
            if e.is_folder() {
                String::new()
            } else {
                (s.bytes)(n)
            }
        };
        let modified = e.modified.map_or_else(String::new, |(y, mo, d, h, mi, _)| {
            format!("{y}-{mo:02}-{d:02} {h:02}:{mi:02}")
        });
        vec![e.name.clone(), size(e.size), size(e.compressed), modified]
    }));
    let summary = (s.zip_summary)(entries.len() - folders, folders, total);
    page(&format!("<p>{}</p>{}", escape(&summary), table(&rows)))
}

fn code(html: &str) -> String {
    format!("<pre class=\"code\">{html}</pre>")
}

fn table(rows: &[Vec<String>]) -> String {
    let mut html = String::from("<table>");
    for (i, row) in rows.iter().take(MAX_TABLE_ROWS).enumerate() {
        let cell = if i == 0 { "th" } else { "td" };
        html.push_str("<tr>");
        for field in row {
            html.push_str(&format!("<{cell}>{}</{cell}>", escape(field)));
        }
        html.push_str("</tr>");
    }
    html.push_str("</table>");
    if rows.len() > MAX_TABLE_ROWS {
        html.push_str(&format!(
            "<p class=\"broken\">{}</p>",
            escape(&(strings().rows_shown)(MAX_TABLE_ROWS, rows.len()))
        ));
    }
    html
}

const DATA_STYLE: &str = "
body.data { max-width: none; }
pre.code { background: none; padding: 0; white-space: pre; }
.doc { white-space: pre-wrap; }
img.prv { display: block; max-width: 100%; margin-bottom: 1em; border: 1px solid var(--quiet); }
.k { color: var(--indigo); }
.s { color: #3d7a4a; }
.n, .l { color: #9a5a1f; }
.c { color: var(--quiet); }
@media (prefers-color-scheme: dark) { .s { color: #8cc497; } .n, .l { color: #d9a066; } }
.broken { color: var(--quiet); border-left: 2px solid var(--indigo); padding-left: 10px; }
";

pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn span(class: &str, text: &str) -> String {
    format!("<span class=\"{class}\">{}</span>", escape(text))
}

/// Re-indents JSON with two spaces, keeping key order and the exact text of every value.
/// Fails with the 1-based line and column where the JSON stops making sense.
pub(super) fn pretty_json(source: &str) -> Result<String, (usize, usize)> {
    let mut parser = Json {
        s: source,
        i: 0,
        out: String::new(),
    };
    let result = parser.document();
    result
        .map(|()| parser.out)
        .map_err(|at| line_column(source, at))
}

struct Json<'a> {
    s: &'a str,
    i: usize,
    out: String,
}

impl Json<'_> {
    fn document(&mut self) -> Result<(), usize> {
        self.space();
        self.value(0)?;
        self.space();
        if self.i == self.s.len() {
            Ok(())
        } else {
            Err(self.i)
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.as_bytes().get(self.i).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn indent(&mut self, depth: usize) {
        self.out.push('\n');
        self.out.push_str(&"  ".repeat(depth));
    }

    fn value(&mut self, depth: usize) -> Result<(), usize> {
        match self.peek() {
            Some(open @ (b'{' | b'[')) => self.container(depth, open),
            Some(b'"') => self.string(),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b't' | b'f' | b'n') => {
                let word = ["true", "false", "null"]
                    .into_iter()
                    .find(|w| self.s[self.i..].starts_with(w))
                    .ok_or(self.i)?;
                self.out.push_str(word);
                self.i += word.len();
                Ok(())
            }
            _ => Err(self.i),
        }
    }

    fn container(&mut self, depth: usize, open: u8) -> Result<(), usize> {
        let close = if open == b'{' { b'}' } else { b']' };
        self.i += 1;
        self.out.push(open as char);
        self.space();
        if self.peek() == Some(close) {
            self.i += 1;
            self.out.push(close as char);
            return Ok(());
        }
        loop {
            self.indent(depth + 1);
            if open == b'{' {
                if self.peek() != Some(b'"') {
                    return Err(self.i);
                }
                self.string()?;
                self.space();
                if self.peek() != Some(b':') {
                    return Err(self.i);
                }
                self.i += 1;
                self.out.push_str(": ");
                self.space();
            }
            self.value(depth + 1)?;
            self.space();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                    self.out.push(',');
                    self.space();
                }
                Some(c) if c == close => {
                    self.i += 1;
                    self.indent(depth);
                    self.out.push(close as char);
                    return Ok(());
                }
                _ => return Err(self.i),
            }
        }
    }

    fn string(&mut self) -> Result<(), usize> {
        let start = self.i;
        self.i += 1;
        loop {
            match self.peek() {
                Some(b'"') => break,
                Some(b'\\') => self.i += 2,
                Some(c) if c >= 0x20 => self.i += 1,
                _ => return Err(self.i),
            }
        }
        self.i += 1;
        self.out.push_str(self.s.get(start..self.i).ok_or(start)?);
        Ok(())
    }

    fn number(&mut self) -> Result<(), usize> {
        let start = self.i;
        while matches!(
            self.peek(),
            Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
        ) {
            self.i += 1;
        }
        let text = &self.s[start..self.i];
        if !text.bytes().any(|b| b.is_ascii_digit()) {
            return Err(start);
        }
        self.out.push_str(text);
        Ok(())
    }
}

fn line_column(source: &str, at: usize) -> (usize, usize) {
    let before = &source[..at.min(source.len())];
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .unwrap_or_default()
        .chars()
        .count()
        + 1;
    (line, column)
}

/// Colours JSON (valid or not): keys, strings, numbers and literals.
fn highlight_json(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let len = match c {
            '"' => {
                let mut end = 1;
                let bytes = rest.as_bytes();
                while end < bytes.len() && bytes[end] != b'"' && bytes[end] != b'\n' {
                    end += if bytes[end] == b'\\' { 2 } else { 1 };
                }
                let end = (end + 1).min(rest.len());
                let is_key = rest[end..].trim_start().starts_with(':');
                out.push_str(&span(if is_key { "k" } else { "s" }, &rest[..end]));
                end
            }
            '-' | '0'..='9' => {
                let end = rest
                    .find(|c: char| !matches!(c, '-' | '+' | '.' | 'e' | 'E' | '0'..='9'))
                    .unwrap_or(rest.len());
                out.push_str(&span("n", &rest[..end]));
                end
            }
            't' | 'f' | 'n'
                if ["true", "false", "null"]
                    .iter()
                    .any(|w| rest.starts_with(w)) =>
            {
                let end = rest
                    .find(|c: char| !c.is_ascii_alphabetic())
                    .unwrap_or(rest.len());
                out.push_str(&span("l", &rest[..end]));
                end
            }
            c => {
                out.push_str(&escape(&c.to_string()));
                c.len_utf8()
            }
        };
        rest = &rest[len..];
    }
    out
}

/// Re-indents XML with Foundation's pretty printer, or returns why it could not read it.
pub(super) fn pretty_xml(source: &str) -> Result<String, String> {
    let document = {
        NSXMLDocument::initWithXMLString_options_error(
            NSXMLDocument::alloc(),
            &NSString::from_str(source),
            NSXMLNodeOptions::empty(),
        )
    }
    .map_err(|error| error.localizedDescription().to_string())?;
    Ok(document
        .XMLStringWithOptions(NSXMLNodeOptions::NodePrettyPrint)
        .to_string())
}

/// Colours XML: tag names, quoted attribute values and comments.
fn highlight_xml(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        if rest.starts_with("<!--") || rest.starts_with("<?") {
            let close = if rest.starts_with("<?") { "?>" } else { "-->" };
            let end = rest.find(close).map_or(rest.len(), |i| i + close.len());
            out.push_str(&span("c", &rest[..end]));
            rest = &rest[end..];
        } else if rest.starts_with('<') {
            let end = rest.find('>').map_or(rest.len(), |i| i + 1);
            let tag = &rest[..end];
            let name_end = tag
                .char_indices()
                .skip(1)
                .find(|&(i, c)| {
                    !(c.is_alphanumeric()
                        || matches!(c, ':' | '-' | '_' | '.')
                        || (i == 1 && c == '/'))
                })
                .map_or(tag.len(), |(i, _)| i);
            out.push_str(&escape("<"));
            out.push_str(&span("k", &tag[1..name_end]));
            let mut attrs = &tag[name_end..];
            while let Some(q) = attrs.find(['"', '\'']) {
                let quote = attrs.as_bytes()[q] as char;
                let end = attrs[q + 1..]
                    .find(quote)
                    .map_or(attrs.len(), |i| q + 2 + i);
                out.push_str(&escape(&attrs[..q]));
                out.push_str(&span("s", &attrs[q..end]));
                attrs = &attrs[end..];
            }
            out.push_str(&escape(attrs));
            rest = &rest[end..];
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            out.push_str(&escape(&rest[..end]));
            rest = &rest[end..];
        }
    }
    out
}

/// Colours YAML line by line — keys, quoted strings, comments — and never changes its text.
pub(super) fn highlight_yaml(text: &str) -> String {
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let (body, newline) = match line.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (line, ""),
        };
        // A comment starts at a '#' that opens the line or follows a space, outside quotes.
        let mut quote = None;
        let mut comment = body.len();
        for (i, c) in body.char_indices() {
            match (quote, c) {
                (None, '"' | '\'') => quote = Some(c),
                (Some(q), c) if c == q => quote = None,
                (None, '#') if i == 0 || body[..i].ends_with([' ', '\t']) => {
                    comment = i;
                    break;
                }
                _ => {}
            }
        }
        let (code_part, comment_part) = body.split_at(comment);
        let lead = code_part.len() - code_part.trim_start_matches([' ', '-']).len();
        let after_lead = &code_part[lead..];
        let key_end = after_lead
            .find(": ")
            .or_else(|| after_lead.strip_suffix(':').map(str::len))
            .filter(|&i| i > 0 && !after_lead[..i].contains(['"', '\'', '{', '[']));
        out.push_str(&escape(&code_part[..lead]));
        let value = match key_end {
            Some(i) => {
                out.push_str(&span("k", &after_lead[..i]));
                &after_lead[i..]
            }
            None => after_lead,
        };
        let mut rest = value;
        while let Some(q) = rest.find(['"', '\'']) {
            let quote = rest.as_bytes()[q] as char;
            let end = rest[q + 1..].find(quote).map_or(rest.len(), |i| q + 2 + i);
            out.push_str(&escape(&rest[..q]));
            out.push_str(&span("s", &rest[q..end]));
            rest = &rest[end..];
        }
        out.push_str(&escape(rest));
        if !comment_part.is_empty() {
            out.push_str(&span("c", comment_part));
        }
        out.push_str(newline);
    }
    out
}

/// Splits CSV/TSV into rows of fields: quoted fields may hold the delimiter, newlines and
/// doubled quotes. A final line break does not make an empty row.
pub(super) fn parse_table(text: &str, delimiter: u8) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    let delimiter = delimiter as char;
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            (true, '"') => quoted = false,
            (true, c) => field.push(c),
            (false, '"') if field.is_empty() => quoted = true,
            (false, c) if c == delimiter => row.push(std::mem::take(&mut field)),
            (false, '\r') if chars.peek() == Some(&'\n') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            (false, c) => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_pictures_as_base64() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(base64(b""), "");
    }

    #[test]
    fn shows_a_hangul_document_with_its_picture() {
        let html = hwp_html("첫 줄\n<둘째>", Some(b"GIF89a"), true);
        assert!(html.contains("<img class=\"prv\" src=\"data:image/gif;base64,R0lGODlh\">"));
        assert!(html.contains("<div class=\"doc\">첫 줄\n&lt;둘째&gt;</div>"));
        assert!(html.contains(strings().hwp_partial));
        // The page's own policy has to let the inline picture load.
        assert!(html.contains("img-src data:"));
    }

    #[test]
    fn leaves_out_pictures_it_cannot_name_and_the_partial_note() {
        let html = hwp_html("x", Some(b"????"), false);
        assert!(!html.contains("<img"));
        assert!(!html.contains(strings().hwp_partial));
    }

    #[test]
    fn lists_zip_entries_in_a_table() {
        let entry = |name: &str, size| ZipEntry {
            name: name.to_owned(),
            size,
            compressed: size / 2,
            method: 8,
            modified: Some((2024, 3, 5, 14, 30, 20)),
            local_offset: 0,
        };
        let html = zip_html(&[entry("docs/", 0), entry("docs/<a>.txt", 1200)]);
        let s = strings();
        assert!(html.contains(&(s.zip_summary)(1, 1, 1200)));
        assert!(html.contains(&format!("<th>{}</th>", s.zip_columns[0])));
        assert!(html.contains("<td>docs/&lt;a&gt;.txt</td>"));
        assert!(html.contains(&format!(
            "<td>{}</td><td>{}</td>",
            (s.bytes)(1200),
            (s.bytes)(600)
        )));
        assert!(html.contains("<td>2024-03-05 14:30</td>"));
        // Folders have no sizes.
        assert!(html.contains("<td>docs/</td><td></td><td></td>"));
    }

    #[test]
    fn picks_a_format_from_the_extension() {
        assert_eq!(Kind::for_extension("JSON"), Some(Kind::Json));
        assert_eq!(Kind::for_extension("yml"), Some(Kind::Yaml));
        assert_eq!(Kind::for_extension("tsv"), Some(Kind::Tsv));
        assert_eq!(Kind::for_extension("txt"), None);
        assert_eq!(Kind::for_extension("svg"), None);
    }

    #[test]
    fn renders_a_page_that_names_broken_input() {
        let page = render_html(Kind::Json, "{\"a\": }");
        assert!(page.starts_with("<!DOCTYPE html>"));
        assert!(page.contains("class=\"broken\""));
        assert!(page.contains("<span class=\"k\">&quot;a&quot;</span>"));
        let table = render_html(Kind::Csv, "h1,h2\n<b>,2\n");
        assert!(table.contains("<th>h1</th><th>h2</th>"));
        assert!(table.contains("<td>&lt;b&gt;</td>"), "cells are escaped");
    }

    #[test]
    fn reindents_json_and_keeps_key_order_and_number_text() {
        let src = r#"{"b":1.50,"a":[true,null,{}],"s":"x{y}\"z","e":[]}"#;
        assert_eq!(
            pretty_json(src).unwrap(),
            "{\n  \"b\": 1.50,\n  \"a\": [\n    true,\n    null,\n    {}\n  ],\n  \"s\": \"x{y}\\\"z\",\n  \"e\": []\n}"
        );
    }

    #[test]
    fn reports_where_json_breaks() {
        assert_eq!(
            pretty_json("{\n  \"a\": 1\n  \"b\": 2\n}").unwrap_err(),
            (3, 3)
        );
        assert_eq!(pretty_json("[1, 2").unwrap_err(), (1, 6));
        assert!(pretty_json("{} extra").is_err());
    }

    #[test]
    fn reads_quoted_csv_fields() {
        let rows = parse_table(
            "a,\"b,c\"\n\"line\nbreak\",\"say \"\"hi\"\"\"\r\nlast,",
            b',',
        );
        assert_eq!(
            rows,
            vec![
                vec!["a", "b,c"],
                vec!["line\nbreak", "say \"hi\""],
                vec!["last", ""],
            ]
        );
        assert_eq!(parse_table("x\ty\n", b'\t'), vec![vec!["x", "y"]]);
    }

    #[test]
    fn colours_yaml_without_changing_its_text() {
        let src = "# note\nkey: \"v<1>\"\nlist:\n  - item # tail\n";
        let html = highlight_yaml(src);
        assert!(html.contains("<span class=\"k\">key</span>"));
        assert!(html.contains("<span class=\"c\"># note</span>"));
        assert_eq!(strip_tags(&html), escape(src));
    }

    #[test]
    fn reindents_xml_with_foundation() {
        let pretty = pretty_xml("<a><b x=\"1\">t</b><c/></a>").unwrap();
        assert!(pretty.contains("\n    <b x=\"1\">t</b>"), "{pretty}");
        assert!(pretty_xml("<a><b></a>").is_err());
    }

    fn strip_tags(html: &str) -> String {
        let mut out = String::new();
        let mut in_tag = false;
        for c in html.chars() {
            match c {
                '<' => in_tag = true,
                '>' if in_tag => in_tag = false,
                c if !in_tag => out.push(c),
                _ => {}
            }
        }
        out
    }
}
