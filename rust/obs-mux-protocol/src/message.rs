//! One message header: `struct ffm_packet_info`, 32 bytes in native byte
//! order on every supported platform.

/// `sizeof(struct ffm_packet_info)`.
pub const INFO_SIZE: usize = 32;

/// The largest header or packet payload: `AVPacket::size` is an `int`, and
/// FFmpeg wants `AV_INPUT_BUFFER_PADDING_SIZE` (64) bytes after the data.
pub const MAX_PAYLOAD: u32 = i32::MAX as u32 - 64;

/// The longest file name a `ChangeFile` message may carry. Above every path a
/// supported OS can open (32,767 UTF-16 units on Windows are at most 98,301
/// bytes of UTF-8), so it only refuses names that could never be opened.
pub const MAX_FILE_NAME: u32 = 128 * 1024;

/// `enum ffm_packet_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketType {
    Video,
    Audio,
    ChangeFile,
}

impl PacketType {
    /// The value on the wire.
    #[must_use]
    pub const fn to_wire(self) -> u32 {
        match self {
            Self::Video => 0,
            Self::Audio => 1,
            Self::ChangeFile => 2,
        }
    }

    const fn from_wire(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Video),
            1 => Some(Self::Audio),
            2 => Some(Self::ChangeFile),
            _ => None,
        }
    }
}

/// Why a message cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtocolError {
    /// The pipe ended inside a message.
    CutOff,
    /// The type is not a `ffm_packet_type`, or not one allowed here.
    UnexpectedType(u32),
    /// `size` is above the limit for the message's type.
    TooLarge(u32),
    /// An audio message for a track that cannot exist.
    BadTrack(u32),
}

/// A checked message header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PacketInfo {
    pub pts: i64,
    pub dts: i64,
    pub size: u32,
    pub index: u32,
    pub kind: PacketType,
    pub keyframe: bool,
}

impl PacketInfo {
    /// The header's bytes on the pipe. The three padding bytes are zero.
    #[must_use]
    pub fn encode(&self) -> [u8; INFO_SIZE] {
        let mut bytes = [0u8; INFO_SIZE];
        bytes[0..8].copy_from_slice(&self.pts.to_ne_bytes());
        bytes[8..16].copy_from_slice(&self.dts.to_ne_bytes());
        bytes[16..20].copy_from_slice(&self.size.to_ne_bytes());
        bytes[20..24].copy_from_slice(&self.index.to_ne_bytes());
        bytes[24..28].copy_from_slice(&self.kind.to_wire().to_ne_bytes());
        bytes[28] = u8::from(self.keyframe);
        bytes
    }

    /// Check and decode the bytes of one header.
    ///
    /// Any nonzero `keyframe` byte is a keyframe, and the padding is ignored:
    /// the plugin copies its struct as it is.
    pub fn decode(bytes: &[u8; INFO_SIZE]) -> Result<Self, ProtocolError> {
        let word = |at: usize| u32::from_ne_bytes(core::array::from_fn(|i| bytes[at + i]));
        let long = |at: usize| i64::from_ne_bytes(core::array::from_fn(|i| bytes[at + i]));
        let (size, index, wire_type) = (word(16), word(20), word(24));
        let kind =
            PacketType::from_wire(wire_type).ok_or(ProtocolError::UnexpectedType(wire_type))?;
        let limit = match kind {
            PacketType::ChangeFile => MAX_FILE_NAME,
            PacketType::Video | PacketType::Audio => MAX_PAYLOAD,
        };
        if size > limit {
            return Err(ProtocolError::TooLarge(size));
        }
        // The helper compares the track as an `int`.
        if kind == PacketType::Audio && i32::try_from(index).is_err() {
            return Err(ProtocolError::BadTrack(index));
        }
        Ok(Self {
            pts: long(0),
            dts: long(8),
            size,
            index,
            kind,
            keyframe: bytes[28] != 0,
        })
    }

    /// Check a codec extradata header, which the helper stores by track.
    pub fn check_header(self, tracks: u32) -> Result<Self, ProtocolError> {
        match self.kind {
            PacketType::Video => Ok(self),
            PacketType::Audio if self.index < tracks => Ok(self),
            PacketType::Audio => Err(ProtocolError::BadTrack(self.index)),
            PacketType::ChangeFile => Err(ProtocolError::UnexpectedType(self.kind.to_wire())),
        }
    }
}
