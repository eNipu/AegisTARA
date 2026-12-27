//! Enough of ZIP to look into the files we write and to damage what is
//! inside the files we read.

use std::io::Read as _;

fn u16_at(b: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
}

fn u32_at(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}

/// Every file in a well-formed archive, in directory order.
pub fn unzip(archive: &[u8]) -> Vec<(String, Vec<u8>)> {
    let end = archive
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .expect("an archive");
    let mut at = u32_at(archive, end + 16);
    let mut files = Vec::new();
    for _ in 0..u16_at(archive, end + 10) {
        let (method, size) = (u16_at(archive, at + 10), u32_at(archive, at + 20));
        let name = u16_at(archive, at + 28);
        let local = u32_at(archive, at + 42);
        let data = local + 30 + u16_at(archive, local + 26) + u16_at(archive, local + 28);
        let raw = &archive[data..data + size];
        let mut bytes = Vec::new();
        if method == 0 {
            bytes.extend_from_slice(raw);
        } else {
            flate2::read::DeflateDecoder::new(raw)
                .read_to_end(&mut bytes)
                .expect("inflates");
        }
        let path = String::from_utf8_lossy(&archive[at + 46..at + 46 + name]);
        files.push((path.into_owned(), bytes));
        at += 46 + name + u16_at(archive, at + 30) + u16_at(archive, at + 32);
    }
    files
}

/// Every file of an archive as one text, for tests that look for words.
pub fn text_in(archive: &[u8]) -> String {
    let texts = unzip(archive).into_iter();
    texts
        .map(|(_, bytes)| String::from_utf8_lossy(&bytes).into_owned())
        .collect()
}

/// An archive of uncompressed files.
pub fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let mut crc = flate2::Crc::new();
        crc.update(bytes);
        let size = u32::try_from(bytes.len()).expect("small").to_le_bytes();
        // Flags, method, time, date, checksum, sizes, name, extra field.
        let mut head = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        head.extend(crc.sum().to_le_bytes());
        head.extend(size);
        head.extend(size);
        head.extend(u16::try_from(name.len()).expect("short").to_le_bytes());
        head.extend([0, 0]);
        directory.extend(b"PK\x01\x02\x14\x00");
        directory.extend(&head);
        directory.extend([0; 10]);
        directory.extend(u32::try_from(out.len()).expect("small").to_le_bytes());
        directory.extend(name.as_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(bytes);
    }
    let start = u32::try_from(out.len()).expect("small").to_le_bytes();
    let count = u16::try_from(files.len()).expect("few").to_le_bytes();
    out.extend(&directory);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count);
    out.extend(count);
    out.extend(u32::try_from(directory.len()).expect("small").to_le_bytes());
    out.extend(start);
    out.extend([0, 0]);
    out
}
