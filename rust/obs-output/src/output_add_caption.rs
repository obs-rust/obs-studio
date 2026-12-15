//! `add_caption()` (`libobs/obs-output-add-caption.c.h`, #6938): the caption
//! insertion the interleaver runs on each video packet it sends, while the
//! track's caption mutex is held.
//!
//! - The codec's carrier and the priority gate ([`begin`]): a packet above
//!   priority 1 takes nothing and the queue stays as it is.
//! - No caption track at the packet's index: the debug line, nothing taken.
//! - HEVC whose payload starts with no Annex B start code
//!   ([`hevc_sei_header`]): the debug line, nothing taken.
//! - Then an SEI: with queued CC bytes, every triplet comes off the queue and
//!   the ones [`cc_keep`] keeps go into one CEA-708 frame (`cc_type` the
//!   triplet's low 2 bits), rendered as one T.35 SEI message; else with a
//!   queued caption text, its frame goes into the SEI and the head node is
//!   popped. A codec with no carrier still takes the caption off the queue.
//! - A carrier: the packet is replaced by a new refcounted one holding the
//!   old payload, then the caption: for AVC the 4-byte start code and the
//!   rendered SEI, for HEVC the 3-byte start code, the 2-byte suffix SEI
//!   header and the rendered SEI past its 1-byte NAL header, for AV1 the
//!   ITU-T T.35 metadata OBU around the SEI's payload.
//! - The SEI is freed; the answer is whether the codec carries captions.
//!
//! The queue, libcaption, the OBU writer and the packet buffer stay in C
//! behind [`AddCaptionFields`]; the order, the decisions and the caption
//! bytes are here. The codec name and the payload come from the encoder,
//! the CC bytes from sources (DeckLink, plugins), the text from
//! `obs_output_output_caption_text*()` (obs-websocket's `SendStreamCaption`
//! included); none of it can make this panic.
//!
//! No intentional differences. With a carrier and nothing queued, the SEI
//! is empty and its render buffer is `bmalloc(0)`, which crashes on purpose
//! in the C and in the adapter alike; no caller gets there (the interleaver
//! calls `add_caption()` only with a text node or CC bytes queued, and both
//! give a non-empty SEI). The HEVC slicing here still never panics.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

pub use crate::output_caption::{Carrier, begin, cc_keep, hevc_sei_header};

/// The 4-byte Annex B start code before the AVC caption SEI (`nal_start`).
pub const NAL_START: [u8; 4] = [0, 0, 0, 1];

/// The steps of `add_caption()` on one output and packet, each call one
/// step.
pub trait AddCaptionFields {
    /// An SEI (`sei_t`), opaque here.
    type Sei: Copy;
    /// A CEA-708 frame (`cea708_t`), opaque here.
    type Cea708: Copy;
    /// `ENABLE_HEVC`.
    fn hevc_enabled(&mut self) -> bool;
    /// The encoder's `info.codec`, without its NUL.
    fn codec(&mut self) -> &[u8];
    /// The packet's `priority`.
    fn priority(&mut self) -> i32;
    /// `output->caption_tracks[out->track_idx]` is set.
    fn has_track(&mut self) -> bool;
    /// The "Caption track ... has not been initialized" debug line.
    fn log_no_track(&mut self);
    /// The packet's payload, `out->size` bytes at `out->data`.
    fn packet_data(&mut self) -> &[u8];
    /// The "Annex-B start code not found" debug line.
    fn log_no_start_code(&mut self);
    /// A new SEI, `sei_init(sei, 0.0)`.
    fn sei_new(&mut self) -> Self::Sei;
    /// The track's CC queue holds bytes (`caption_data.size > 0`).
    fn cc_pending(&mut self) -> bool;
    /// A new popon CEA-708 frame, `cea708_init(cea708, 0)`.
    fn cea708_new(&mut self) -> Self::Cea708;
    /// One triplet off the front of the CC queue.
    fn pop_cc(&mut self) -> [u8; 3];
    /// `cea708_add_cc_data(cea708, 1, cc_type, cc_data)`.
    fn cea708_add(&mut self, cea708: Self::Cea708, cc_type: u8, cc_data: u16);
    /// The frame rendered into a new T.35 SEI message, appended to the SEI;
    /// the frame is freed.
    fn sei_append_cea708(&mut self, sei: Self::Sei, cea708: Self::Cea708);
    /// The track has a caption text node queued (`caption_head`).
    fn text_pending(&mut self) -> bool;
    /// The head text's caption frame into the SEI
    /// (`caption_frame_from_text()`, `sei_from_caption_frame()`).
    fn sei_from_text(&mut self, sei: Self::Sei);
    /// The head text node freed and popped.
    fn pop_text(&mut self);
    /// `sei_render()`: the SEI's bytes.
    fn sei_render(&mut self, sei: Self::Sei) -> Vec<u8>;
    /// The AV1 metadata OBU around the SEI's payload
    /// (`extract_buffer_from_sei()`, `metadata_obu()`); empty when none.
    fn av1_obu(&mut self, sei: Self::Sei) -> Vec<u8>;
    /// The packet replaced by a new refcounted one: the old payload, then
    /// `caption`; the old one released, its other fields kept.
    fn replace_packet(&mut self, caption: &[u8]);
    /// `sei_free()` and the SEI freed.
    fn sei_free(&mut self, sei: Self::Sei);
}

/// `add_caption(output, out)`: whether the packet now carries the caption.
pub fn add_caption<F: AddCaptionFields + ?Sized>(f: &mut F) -> bool {
    let hevc_enabled = f.hevc_enabled();
    let priority = f.priority();
    let plan = begin(f.codec(), hevc_enabled, priority);
    if !plan.takes {
        return false;
    }
    let carrier = plan.carrier;

    if !f.has_track() {
        f.log_no_track();
        return false;
    }

    let mut hevc_header = [0u8; 2];
    if carrier == Carrier::Hevc {
        match hevc_sei_header(f.packet_data()) {
            Some(header) => hevc_header = header,
            None => {
                f.log_no_start_code();
                return false;
            }
        }
    }

    let sei = f.sei_new();

    if f.cc_pending() {
        let cea708 = f.cea708_new();
        while f.cc_pending() {
            let triplet = f.pop_cc();
            if let Some(cc_data) = cc_keep(triplet) {
                let [kind, ..] = triplet;
                f.cea708_add(cea708, kind & 0x3, cc_data);
            }
        }
        f.sei_append_cea708(sei, cea708);
    } else if f.text_pending() {
        f.sei_from_text(sei);
        f.pop_text();
    }

    let caption = match carrier {
        Carrier::Avc => {
            let rendered = f.sei_render(sei);
            Some([NAL_START.as_slice(), &rendered].concat())
        }
        Carrier::Hevc => {
            let rendered = f.sei_render(sei);
            let body = rendered.get(1..).unwrap_or_default();
            Some([NAL_START.get(1..).unwrap_or_default(), &hevc_header, body].concat())
        }
        Carrier::Av1 => Some(f.av1_obu(sei)),
        Carrier::None => None,
    };
    if let Some(caption) = &caption {
        f.replace_packet(caption);
    }

    f.sei_free(sei);
    caption.is_some()
}
