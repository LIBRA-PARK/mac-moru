use std::fmt::Write;

/// Format 16 bytes per row, with an absolute offset and a printable ASCII column.
pub fn format_hex(bytes: &[u8], offset: u64) -> String {
    let mut out = String::new();
    for (row, chunk) in bytes.chunks(16).enumerate() {
        if row > 0 {
            out.push('\n');
        }
        write!(out, "{:08X}  ", offset + row as u64 * 16).unwrap();
        for col in 0..16 {
            if col == 8 {
                out.push(' ');
            }
            match chunk.get(col) {
                Some(byte) => write!(out, "{byte:02X} ").unwrap(),
                None => out.push_str("   "),
            }
        }
        out.push(' ');
        for &byte in chunk {
            out.push(if (0x20..=0x7e).contains(&byte) {
                char::from(byte)
            } else {
                '.'
            });
        }
    }
    out
}
