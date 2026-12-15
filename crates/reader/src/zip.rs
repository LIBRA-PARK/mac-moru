//! The central directory of a ZIP archive: what it holds, without unpacking anything.
use std::io::{self, Read, Seek, SeekFrom};

/// One file or folder in a ZIP archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntry {
    pub name: String,
    /// Bytes once unpacked.
    pub size: u64,
    /// Bytes as stored in the archive.
    pub compressed: u64,
    /// 0 stored, 8 deflate.
    pub method: u16,
    /// Year, month, day, hour, minute, second, in the archive's local time.
    pub modified: Option<(u16, u8, u8, u8, u8, u8)>,
    /// Where the entry's local header starts.
    pub local_offset: u64,
}

impl ZipEntry {
    pub fn is_folder(&self) -> bool {
        self.name.ends_with('/')
    }
}

const END: u32 = 0x0605_4b50;
const END64: u32 = 0x0606_4b50;
const END64_LOCATOR: u32 = 0x0706_4b50;
const CENTRAL: u32 = 0x0201_4b50;
/// The end record is 22 bytes and may be followed by a comment of up to 65535.
const MAX_TAIL: u64 = 22 + 0xffff;

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "not a ZIP archive")
}

fn u16_at(b: &[u8], i: usize) -> io::Result<u16> {
    Ok(u16::from_le_bytes(
        b.get(i..i + 2).ok_or_else(bad)?.try_into().unwrap(),
    ))
}

fn u32_at(b: &[u8], i: usize) -> io::Result<u32> {
    Ok(u32::from_le_bytes(
        b.get(i..i + 4).ok_or_else(bad)?.try_into().unwrap(),
    ))
}

fn u64_at(b: &[u8], i: usize) -> io::Result<u64> {
    Ok(u64::from_le_bytes(
        b.get(i..i + 8).ok_or_else(bad)?.try_into().unwrap(),
    ))
}

fn read_at<R: Read + Seek>(file: &mut R, at: u64, len: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(at))?;
    let mut out = Vec::new();
    file.take(len).read_to_end(&mut out)?;
    if out.len() as u64 != len {
        return Err(bad());
    }
    Ok(out)
}

/// Every entry in the archive's central directory, in order. ZIP64 archives are read too.
pub fn zip_entries<R: Read + Seek>(file: &mut R) -> io::Result<Vec<ZipEntry>> {
    let len = file.seek(SeekFrom::End(0))?;
    let tail_start = len.saturating_sub(MAX_TAIL);
    let tail = read_at(file, tail_start, len - tail_start)?;
    let end = (0..=tail.len().saturating_sub(22))
        .rev()
        .find(|&i| u32_at(&tail, i).ok() == Some(END))
        .ok_or_else(bad)?;
    let mut count = u64::from(u16_at(&tail, end + 10)?);
    let mut size = u64::from(u32_at(&tail, end + 12)?);
    let mut offset = u64::from(u32_at(&tail, end + 16)?);
    if count == 0xffff || size == 0xffff_ffff || offset == 0xffff_ffff {
        let locator = end.checked_sub(20).ok_or_else(bad)?;
        if u32_at(&tail, locator)? != END64_LOCATOR {
            return Err(bad());
        }
        let record = read_at(file, u64_at(&tail, locator + 8)?, 56)?;
        if u32_at(&record, 0)? != END64 {
            return Err(bad());
        }
        count = u64_at(&record, 32)?;
        size = u64_at(&record, 40)?;
        offset = u64_at(&record, 48)?;
    }
    if offset.checked_add(size).is_none_or(|stop| stop > len) {
        return Err(bad());
    }
    let central = read_at(file, offset, size)?;
    let mut entries = Vec::new();
    let mut at = 0;
    for _ in 0..count {
        if u32_at(&central, at)? != CENTRAL {
            return Err(bad());
        }
        let flags = u16_at(&central, at + 8)?;
        let (time, date) = (u16_at(&central, at + 12)?, u16_at(&central, at + 14)?);
        let name_len = usize::from(u16_at(&central, at + 28)?);
        let extra_len = usize::from(u16_at(&central, at + 30)?);
        let comment_len = usize::from(u16_at(&central, at + 32)?);
        let name_start = at + 46;
        let extra_start = name_start + name_len;
        let raw_name = central.get(name_start..extra_start).ok_or_else(bad)?;
        let extra = central
            .get(extra_start..extra_start + extra_len)
            .ok_or_else(bad)?;
        let mut entry = ZipEntry {
            name: entry_name(raw_name, flags & 0x800 != 0),
            size: u64::from(u32_at(&central, at + 24)?),
            compressed: u64::from(u32_at(&central, at + 20)?),
            method: u16_at(&central, at + 10)?,
            modified: dos_time(date, time),
            local_offset: u64::from(u32_at(&central, at + 42)?),
        };
        widen(&mut entry, extra)?;
        entries.push(entry);
        at = extra_start + extra_len + comment_len;
    }
    Ok(entries)
}

/// Sizes and offsets too big for 32 bits sit in the ZIP64 extra field, in this order, each
/// present only when its 32-bit field is all ones.
fn widen(entry: &mut ZipEntry, extra: &[u8]) -> io::Result<()> {
    let mut at = 0;
    while at + 4 <= extra.len() {
        let (id, len) = (u16_at(extra, at)?, usize::from(u16_at(extra, at + 2)?));
        if id == 1 {
            let mut field = at + 4;
            for value in [
                &mut entry.size,
                &mut entry.compressed,
                &mut entry.local_offset,
            ] {
                if *value == 0xffff_ffff {
                    *value = u64_at(extra, field)?;
                    field += 8;
                }
            }
        }
        at += 4 + len;
    }
    Ok(())
}

/// UTF-8 when flagged or valid; otherwise the Korean Windows code page, as older Windows zips
/// write it, then a lossy UTF-8 read.
fn entry_name(raw: &[u8], utf8: bool) -> String {
    if let Ok(name) = std::str::from_utf8(raw) {
        return name.to_owned();
    }
    if !utf8 {
        if let Some(units) = crate::cp949::decode_units(raw) {
            return String::from_utf16_lossy(&units);
        }
    }
    String::from_utf8_lossy(raw).into_owned()
}

fn dos_time(date: u16, time: u16) -> Option<(u16, u8, u8, u8, u8, u8)> {
    (date != 0).then(|| {
        (
            1980 + (date >> 9),
            ((date >> 5) & 0xf) as u8,
            (date & 0x1f) as u8,
            (time >> 11) as u8,
            ((time >> 5) & 0x3f) as u8,
            ((time & 0x1f) * 2) as u8,
        )
    })
}

// shortcut: entries are unpacked whole in memory; stream them if previews need bigger parts.
const MAX_UNPACKED: u64 = 64 << 20;

/// The unpacked bytes of `entry`: stored, or deflated (unpacked with macOS's Compression).
pub fn zip_read<R: Read + Seek>(file: &mut R, entry: &ZipEntry) -> io::Result<Vec<u8>> {
    if entry.size > MAX_UNPACKED || entry.compressed > MAX_UNPACKED {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "ZIP entry too large",
        ));
    }
    let header = read_at(file, entry.local_offset, 30)?;
    if u32_at(&header, 0)? != 0x0403_4b50 {
        return Err(bad());
    }
    let skip = 30 + u64::from(u16_at(&header, 26)?) + u64::from(u16_at(&header, 28)?);
    let packed = read_at(file, entry.local_offset + skip, entry.compressed)?;
    match entry.method {
        0 => Ok(packed),
        8 => inflate(&packed, entry.size as usize),
        _ => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "ZIP compression method",
        )),
    }
}

#[cfg(target_os = "macos")]
fn inflate(packed: &[u8], size: usize) -> io::Result<Vec<u8>> {
    #[link(name = "compression")]
    unsafe extern "C" {
        fn compression_decode_buffer(
            dst: *mut u8,
            dst_size: usize,
            src: *const u8,
            src_size: usize,
            scratch: *mut std::ffi::c_void,
            algorithm: u32,
        ) -> usize;
    }
    /// Raw DEFLATE, as ZIP stores it.
    const COMPRESSION_ZLIB: u32 = 0x205;
    if size == 0 {
        return Ok(Vec::new());
    }
    let mut out = vec![0u8; size];
    // SAFETY: both buffers are valid for the lengths passed; a null scratch buffer asks the
    // library to allocate its own.
    let written = unsafe {
        compression_decode_buffer(
            out.as_mut_ptr(),
            size,
            packed.as_ptr(),
            packed.len(),
            std::ptr::null_mut(),
            COMPRESSION_ZLIB,
        )
    };
    if written != size {
        return Err(bad());
    }
    Ok(out)
}

#[cfg(not(target_os = "macos"))]
fn inflate(_: &[u8], _: usize) -> io::Result<Vec<u8>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "deflate needs macOS",
    ))
}
