use super::Warning;
use core::mem::MaybeUninit;

/// Writes into the caller's buffer. Past its end it only counts, so one pass
/// gives the size in any case.
pub(super) struct Writer<'a> {
    out: &'a mut [MaybeUninit<u8>],
    len: usize,
    pub warnings: Vec<Warning>,
}

impl<'a> Writer<'a> {
    pub fn new(out: &'a mut [MaybeUninit<u8>]) -> Self {
        Self {
            out,
            len: 0,
            warnings: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn put(&mut self, bytes: &[u8]) {
        let end = self.len + bytes.len();
        if let Some(space) = self.out.get_mut(self.len..end) {
            space.write_copy_of_slice(bytes);
        }
        self.len = end;
    }

    pub fn u8(&mut self, value: u8) {
        self.put(&[value]);
    }

    pub fn u16(&mut self, value: u16) {
        self.put(&value.to_be_bytes());
    }

    pub fn u32(&mut self, value: u32) {
        self.put(&value.to_be_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.put(&value.to_be_bytes());
    }

    pub fn u32s(&mut self, values: &[u32]) {
        for &value in values {
            self.u32(value);
        }
    }

    pub fn u16s(&mut self, values: &[u16]) {
        for &value in values {
            self.u16(value);
        }
    }

    /// Writes `value` over the 4 bytes at `at`.
    pub fn patch(&mut self, at: usize, value: u32) {
        if let Some(space) = self.out.get_mut(at..at + 4) {
            space.write_copy_of_slice(&value.to_be_bytes());
        }
    }

    /// 4.2: a box with its size and its four characters.
    pub fn boxed(&mut self, name: &[u8; 4], contents: impl FnOnce(&mut Self)) {
        let start = self.len;
        self.u32(0);
        self.put(name);
        contents(self);
        self.patch(start, (self.len - start) as u32);
    }

    /// 4.2: a box with a version and 24 bits of flags.
    pub fn full_box(
        &mut self,
        name: &[u8; 4],
        version: u8,
        flags: u32,
        contents: impl FnOnce(&mut Self),
    ) {
        self.boxed(name, |w| {
            w.u32(u32::from(version) << 24 | flags);
            contents(w);
        });
    }
}
