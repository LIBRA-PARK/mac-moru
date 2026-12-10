use moruoo_reader::{format_hex, Document, Encoding, PAGE_BYTES};
use std::fs::{self, File};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

struct Sample(PathBuf);

impl Sample {
    fn new(bytes: &[u8]) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "moruoo-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        let mut file = File::create_new(&path).unwrap();
        file.write_all(bytes).unwrap();
        Self(path)
    }

    fn open(&self) -> Document {
        Document::open(&self.0).unwrap()
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn decoded_pages(bytes: &[u8], expected: Encoding) -> String {
    let sample = Sample::new(bytes);
    let mut document = sample.open();
    let first = document.read_page(0).unwrap();
    assert_eq!(Encoding::detect(&first), Some(expected));
    let mut text = String::new();
    let mut raw = Vec::new();
    for index in 0..document.page_count() {
        let page = document.read_page(index).unwrap();
        raw.extend_from_slice(page.bytes());
        text.push_str(&expected.decode(&page).unwrap());
    }
    assert_eq!(raw, bytes);
    text
}

#[test]
fn utf8_with_bom_and_split_scalars_round_trips() {
    for ch in ['é', '한', '🌿'] {
        for split in 1..ch.len_utf8() {
            let text = format!("{}{ch}끝", "a".repeat(PAGE_BYTES - 3 - split));
            let bytes = format!("\u{feff}{text}");
            assert_eq!(decoded_pages(bytes.as_bytes(), Encoding::Utf8), text);
        }
    }
}

#[test]
fn utf16_surrogate_pairs_round_trip_in_both_byte_orders() {
    let text = format!("{}🚀한글\u{feff}", "가".repeat(PAGE_BYTES / 2 - 2));
    for encoding in [Encoding::Utf16Le, Encoding::Utf16Be] {
        let bytes: Vec<_> = format!("\u{feff}{text}")
            .encode_utf16()
            .flat_map(|unit| match encoding {
                Encoding::Utf16Le => unit.to_le_bytes(),
                _ => unit.to_be_bytes(),
            })
            .collect();
        assert_eq!(decoded_pages(&bytes, encoding), text);
    }
}

#[test]
fn malformed_or_binary_data_remains_available_byte_for_byte() {
    for bytes in [
        &b"a\0b"[..],
        &[0xff, 0x01],
        &[0xff, 0xfe, 0x01],
        &[0xe1, 0x80],
    ] {
        let sample = Sample::new(bytes);
        let page = sample.open().read_page(0).unwrap();
        assert_eq!(Encoding::detect(&page), None);
        assert_eq!(page.bytes(), bytes);
    }
    // A continuation byte after a valid first page must not disappear in text mode.
    let mut bytes = vec![b'A'; PAGE_BYTES];
    bytes.push(0x80);
    let sample = Sample::new(&bytes);
    let mut file = sample.open();
    assert_eq!(
        Encoding::detect(&file.read_page(0).unwrap()),
        Some(Encoding::Utf8)
    );
    let second = file.read_page(1).unwrap();
    assert!(Encoding::Utf8.decode(&second).is_none());
    assert_eq!(second.bytes(), &[0x80]);
}

#[test]
fn hex_keeps_offsets_padding_and_printable_characters() {
    let bytes = b"0123456789ABCDEF\x00 ~\xff";
    let hex = format_hex(bytes, 0x1_0000_0000);
    let rows: Vec<_> = hex.lines().collect();
    assert_eq!(rows.len(), 2);
    assert!(rows[0].starts_with("100000000  30 31 32 33 34 35 36 37  38 39"));
    assert!(rows[1].starts_with("100000010  00 20 7E FF "));
    assert_eq!(rows[0].find("0123456789ABCDEF"), rows[1].find(". ~."));
}

#[test]
fn empty_exact_pages_and_invalid_indices() {
    for bytes in [vec![], vec![b'x'; PAGE_BYTES]] {
        let sample = Sample::new(&bytes);
        let mut file = sample.open();
        assert_eq!(file.page_count(), 1);
        assert_eq!(file.byte_len(), bytes.len() as u64);
        assert_eq!(file.read_page(0).unwrap().bytes(), bytes);
        assert!(file.read_page(u64::MAX).is_err());
    }
}

#[test]
fn large_sparse_file_can_be_read_directly_at_the_last_page() {
    let sample = Sample::new(b"");
    let offset = 1_u64 << 32;
    let mut source = File::options().write(true).open(&sample.0).unwrap();
    source.seek(SeekFrom::Start(offset)).unwrap();
    source.write_all(b"last").unwrap();
    let mut file = sample.open();
    let page = file.read_page(file.page_count() - 1).unwrap();
    assert_eq!(page.offset(), offset);
    assert_eq!(page.bytes(), b"last");
}

#[test]
fn invalid_paths_and_a_truncated_open_file_return_errors() {
    let sample = Sample::new(&vec![b'a'; PAGE_BYTES + 1]);
    let mut file = sample.open();
    File::options()
        .write(true)
        .open(&sample.0)
        .unwrap()
        .set_len(0)
        .unwrap();
    assert!(matches!(file.read_page(1), Err(e) if e.kind() == io::ErrorKind::UnexpectedEof));
    assert!(Document::open(&std::env::temp_dir()).is_err());
    assert!(Document::open(&sample.0.with_extension("missing")).is_err());
}
