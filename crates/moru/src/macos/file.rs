use super::markdown;
use super::strings::strings;
use moru_reader::{Document, Encoding, Page, PAGE_BYTES};
use objc2::rc::Retained;
use objc2_foundation::{ns_string, NSURL};
use objc2_uniform_type_identifiers::{
    UTType, UTTypeAudiovisualContent, UTTypeCompositeContent, UTTypeImage, UTTypeRTF,
};
use std::io;

#[derive(Copy, Clone, Eq, PartialEq)]
#[repr(isize)]
pub(super) enum Mode {
    Preview,
    Text,
    Hex,
}

pub(super) struct OpenFile {
    pub url: Retained<NSURL>,
    document: Document,
    pub page: Page,
    pub encoding: Option<Encoding>,
    /// Whole-file source, present only for markdown files that can be rendered.
    pub markdown: Option<String>,
}

impl OpenFile {
    pub fn open(url: Retained<NSURL>) -> io::Result<Self> {
        let path = url.to_file_path().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, strings().local_path_required)
        })?;
        let mut document = Document::open(&path)?;
        let page = document.read_page(0)?;
        let encoding = Encoding::detect(&page);
        let markdown = is_markdown(&url)
            .then(|| markdown::read_source(&path))
            .flatten();
        Ok(Self {
            url,
            document,
            page,
            encoding,
            markdown,
        })
    }

    pub fn initial_mode(&self, markdown_preview: bool) -> Mode {
        if markdown_preview && self.markdown.is_some() {
            return Mode::Preview;
        }
        if self.byte_len() > 0 && self.file_type().as_deref().is_some_and(prefers_preview) {
            Mode::Preview
        } else if self.encoding.is_some() {
            Mode::Text
        } else {
            Mode::Hex
        }
    }

    /// Finder's name for the file's kind, such as "PDF document", in the system language.
    pub fn kind_name(&self) -> Option<String> {
        Some(self.file_type()?.localizedDescription()?.to_string())
    }

    fn file_type(&self) -> Option<Retained<UTType>> {
        UTType::typeWithFilenameExtension(&*self.url.pathExtension()?)
    }

    pub fn byte_len(&self) -> u64 {
        self.document.byte_len()
    }

    pub fn page_count(&self) -> u64 {
        self.document.page_count()
    }

    pub fn page_number(&self) -> u64 {
        self.page.offset() / PAGE_BYTES as u64 + 1
    }

    pub fn go_to(&mut self, number: u64) -> io::Result<()> {
        let index = number.checked_sub(1).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, strings().page_starts_at_one)
        })?;
        self.page = self.document.read_page(index)?;
        Ok(())
    }
}

fn is_markdown(url: &NSURL) -> bool {
    let Some(ext) = url.pathExtension() else {
        return false;
    };
    if matches!(ext.to_string().to_lowercase().as_str(), "md" | "markdown") {
        return true;
    }
    let markdown = UTType::typeWithIdentifier(ns_string!("net.daringfireball.markdown"));
    let file_type = UTType::typeWithFilenameExtension(&ext);
    matches!((file_type, markdown), (Some(t), Some(m)) if t.conformsToType(&m))
}

fn prefers_preview(file_type: &UTType) -> bool {
    // These framework constants are available from the app's minimum target, macOS 11.
    let preview_types = unsafe {
        [
            UTTypeImage,
            UTTypeAudiovisualContent,
            UTTypeCompositeContent,
            UTTypeRTF,
        ]
    };
    preview_types
        .iter()
        .any(|parent| file_type.conformsToType(parent))
}

#[cfg(test)]
mod tests {
    use super::is_markdown;
    use objc2_foundation::{NSString, NSURL};

    fn url(path: &str) -> objc2::rc::Retained<NSURL> {
        NSURL::fileURLWithPath(&NSString::from_str(path))
    }

    #[test]
    fn recognizes_markdown_extensions() {
        assert!(is_markdown(&url("/tmp/README.md")));
        assert!(is_markdown(&url("/tmp/notes.MARKDOWN")));
        assert!(!is_markdown(&url("/tmp/notes.txt")));
        assert!(!is_markdown(&url("/tmp/md")));
    }
}
