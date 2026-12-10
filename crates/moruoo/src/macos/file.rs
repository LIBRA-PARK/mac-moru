use moruoo_reader::{Document, Encoding, Page, PAGE_BYTES};
use objc2::rc::Retained;
use objc2_foundation::NSURL;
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
}

impl OpenFile {
    pub fn open(url: Retained<NSURL>) -> io::Result<Self> {
        let path = url.to_file_path().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "로컬 파일 경로가 필요합니다.")
        })?;
        let mut document = Document::open(&path)?;
        let page = document.read_page(0)?;
        let encoding = Encoding::detect(&page);
        Ok(Self {
            url,
            document,
            page,
            encoding,
        })
    }

    pub fn initial_mode(&self) -> Mode {
        let file_type = self
            .url
            .pathExtension()
            .and_then(|ext| UTType::typeWithFilenameExtension(&ext));
        if self.byte_len() > 0 && file_type.as_deref().is_some_and(prefers_preview) {
            Mode::Preview
        } else if self.encoding.is_some() {
            Mode::Text
        } else {
            Mode::Hex
        }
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
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "페이지 번호는 1부터 시작합니다.",
            )
        })?;
        self.page = self.document.read_page(index)?;
        Ok(())
    }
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
