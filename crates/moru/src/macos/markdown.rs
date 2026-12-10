use pulldown_cmark::{html, Options, Parser};
use std::fs;
use std::path::Path;

pub(super) const MAX_MARKDOWN_BYTES: u64 = 8 * 1024 * 1024;

/// The whole file as UTF-8 text, or `None` when it is too large, not UTF-8 or unreadable.
pub(super) fn read_source(path: &Path) -> Option<String> {
    if fs::metadata(path).ok()?.len() > MAX_MARKDOWN_BYTES {
        return None;
    }
    let text = String::from_utf8(fs::read(path).ok()?).ok()?;
    Some(match text.strip_prefix('\u{FEFF}') {
        Some(rest) => rest.to_owned(),
        None => text,
    })
}

pub(super) fn render_html(source: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    let mut body = String::new();
    html::push_html(&mut body, Parser::new_ext(source, options));
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"script-src 'none'\">\
         <style>{STYLE}</style></head><body>\n{body}</body></html>\n"
    )
}

/// Whether a clicked link leaves the rendered document (anything but an anchor within it).
pub(super) fn is_external_link(target: &str, document: &str) -> bool {
    target.split('#').next() != document.split('#').next()
}

const STYLE: &str = "
:root { color-scheme: light dark; }
body { font: 15px/1.6 -apple-system, sans-serif; max-width: 860px; margin: 0 auto; padding: 20px 28px;
       color: #1f2328; background: #fff; overflow-wrap: break-word; }
a { color: #0969da; }
h1, h2 { border-bottom: 1px solid #d1d9e0; padding-bottom: .3em; }
code, pre { font: 13px ui-monospace, Menlo, monospace; background: #f6f8fa; border-radius: 6px; }
code { padding: .15em .35em; }
pre { padding: 12px 16px; overflow: auto; }
pre code { padding: 0; background: none; }
blockquote { margin: 0; padding: 0 1em; color: #59636e; border-left: 4px solid #d1d9e0; }
table { border-collapse: collapse; }
th, td { border: 1px solid #d1d9e0; padding: 6px 13px; }
img { max-width: 100%; }
li:has(> input[type=checkbox]) { list-style: none; }
@media (prefers-color-scheme: dark) {
  body { color: #f0f6fc; background: #0d1117; }
  a { color: #4493f8; }
  h1, h2, th, td, blockquote { border-color: #3d444d; }
  code, pre { background: #151b23; }
  blockquote { color: #9198a1; }
}
";

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Sample(PathBuf);

    impl Sample {
        fn new(bytes: &[u8]) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let name = format!(
                "moru-md-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            );
            let path = std::env::temp_dir().join(name);
            File::create_new(&path).unwrap().write_all(bytes).unwrap();
            Self(path)
        }
    }

    impl Drop for Sample {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn same_document_anchor_is_not_external() {
        assert!(!is_external_link("file:///a/b/#sec", "file:///a/b/"));
        assert!(is_external_link("https://example.com/", "file:///a/b/"));
        assert!(is_external_link("file:///a/b/other.md", "file:///a/b/"));
    }

    #[test]
    fn renders_gfm_blocks() {
        let html =
            render_html("# 제목\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n- [x] 끝\n\n~~취소~~\n");
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<h1>제목</h1>"));
        assert!(html.contains("<table>"));
        assert!(html.contains(r#"type="checkbox""#));
        assert!(html.contains("<del>취소</del>"));
    }

    #[test]
    fn blocks_scripts_with_csp() {
        assert!(render_html("<script>x()</script>").contains("script-src 'none'"));
    }

    #[test]
    fn reads_utf8_and_strips_bom() {
        let sample = Sample::new(b"\xEF\xBB\xBF# hi");
        assert_eq!(read_source(&sample.0).as_deref(), Some("# hi"));
    }

    #[test]
    fn rejects_non_utf8() {
        let sample = Sample::new(&[0xFF, 0xFE, b'#', 0]);
        assert_eq!(read_source(&sample.0), None);
    }

    #[test]
    fn rejects_oversized_files() {
        let sample = Sample::new(b"");
        File::options()
            .write(true)
            .open(&sample.0)
            .unwrap()
            .set_len(MAX_MARKDOWN_BYTES + 1)
            .unwrap();
        assert_eq!(read_source(&sample.0), None);
    }
}
