use moru_reader::zip_entries;
use std::io::Cursor;

/// A stored (uncompressed) ZIP holding `files`; `flags` goes in every header.
fn zip(files: &[(&[u8], &[u8])], flags: u16) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let offset = out.len() as u32;
        // 2024-03-05 14:30:20 in DOS time.
        let (time, date) = (
            14u16 << 11 | 30 << 5 | 10,
            (2024u16 - 1980) << 9 | 3 << 5 | 5,
        );
        out.extend(0x04034b50u32.to_le_bytes());
        out.extend(20u16.to_le_bytes());
        out.extend(flags.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(time.to_le_bytes());
        out.extend(date.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(*name);
        out.extend(*data);
        central.extend(0x02014b50u32.to_le_bytes());
        central.extend(20u16.to_le_bytes());
        central.extend(20u16.to_le_bytes());
        central.extend(flags.to_le_bytes());
        central.extend(0u16.to_le_bytes());
        central.extend(time.to_le_bytes());
        central.extend(date.to_le_bytes());
        central.extend(0u32.to_le_bytes());
        central.extend((data.len() as u32).to_le_bytes());
        central.extend((data.len() as u32).to_le_bytes());
        central.extend((name.len() as u16).to_le_bytes());
        central.extend([0u8; 8]);
        central.extend(0u32.to_le_bytes());
        central.extend(offset.to_le_bytes());
        central.extend(*name);
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend(0x06054b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

#[test]
fn lists_the_entries_of_a_zip() {
    let bytes = zip(
        &[
            (b"a.txt", b"hello"),
            (b"dir/", b""),
            (b"dir/b.bin", b"\x00\x01"),
        ],
        0,
    );
    let entries = zip_entries(&mut Cursor::new(bytes)).unwrap();
    let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["a.txt", "dir/", "dir/b.bin"]);
    assert_eq!((entries[0].size, entries[0].compressed), (5, 5));
    assert_eq!(entries[0].modified, Some((2024, 3, 5, 14, 30, 20)));
    assert_eq!(entries[0].local_offset, 0);
    assert!(entries[1].is_folder());
    assert!(!entries[2].is_folder());
}

#[test]
fn reads_utf8_names_and_legacy_korean_names() {
    let utf8 = zip(&[("한글.txt".as_bytes(), b"x")], 1 << 11);
    assert_eq!(
        zip_entries(&mut Cursor::new(utf8)).unwrap()[0].name,
        "한글.txt"
    );
    // "한글.txt" in CP949, as Windows writes it without the UTF-8 flag.
    let cp949 = zip(&[(b"\xc7\xd1\xb1\xdb.txt", b"x")], 0);
    assert_eq!(
        zip_entries(&mut Cursor::new(cp949)).unwrap()[0].name,
        "한글.txt"
    );
}

#[test]
fn rejects_files_that_are_not_zips() {
    assert!(zip_entries(&mut Cursor::new(b"not a zip at all".to_vec())).is_err());
    let mut cut = zip(&[(b"a.txt", b"hello")], 0);
    cut.truncate(cut.len() - 30);
    assert!(zip_entries(&mut Cursor::new(cut)).is_err());
}
