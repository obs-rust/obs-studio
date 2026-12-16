//! Pixel format sizing, SDR/HDR color metadata, PCIe bandwidth budgets, and
//! adaptive Copy-Engine RGBA vs. NV12/P010 pre-conversion policy (#6894).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum OffloadPixelFormat {
    #[default]
    Rgba8 = 0,
    Bgra8 = 1,
    Rgba16f = 2,
    R10g10b10a2 = 3,
    Nv12 = 4,
    P010 = 5,
}

impl OffloadPixelFormat {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Rgba8),
            1 => Some(Self::Bgra8),
            2 => Some(Self::Rgba16f),
            3 => Some(Self::R10g10b10a2),
            4 => Some(Self::Nv12),
            5 => Some(Self::P010),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rgba8 => "RGBA8",
            Self::Bgra8 => "BGRA8",
            Self::Rgba16f => "RGBA16F",
            Self::R10g10b10a2 => "R10G10B10A2",
            Self::Nv12 => "NV12",
            Self::P010 => "P010",
        }
    }

    pub const fn bytes_per_pixel_x2(self) -> u64 {
        match self {
            Self::Rgba8 | Self::Bgra8 | Self::R10g10b10a2 => 8,
            Self::Rgba16f => 16,
            Self::Nv12 => 3,
            Self::P010 => 6,
        }
    }

    pub const fn is_hdr(self) -> bool {
        matches!(self, Self::Rgba16f | Self::R10g10b10a2 | Self::P010)
    }

    pub const fn is_yuv(self) -> bool {
        matches!(self, Self::Nv12 | Self::P010)
    }

    pub const fn frame_bytes(self, width: u32, height: u32) -> u64 {
        let pixels = (width as u64).saturating_mul(height as u64);
        pixels.saturating_mul(self.bytes_per_pixel_x2()) / 2
    }

    pub fn estimated_mb_s(self, width: u32, height: u32, fps: f64) -> f64 {
        if fps <= 0.0 || !fps.is_finite() {
            return 0.0;
        }
        (self.frame_bytes(width, height) as f64 * fps) / 1_000_000.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum ColorSpace {
    #[default]
    Bt709 = 0,
    Bt2020 = 1,
    Srgb = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum ColorTransfer {
    #[default]
    Srgb = 0,
    Pq = 1,
    Hlg = 2,
    Linear = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum ColorRange {
    #[default]
    Partial = 0,
    Full = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ColorMetadata {
    pub space: ColorSpace,
    pub transfer: ColorTransfer,
    pub range: ColorRange,
    pub max_cll_nits: u16,
    pub max_fall_nits: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcieLinkSpec {
    pub generation: u8,
    pub lanes: u8,
    pub chipset_dmi: bool,
}

impl Default for PcieLinkSpec {
    fn default() -> Self {
        Self {
            generation: 4,
            lanes: 4,
            chipset_dmi: false,
        }
    }
}

impl PcieLinkSpec {
    /// Effective unidirectional payload bandwidth in MB/s (~83% efficiency
    /// after 128b/130b and TLP framing overhead, matching #6894).
    pub fn usable_mb_s(self) -> f64 {
        let per_lane_mb_s = match self.generation {
            1 => 200.0,
            2 => 400.0,
            3 => 825.0,
            4 => 1656.25,
            5 => 3312.5,
            6.. => 6625.0,
            _ => 825.0,
        };
        let effective_lanes = if self.chipset_dmi {
            self.lanes.clamp(1, 4)
        } else {
            self.lanes.clamp(1, 16)
        };
        per_lane_mb_s * f64::from(effective_lanes)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum FormatPolicyMode {
    #[default]
    Auto = 0,
    ForceCopyEngineRaw = 1,
    ForcePreConvertYuv = 2,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PolicyInputs {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub hdr: bool,
    pub gpu_a_sm_percent: u8,
    pub link: PcieLinkSpec,
    pub mode: FormatPolicyMode,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormatDecision {
    pub transfer_format: OffloadPixelFormat,
    pub pre_convert_on_gpu_a: bool,
    pub estimated_mb_s: f64,
    pub link_utilization_percent: f64,
}

/// Select between Copy-Engine raw RGB transfer (zero GPU A SM contention) and
/// GPU A NV12/P010 pre-conversion (62.5% lower PCIe/DRAM bandwidth).
pub fn select_transfer_format(inputs: PolicyInputs) -> FormatDecision {
    let raw_fmt = if inputs.hdr {
        OffloadPixelFormat::Rgba16f
    } else {
        OffloadPixelFormat::Rgba8
    };
    let yuv_fmt = if inputs.hdr {
        OffloadPixelFormat::P010
    } else {
        OffloadPixelFormat::Nv12
    };
    let usable = inputs.link.usable_mb_s().max(1.0);
    let raw_mb_s = raw_fmt.estimated_mb_s(inputs.width, inputs.height, inputs.fps);
    let yuv_mb_s = yuv_fmt.estimated_mb_s(inputs.width, inputs.height, inputs.fps);
    let raw_util_pct = (raw_mb_s / usable) * 100.0;

    let use_pre_convert = match inputs.mode {
        FormatPolicyMode::ForceCopyEngineRaw => false,
        FormatPolicyMode::ForcePreConvertYuv => true,
        FormatPolicyMode::Auto => {
            let max_raw_pct = if inputs.gpu_a_sm_percent >= 90 {
                75.0
            } else if inputs.link.chipset_dmi {
                45.0
            } else {
                55.0
            };
            raw_util_pct > max_raw_pct
        }
    };

    if use_pre_convert {
        FormatDecision {
            transfer_format: yuv_fmt,
            pre_convert_on_gpu_a: true,
            estimated_mb_s: yuv_mb_s,
            link_utilization_percent: (yuv_mb_s / usable) * 100.0,
        }
    } else {
        FormatDecision {
            transfer_format: raw_fmt,
            pre_convert_on_gpu_a: false,
            estimated_mb_s: raw_mb_s,
            link_utilization_percent: raw_util_pct,
        }
    }
}
