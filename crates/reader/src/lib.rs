//! Read-only, bounded file access and renderers shared by viewer front ends.
mod cfb;
mod cp949;
mod document;
mod hex;
mod hwp;
mod text;
mod zip;

pub use cfb::cfb_stream;
pub use document::{Document, Page, PAGE_BYTES};
pub use hex::format_hex;
pub use hwp::{hwp_preview, hwpx_body_text, hwpx_text};
pub use text::Encoding;
pub use zip::{zip_entries, zip_read, ZipEntry};
