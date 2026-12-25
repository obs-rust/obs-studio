//! Writes generated HEVC and AV1 headers field by field.

/// The values of the fields: proptest's bytes, then zeros.
pub struct Choices<'a>(pub &'a [u8]);

impl Choices<'_> {
    pub fn byte(&mut self) -> u8 {
        let Some((&first, rest)) = self.0.split_first() else {
            return 0;
        };
        self.0 = rest;
        first
    }

    pub fn flag(&mut self) -> bool {
        self.byte() & 1 != 0
    }

    /// True once in `n`.
    pub fn rarely(&mut self, n: u8) -> bool {
        self.byte() % n == n - 1
    }

    pub fn word(&mut self) -> u32 {
        u32::from_be_bytes([self.byte(), self.byte(), self.byte(), self.byte()])
    }
}

#[derive(Default)]
pub struct BitWriter {
    pub bytes: Vec<u8>,
    free: u32,
}

impl BitWriter {
    pub fn flag(&mut self, value: bool) -> bool {
        if self.free == 0 {
            self.bytes.push(0);
            self.free = 8;
        }
        self.free -= 1;
        *self.bytes.last_mut().unwrap() |= u8::from(value) << self.free;
        value
    }

    /// The low `count` bits of `value`.
    pub fn bits(&mut self, count: u32, value: u32) {
        for bit in (0..count).rev() {
            self.flag(value >> bit & 1 != 0);
        }
    }

    /// An Exp-Golomb code, `ue(v)`.
    pub fn ue(&mut self, value: u32) {
        let code = u64::from(value) + 1;
        let zeros = code.ilog2();
        self.bits(zeros, 0);
        self.flag(true);
        self.bits(zeros, code as u32);
    }

    /// A one bit and the zeros up to the next byte.
    pub fn trailing_bits(&mut self) {
        self.flag(true);
        self.free = 0;
    }
}
