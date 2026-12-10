use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::Path;

pub const PAGE_BYTES: usize = 16 * 1024;
// Four bytes on either side cover both a UTF-8 scalar and a UTF-16 surrogate pair.
const CONTEXT: u64 = 4;

pub struct Document {
    file: File,
    byte_len: u64,
}

impl Document {
    pub fn open(path: &Path) -> io::Result<Self> {
        // Check before opening so a pipe without a writer cannot block the viewer.
        let require_file = |metadata: fs::Metadata| {
            if metadata.is_file() {
                Ok(metadata.len())
            } else {
                Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "일반 파일을 선택하세요.",
                ))
            }
        };
        require_file(fs::metadata(path)?)?;
        let file = File::open(path)?;
        let byte_len = require_file(file.metadata()?)?;
        Ok(Self { file, byte_len })
    }

    pub fn byte_len(&self) -> u64 {
        self.byte_len
    }

    /// Empty files have one empty page.
    pub fn page_count(&self) -> u64 {
        self.byte_len.div_ceil(PAGE_BYTES as u64).max(1)
    }

    pub fn read_page(&mut self, index: u64) -> io::Result<Page> {
        if index >= self.page_count() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "페이지 범위를 벗어났습니다.",
            ));
        }
        let offset = index * PAGE_BYTES as u64;
        let end = offset.saturating_add(PAGE_BYTES as u64).min(self.byte_len);
        let start_read = offset.saturating_sub(CONTEXT);
        let end_read = end.saturating_add(CONTEXT).min(self.byte_len);
        let mut data = vec![0; (end_read - start_read) as usize];
        self.file.seek(SeekFrom::Start(start_read))?;
        self.file.read_exact(&mut data)?;
        Ok(Page {
            offset,
            data,
            body: (offset - start_read) as usize..(end - start_read) as usize,
        })
    }
}

/// The raw page is exact. Text renderers may use the adjacent bytes to finish a scalar.
pub struct Page {
    pub(crate) offset: u64,
    pub(crate) data: Vec<u8>,
    pub(crate) body: Range<usize>,
}

impl Page {
    pub fn offset(&self) -> u64 {
        self.offset
    }

    pub fn bytes(&self) -> &[u8] {
        &self.data[self.body.clone()]
    }
}
