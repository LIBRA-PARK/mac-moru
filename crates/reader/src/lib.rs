//! Read-only, bounded file access and renderers shared by viewer front ends.
mod cp949;
mod document;
mod hex;
mod text;
mod zip;

pub use document::{Document, Page, PAGE_BYTES};
pub use hex::format_hex;
pub use text::Encoding;
pub use zip::{zip_entries, ZipEntry};
