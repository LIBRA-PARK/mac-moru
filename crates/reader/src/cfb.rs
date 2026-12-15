//! Streams in a compound file (the OLE container old `.hwp` documents use).

const END_OF_CHAIN: u32 = 0xffff_fffa;

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// Little-endian `u32`s filling `data`.
fn words(data: &[u8]) -> impl Iterator<Item = u32> + '_ {
    data.as_chunks::<4>()
        .0
        .iter()
        .map(|w| u32::from_le_bytes(*w))
}

/// The bytes of the stream named `name` (any storage, case ignored); `None` when the file is
/// not a compound file, has no such stream, or is damaged.
pub fn cfb_stream(file: &[u8], name: &str) -> Option<Vec<u8>> {
    if file.get(..8)? != [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1] {
        return None;
    }
    let shift = u32::from(u16_at(file, 0x1e)?);
    let mini_shift = u32::from(u16_at(file, 0x20)?);
    if !(7..=16).contains(&shift) || mini_shift >= shift {
        return None;
    }
    let size = 1usize << shift;
    let sector = |n: u32| file.get((n as usize + 1) * size..(n as usize + 2) * size);

    // The FAT's own sectors: 109 listed in the header, the rest in a chain of DIFAT sectors.
    let mut fat_sectors: Vec<u32> = words(file.get(0x4c..0x4c + 4 * 109)?).collect();
    let mut difat = u32_at(file, 0x44)?;
    for _ in 0..1 << 16 {
        if difat >= END_OF_CHAIN {
            break;
        }
        let data = sector(difat)?;
        fat_sectors.extend(words(&data[..size - 4]));
        difat = u32_at(data, size - 4)?;
    }
    let mut fat = Vec::new();
    for &n in fat_sectors.iter().filter(|&&n| n < END_OF_CHAIN) {
        fat.extend(words(sector(n)?));
    }
    // The sectors of a chain through `table`, refusing loops.
    let chain = |table: &[u32], start: u32| -> Option<Vec<u32>> {
        let mut out = Vec::new();
        let mut at = start;
        while at < END_OF_CHAIN {
            if out.len() > table.len() {
                return None;
            }
            out.push(at);
            at = *table.get(at as usize)?;
        }
        Some(out)
    };
    let read = |start: u32, len: usize| -> Option<Vec<u8>> {
        let mut out = Vec::new();
        for n in chain(&fat, start)? {
            out.extend_from_slice(sector(n)?);
        }
        out.truncate(len);
        (out.len() == len).then_some(out)
    };

    let mut dir = Vec::new();
    for n in chain(&fat, u32_at(file, 0x30)?)? {
        dir.extend_from_slice(sector(n)?);
    }
    let entries: Vec<&[u8]> = dir.as_chunks::<128>().0.iter().map(|e| &e[..]).collect();
    let entry_name = |e: &[u8]| {
        let units = (usize::from(u16_at(e, 0x40).unwrap_or(0)) / 2)
            .saturating_sub(1)
            .min(31);
        let units: Vec<u16> = (0..units).filter_map(|i| u16_at(e, 2 * i)).collect();
        String::from_utf16_lossy(&units)
    };
    let root = entries.first()?;
    // Type 2 is a stream.
    let found = entries
        .iter()
        .skip(1)
        .find(|e| e[0x42] == 2 && entry_name(e).eq_ignore_ascii_case(name))?;
    let start = u32_at(found, 0x74)?;
    let len = u32_at(found, 0x78)? as usize;
    if len >= u32_at(file, 0x38)? as usize {
        return read(start, len);
    }

    // Small streams live in the mini stream, in mini sectors tracked by the mini FAT.
    let mini_stream = read(u32_at(root, 0x74)?, u32_at(root, 0x78)? as usize)?;
    let mut mini_fat = Vec::new();
    for n in chain(&fat, u32_at(file, 0x3c)?)? {
        mini_fat.extend(words(sector(n)?));
    }
    let mini = 1usize << mini_shift;
    let mut out = Vec::new();
    for n in chain(&mini_fat, start)? {
        out.extend_from_slice(mini_stream.get(n as usize * mini..(n as usize + 1) * mini)?);
    }
    out.truncate(len);
    (out.len() == len).then_some(out)
}
