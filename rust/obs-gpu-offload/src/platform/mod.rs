//! Sole OS boundary for `obs-gpu-offload` (#6894).

use crate::ring::TransportKind;

/// Preferred cross-adapter transports for the host OS in priority order.
///
/// Apple Silicon macOS is UMA with dedicated `AppleAVE`, so GPU-split PCIe
/// offload is explicitly out of scope and returns an empty slice.
pub fn default_transport_candidates() -> &'static [TransportKind] {
    host_transport_candidates()
}

/// Whether the host OS supports cross-adapter PCIe offload at all.
pub fn host_supports_pcie_offload() -> bool {
    !default_transport_candidates().is_empty()
}

cfg_select! {
    windows => {
        fn host_transport_candidates() -> &'static [TransportKind] {
            &[
                TransportKind::D3d12CrossAdapter,
                TransportKind::D3d11AsyncStaging,
            ]
        }
    }
    target_os = "linux" => {
        fn host_transport_candidates() -> &'static [TransportKind] {
            &[
                TransportKind::DmabufPrimeP2p,
                TransportKind::DmabufPrimeSysmem,
                TransportKind::VulkanHostStaging,
            ]
        }
    }
    _ => {
        fn host_transport_candidates() -> &'static [TransportKind] {
            &[]
        }
    }
}
