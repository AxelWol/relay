//! Writes ZIP files without compression: photos and films cannot be made smaller anyway.

pub struct Zip {
    out: Vec<u8>,
    list: Vec<u8>,
    count: u16,
    at: (u16, u16),
}

pub(crate) fn crc(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let (mut c, mut k) = (i as u32, 0);
            while k < 8 {
                c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    !data.iter().fold(!0u32, |c, b| TABLE[((c ^ u32::from(*b)) & 255) as usize] ^ (c >> 8))
}

impl Zip {
    pub fn new(now: chrono::DateTime<chrono::Utc>) -> Self {
        use chrono::{Datelike, Timelike};
        let date = ((now.year().clamp(1980, 2107) - 1980) as u16) << 9 | (now.month() as u16) << 5 | now.day() as u16;
        Self { out: vec![], list: vec![], count: 0, at: ((now.hour() as u16) << 11 | (now.minute() as u16) << 5 | (now.second() as u16 / 2), date) }
    }
    pub fn add(&mut self, name: &str, data: &[u8]) {
        let (start, size) = (self.out.len() as u32, data.len() as u32);
        // Version 2.0, names in UTF-8, stored as they are.
        let mut head = vec![];
        for x in [20u16, 0x0800, 0, self.at.0, self.at.1] { head.extend(x.to_le_bytes()); }
        for x in [crc(data), size, size] { head.extend(x.to_le_bytes()); }
        head.extend((name.len() as u16).to_le_bytes());
        head.extend(0u16.to_le_bytes());
        self.out.extend(b"PK\x03\x04");
        self.out.extend(&head);
        self.out.extend(name.as_bytes());
        self.out.extend(data);
        self.list.extend(b"PK\x01\x02\x14\x00");
        self.list.extend(&head);
        self.list.extend([0; 10]);
        self.list.extend(start.to_le_bytes());
        self.list.extend(name.as_bytes());
        self.count += 1;
    }
    pub fn finish(mut self) -> Vec<u8> {
        let (start, size) = (self.out.len() as u32, self.list.len() as u32);
        self.out.append(&mut self.list);
        self.out.extend(b"PK\x05\x06\0\0\0\0");
        for x in [self.count, self.count] { self.out.extend(x.to_le_bytes()); }
        for x in [size, start] { self.out.extend(x.to_le_bytes()); }
        self.out.extend([0, 0]);
        self.out
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn known_checksum() {
        assert_eq!(super::crc(b"123456789"), 0xcbf4_3926);
    }
}
