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
    /// The header's bytes on the pipe. Stub (RED).
    #[must_use]
    pub fn encode(&self) -> [u8; INFO_SIZE] {
        [0; INFO_SIZE]
    }

    /// Check and decode the bytes of one header. Stub (RED).
    pub fn decode(_bytes: &[u8; INFO_SIZE]) -> Result<Self, ProtocolError> {
        Err(
            PacketType::from_wire(u32::MAX).map_or(ProtocolError::CutOff, |kind| {
                ProtocolError::UnexpectedType(kind.to_wire())
            }),
        )
    }
}
