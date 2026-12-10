//! Read-only, bounded file access and renderers shared by viewer front ends.
mod document;
mod hex;
mod text;

pub use document::{Document, Page, PAGE_BYTES};
pub use hex::format_hex;
pub use text::Encoding;
