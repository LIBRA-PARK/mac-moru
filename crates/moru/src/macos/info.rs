//! File > File Info: size, dates, the format the bytes really have, and a SHA-256.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::file::OpenFile;
use super::strings::strings;
use objc2_foundation::{NSDate, NSDateFormatter, NSDateFormatterStyle};

/// CommonCrypto's CC_SHA256_CTX: 8 state words, 2 counters, 16 block words.
#[repr(C)]
struct Sha256Context([u32; 8 + 2 + 16]);

// CommonCrypto ships in libSystem, so no extra library is linked.
unsafe extern "C" {
    fn CC_SHA256_Init(context: *mut Sha256Context) -> i32;
    fn CC_SHA256_Update(context: *mut Sha256Context, data: *const u8, len: u32) -> i32;
    fn CC_SHA256_Final(digest: *mut u8, context: *mut Sha256Context) -> i32;
}

/// Lowercase hex SHA-256 of the file, read in 1 MiB chunks; fails with `Interrupted` once
/// `stop` is set.
pub(super) fn sha256(path: &Path, stop: &AtomicBool) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut context = Sha256Context([0; 26]);
    let mut buffer = vec![0; 1 << 20];
    // The context and buffers are valid for every call; lengths fit in u32.
    unsafe { CC_SHA256_Init(&mut context) };
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        unsafe { CC_SHA256_Update(&mut context, buffer.as_ptr(), n as u32) };
    }
    let mut digest = [0u8; 32];
    unsafe { CC_SHA256_Final(digest.as_mut_ptr(), &mut context) };
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// The format a file's first bytes announce, whatever its extension says.
pub(super) fn detected_format(head: &[u8]) -> Option<&'static str> {
    const SIGNATURES: &[(&[u8], &str)] = &[
        (b"%PDF-", "PDF"),
        (b"\x89PNG\r\n\x1a\n", "PNG"),
        (b"\xff\xd8\xff", "JPEG"),
        (b"GIF87a", "GIF"),
        (b"GIF89a", "GIF"),
        (b"PK\x03\x04", "ZIP"),
        (b"\x1f\x8b", "gzip"),
        (b"7z\xbc\xaf\x27\x1c", "7-Zip"),
        (b"\x7fELF", "ELF"),
        (b"\xcf\xfa\xed\xfe", "Mach-O"),
        (b"\xca\xfe\xba\xbe", "Mach-O (universal)"),
        (b"SQLite format 3\0", "SQLite"),
        (b"bplist00", "binary plist"),
        (b"ID3", "MP3"),
    ];
    // ISO media files put "ftyp" and a brand after a 4-byte box size, whatever that size is.
    if let Some(brand) = head
        .get(4..12)
        .filter(|b| b.starts_with(b"ftyp"))
        .map(|b| &b[4..])
    {
        return Some(match brand {
            b"heic" | b"heix" | b"mif1" | b"msf1" => "HEIF",
            b"avif" | b"avis" => "AVIF",
            b"qt  " => "QuickTime",
            _ => "MPEG-4",
        });
    }
    SIGNATURES
        .iter()
        .find(|(magic, _)| head.starts_with(magic))
        .map(|&(_, name)| name)
}

/// The alert's title and its lines; the SHA-256 line comes from `hash_line`.
pub(super) fn describe(file: &OpenFile) -> (String, String) {
    let s = strings();
    let path = file.url.to_file_path().unwrap_or_default();
    let name = file
        .url
        .lastPathComponent()
        .map(|n| n.to_string())
        .unwrap_or_default();
    let modified = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| {
            let date = NSDate::dateWithTimeIntervalSince1970(since.as_secs_f64());
            let format = NSDateFormatter::new();
            format.setDateStyle(NSDateFormatterStyle::MediumStyle);
            format.setTimeStyle(NSDateFormatterStyle::MediumStyle);
            format.stringFromDate(&date).to_string()
        });
    let mut head = Vec::new();
    let _ = File::open(&path).and_then(|f| f.take(32).read_to_end(&mut head));
    let unknown = || s.info_unknown.to_owned();
    let text = [
        (
            s.info_size,
            (s.bytes)(std::fs::metadata(&path).map_or(file.byte_len(), |m| m.len())),
        ),
        (s.info_modified, modified.unwrap_or_else(unknown)),
        (s.info_kind, file.kind_name().unwrap_or_else(unknown)),
        (
            s.info_format,
            detected_format(&head)
                .map(str::to_owned)
                .unwrap_or_else(unknown),
        ),
    ]
    .map(|(label, value)| format!("{label}: {value}"))
    .join("\n");
    (name, text)
}

/// The SHA-256 line while the file is still being read.
pub(super) fn hashing_line() -> String {
    format!("SHA-256: {}", strings().info_hashing)
}

/// What File Info shows when hashing ends: the SHA-256 line and the hash to copy, or `None`
/// when hashing was stopped because the window closed.
pub(super) fn hash_finished(result: &io::Result<String>) -> Option<(String, Option<String>)> {
    match result {
        Ok(hash) => Some((format!("SHA-256: {hash}"), Some(hash.clone()))),
        Err(e) if e.kind() == io::ErrorKind::Interrupted => None,
        Err(_) => Some((format!("SHA-256: {}", strings().info_unknown), None)),
    }
}

#[cfg(test)]
mod tests {
    use super::strings;
    use super::{detected_format, hash_finished, hashing_line, sha256};
    use std::io;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn shows_calculating_until_the_hash_is_done() {
        assert_eq!(
            hashing_line(),
            format!("SHA-256: {}", strings().info_hashing)
        );
    }

    #[test]
    fn shows_the_hash_and_offers_to_copy_it() {
        let done = hash_finished(&Ok("ab12".to_owned()));
        assert_eq!(
            done,
            Some(("SHA-256: ab12".to_owned(), Some("ab12".to_owned())))
        );
    }

    #[test]
    fn shows_unknown_and_no_copy_when_the_file_cannot_be_read() {
        let error = io::Error::new(io::ErrorKind::NotFound, "gone");
        let done = hash_finished(&Err(error));
        assert_eq!(
            done,
            Some((format!("SHA-256: {}", strings().info_unknown), None))
        );
    }

    #[test]
    fn leaves_the_window_alone_when_hashing_was_stopped() {
        let stopped = io::Error::new(io::ErrorKind::Interrupted, "closed");
        assert_eq!(hash_finished(&Err(stopped)), None);
    }

    #[test]
    fn hashes_a_file_with_sha256() {
        let path = std::env::temp_dir().join(format!("moru-sha-{}", std::process::id()));
        std::fs::write(&path, "abc").unwrap();
        assert_eq!(
            sha256(&path, &AtomicBool::new(false)).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn stops_hashing_when_asked() {
        let path = std::env::temp_dir().join(format!("moru-sha-stop-{}", std::process::id()));
        std::fs::write(&path, "abc").unwrap();
        let error = sha256(&path, &AtomicBool::new(true)).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn names_formats_from_their_first_bytes() {
        assert_eq!(detected_format(b"%PDF-1.7\n"), Some("PDF"));
        assert_eq!(detected_format(b"\x89PNG\r\n\x1a\n...."), Some("PNG"));
        assert_eq!(detected_format(b"PK\x03\x04rest"), Some("ZIP"));
        assert_eq!(detected_format(b"\0\0\0\x18ftypheic...."), Some("HEIF"));
        assert_eq!(detected_format(b"\0\0\0\x1cftypavif...."), Some("AVIF"));
        assert_eq!(
            detected_format(b"\0\0\0\x14ftypqt  ...."),
            Some("QuickTime")
        );
        assert_eq!(detected_format(b"\0\0\0\x1cftypisom...."), Some("MPEG-4"));
        assert_eq!(detected_format(b"plain text"), None);
        assert_eq!(detected_format(b""), None);
    }
}
