use moru_reader::{cfb_stream, hwp_preview, hwpx_body_text, hwpx_text, zip_entries, zip_read};
use std::io::Cursor;

const FREE: u32 = 0xffff_ffff;
const END: u32 = 0xffff_fffe;

/// A version 3 compound file with a small stream in the mini stream and a big one in sectors.
fn compound(small: (&str, &[u8]), big: (&str, &[u8])) -> Vec<u8> {
    let sector = |n: usize| vec![0u8; 512 * n];
    let mini_sectors = small.1.len().div_ceil(64);
    let mini_stream = mini_sectors * 64;
    let mini_stream_sectors = mini_stream.div_ceil(512);
    let big_sectors = big.1.len().div_ceil(512);
    let (fat_at, dir_at, minifat_at, ministream_at) = (0usize, 1usize, 2usize, 3usize);
    let big_at = ministream_at + mini_stream_sectors;
    let total = big_at + big_sectors;

    let mut out = sector(1 + total);
    let put32 =
        |out: &mut Vec<u8>, at: usize, v: u32| out[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let put16 =
        |out: &mut Vec<u8>, at: usize, v: u16| out[at..at + 2].copy_from_slice(&v.to_le_bytes());
    out[..8].copy_from_slice(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]);
    put16(&mut out, 0x18, 0x3e);
    put16(&mut out, 0x1a, 3);
    put16(&mut out, 0x1c, 0xfffe);
    put16(&mut out, 0x1e, 9);
    put16(&mut out, 0x20, 6);
    put32(&mut out, 0x2c, 1);
    put32(&mut out, 0x30, dir_at as u32);
    put32(&mut out, 0x38, 4096);
    put32(&mut out, 0x3c, minifat_at as u32);
    put32(&mut out, 0x40, 1);
    put32(&mut out, 0x44, END);
    for i in 0..109 {
        put32(
            &mut out,
            0x4c + 4 * i,
            if i == 0 { fat_at as u32 } else { FREE },
        );
    }
    let base = |n: usize| 512 * (n + 1);
    // FAT
    let mut fat = vec![FREE; 128];
    fat[fat_at] = 0xffff_fffd;
    fat[dir_at] = END;
    fat[minifat_at] = END;
    for (start, count) in [(ministream_at, mini_stream_sectors), (big_at, big_sectors)] {
        for i in 0..count {
            fat[start + i] = if i + 1 == count {
                END
            } else {
                (start + i + 1) as u32
            };
        }
    }
    for (i, v) in fat.iter().enumerate() {
        put32(&mut out, base(fat_at) + 4 * i, *v);
    }
    // Mini FAT
    for i in 0..128 {
        let v = if i + 1 < mini_sectors {
            i as u32 + 1
        } else if i + 1 == mini_sectors {
            END
        } else {
            FREE
        };
        put32(&mut out, base(minifat_at) + 4 * i, v);
    }
    // Directory: root, small, big.
    let entry = |out: &mut Vec<u8>, index: usize, name: &str, kind: u8, start: u32, size: u32| {
        let at = base(dir_at) + 128 * index;
        let units: Vec<u16> = name.encode_utf16().chain([0]).collect();
        for (i, u) in units.iter().enumerate() {
            out[at + 2 * i..at + 2 * i + 2].copy_from_slice(&u.to_le_bytes());
        }
        out[at + 0x40..at + 0x42].copy_from_slice(&((units.len() * 2) as u16).to_le_bytes());
        out[at + 0x42] = kind;
        for f in [0x44, 0x48, 0x4c] {
            out[at + f..at + f + 4].copy_from_slice(&FREE.to_le_bytes());
        }
        out[at + 0x74..at + 0x78].copy_from_slice(&start.to_le_bytes());
        out[at + 0x78..at + 0x7c].copy_from_slice(&size.to_le_bytes());
    };
    entry(
        &mut out,
        0,
        "Root Entry",
        5,
        ministream_at as u32,
        mini_stream as u32,
    );
    entry(&mut out, 1, small.0, 2, 0, small.1.len() as u32);
    entry(&mut out, 2, big.0, 2, big_at as u32, big.1.len() as u32);
    out[base(ministream_at)..base(ministream_at) + small.1.len()].copy_from_slice(small.1);
    out[base(big_at)..base(big_at) + big.1.len()].copy_from_slice(big.1);
    out
}

/// A ZIP archive of `(name, method, packed bytes, unpacked size)` entries.
fn zip_of(files: &[(&str, u16, &[u8], usize)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, method, packed, size) in files {
        let offset = out.len() as u32;
        for (sig, into_central) in [(0x04034b50u32, false), (0x02014b50u32, true)] {
            let buf = if into_central { &mut central } else { &mut out };
            buf.extend(sig.to_le_bytes());
            if into_central {
                buf.extend(20u16.to_le_bytes());
            }
            buf.extend([20, 0, 0, 0]);
            buf.extend(method.to_le_bytes());
            buf.extend([0u8; 8]);
            buf.extend((packed.len() as u32).to_le_bytes());
            buf.extend((*size as u32).to_le_bytes());
            buf.extend((name.len() as u16).to_le_bytes());
            buf.extend(0u16.to_le_bytes());
            if into_central {
                buf.extend([0u8; 10]);
                buf.extend(offset.to_le_bytes());
            }
            buf.extend(name.as_bytes());
            if !into_central {
                buf.extend(*packed);
            }
        }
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

/// `data` as one stored DEFLATE block, which any inflater must accept.
fn deflate_stored(data: &[u8]) -> Vec<u8> {
    let len = data.len() as u16;
    let mut out = vec![1];
    out.extend(len.to_le_bytes());
    out.extend((!len).to_le_bytes());
    out.extend(data);
    out
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn reads_streams_from_a_compound_file() {
    let text = utf16("한글 미리보기");
    let image: Vec<u8> = (0..5000).map(|i| i as u8).collect();
    let file = compound(("PrvText", &text), ("PrvImage", &image));
    assert_eq!(cfb_stream(&file, "PrvText").unwrap(), text);
    assert_eq!(cfb_stream(&file, "prvimage").unwrap(), image);
    assert!(cfb_stream(&file, "Missing").is_none());
    assert!(cfb_stream(b"not a compound file", "PrvText").is_none());
}

#[test]
fn takes_the_saved_preview_out_of_an_old_hwp_file() {
    let text = utf16("첫 쪽 글자\0\0");
    // At or past the 4096-byte cutoff a stream lives in normal sectors, as `compound` puts it.
    let image: Vec<u8> = b"GIF89a".iter().copied().cycle().take(5000).collect();
    let (shown, picture) =
        hwp_preview(&compound(("PrvText", &text), ("PrvImage", &image))).unwrap();
    assert_eq!(shown, "첫 쪽 글자");
    assert_eq!(picture, Some(image));
    assert_eq!(hwp_preview(b"not a compound file"), None);
}

#[test]
fn pulls_the_body_text_out_of_hwpx_xml() {
    let xml = r#"<hs:sec><hp:p id="1"><hp:run><hp:t>첫 줄 &amp; 끝 &#xAC00;</hp:t></hp:run></hp:p>
<hp:p><hp:run><hp:tbl rowCnt="1"><hp:tr><hp:tc><hp:subList><hp:p><hp:run><hp:t>칸<hp:lineBreak/>둘째<hp:tab/>탭</hp:t></hp:run></hp:p></hp:subList></hp:tc></hp:tr></hp:tbl></hp:run></hp:p>
<hp:p><hp:run><hp:t/></hp:run></hp:p></hs:sec>"#;
    assert_eq!(hwpx_body_text(xml), "첫 줄 & 끝 가\n칸\n둘째\t탭\n");
}

#[test]
fn unpacks_stored_and_deflated_zip_entries() {
    let body = b"<hp:t>hello</hp:t>";
    let archive = zip_of(&[
        ("a.xml", 0, body, body.len()),
        ("b.xml", 8, &deflate_stored(body), body.len()),
    ]);
    let mut file = Cursor::new(archive);
    let entries = zip_entries(&mut file).unwrap();
    assert_eq!(zip_read(&mut file, &entries[0]).unwrap(), body);
    assert_eq!(zip_read(&mut file, &entries[1]).unwrap(), body);
}

#[test]
fn reads_hwpx_sections_in_number_order() {
    let section = |text: &str| format!("<hp:p><hp:t>{text}</hp:t></hp:p>");
    let (ten, two) = (section("열"), section("둘"));
    let archive = zip_of(&[
        ("Contents/section10.xml", 0, ten.as_bytes(), ten.len()),
        ("Contents/section2.xml", 0, two.as_bytes(), two.len()),
        ("Preview/PrvText.txt", 0, b"preview", 7),
    ]);
    assert_eq!(
        hwpx_text(&mut Cursor::new(archive)).unwrap(),
        ("둘\n열\n".to_owned(), false)
    );
}

#[test]
fn falls_back_to_the_hwpx_preview_text() {
    let archive = zip_of(&[("Preview/PrvText.txt", 0, "미리보기".as_bytes(), 12)]);
    assert_eq!(
        hwpx_text(&mut Cursor::new(archive)).unwrap(),
        ("미리보기".to_owned(), true)
    );
    let empty = zip_of(&[("mimetype", 0, b"x", 1)]);
    assert!(hwpx_text(&mut Cursor::new(empty)).is_err());
}
