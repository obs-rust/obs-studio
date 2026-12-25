//! The file type and the movie box, `ftyp` and `moov`.

use super::{
    Chunk, Codec, Flavor, Kind, MOVIE_TIMESCALE, Movie, Track, Warning, Writer, mul_div,
    sample_entry,
};
use core::mem::MaybeUninit;

/// 8.2.2.1: the identity, 16.16 and 2.30 fixed point.
const UNITY_MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

/// 4.3: writes the `ftyp` box and returns its size.
pub fn file_type(movie: &Movie, fragmented: bool, out: &mut [MaybeUninit<u8>]) -> usize {
    let mut w = Writer::new(out);
    w.boxed(b"ftyp", |w| {
        if movie.flavor == Flavor::Mov {
            w.put(b"qt  ");
            w.u32(0x2014_0200); // YYYYMM00, as the QTFF specification has it
            w.put(b"qt  ");
            return;
        }
        // As in FFmpeg, negative composition offsets need iso4, or iso6 while
        // the file is fragmented.
        let major = match (movie.negative_cts, fragmented) {
            (false, _) => b"isom",
            (true, true) => b"iso6",
            (true, false) => b"iso4",
        };
        w.put(major);
        w.u32(0);
        w.put(major);
        if major != b"isom" {
            w.put(b"isom");
        }
        // iso6 only if needed; "obs1" keeps the size of the box
        w.put(if fragmented && major != b"iso6" {
            b"iso6"
        } else {
            b"obs1"
        });
        w.put(b"iso2");
        if first_video(movie).is_some_and(|track| track.codec == Codec::H264) {
            w.put(b"avc1");
        }
        w.put(b"mp41");
    });
    w.len()
}

/// 8.2.1: writes the contents of the `moov` box, whose header the caller
/// writes, and returns their size and the warnings.
///
/// The `moov` of a fragmented file comes before the samples and has empty
/// tables.
pub fn movie_contents(
    movie: &Movie,
    fragmented: bool,
    out: &mut [MaybeUninit<u8>],
) -> (usize, Vec<Warning>) {
    let mut w = Writer::new(out);
    movie_header(&mut w, movie);
    for track in movie.tracks {
        self::track(&mut w, movie, track, fragmented);
    }
    if fragmented {
        // 8.8.1, 8.8.3
        w.boxed(b"mvex", |w| {
            for id in 1..=movie.tracks.len() as u32 {
                w.full_box(b"trex", 0, 0, |w| w.u32s(&[id, 1, 0, 0, 0]));
            }
        });
    } else if let Some(chapters) = movie.chapters {
        self::track(&mut w, movie, chapters, false);
    }
    w.boxed(b"udta", |w| movie_user_data(w, movie));
    (w.len(), w.warnings)
}

fn first_video<'a>(movie: &Movie<'a>) -> Option<&'a Track<'a>> {
    movie.tracks.iter().find(|track| track.kind == Kind::Video)
}

/// Whether a time needs the 64-bit fields of a version 1 box.
fn needs_u64(movie: &Movie, duration: u64) -> bool {
    duration.max(movie.creation_time) > u32::MAX.into()
}

/// 8.2.2
fn movie_header(w: &mut Writer, movie: &Movie) {
    let duration = first_video(movie).map_or(0, Track::milliseconds);
    let long = needs_u64(movie, duration);
    w.full_box(b"mvhd", long.into(), 0, |w| {
        let time = |w: &mut Writer, value: u64| {
            if long {
                w.u64(value);
            } else {
                w.u32(value as u32);
            }
        };
        time(w, movie.creation_time);
        time(w, movie.creation_time); // modification time
        w.u32(MOVIE_TIMESCALE);
        time(w, duration);

        w.u32(0x0001_0000); // rate 1.0
        w.u16(0x0100); // volume 1.0
        w.put(&[0; 10]);
        w.u32s(&UNITY_MATRIX);
        w.put(&[0; 24]);
        w.u32(movie.next_track_id);
    });
}

/// 8.3.1. The full `moov` leaves out a track without data.
fn track(w: &mut Writer, movie: &Movie, track: &Track, fragmented: bool) {
    if !fragmented && track.chunks.is_empty() {
        return;
    }
    w.boxed(b"trak", |w| {
        track_header(w, movie, track);
        w.boxed(b"edts", |w| edit_list(w, movie, track));
        if let Some(chapters) = movie.chapters
            && track.kind != Kind::Chapters
        {
            // 8.3.3, with the QTFF chapter reference
            w.boxed(b"tref", |w| w.boxed(b"chap", |w| w.u32(chapters.id)));
        }
        w.boxed(b"mdia", |w| {
            media_header(w, movie, track);
            handler(w, movie, Some(track.kind));
            w.boxed(b"minf", |w| {
                media_information_header(w, track);
                if movie.flavor == Flavor::Mov {
                    handler(w, movie, None);
                }
                // 8.7.1, 8.7.2: the data is in this file
                w.boxed(b"dinf", |w| {
                    w.full_box(b"dref", 0, 0, |w| {
                        w.u32(1);
                        w.full_box(b"url ", 0, 1, |_| {});
                    });
                });
                w.boxed(b"stbl", |w| sample_tables(w, movie, track, fragmented));
            });
        });
        w.boxed(b"udta", |w| track_user_data(w, movie, track));
    });
}

/// 8.3.2
fn track_header(w: &mut Writer, movie: &Movie, track: &Track) {
    let duration = track.milliseconds();
    let long = needs_u64(movie, duration);
    let is_audio = track.kind == Kind::Audio;
    // enabled, in the movie
    w.full_box(b"tkhd", long.into(), 0x1 | 0x2, |w| {
        if long {
            w.u64(movie.creation_time);
            w.u64(movie.creation_time);
            w.u32s(&[track.id, 0]);
            w.u64(duration);
        } else {
            let created = movie.creation_time as u32;
            w.u32s(&[created, created, track.id, 0, duration as u32]);
        }
        w.u32s(&[0, 0]);
        w.u16(0); // layer
        w.u16(is_audio.into()); // alternate group
        w.u16(if is_audio { 0x100 } else { 0 }); // volume
        w.u16(0);
        w.u32s(&UNITY_MATRIX);
        // 16.16 fixed point
        let (width, height) = if is_audio {
            (0, 0)
        } else {
            (track.picture.width << 16, track.picture.height << 16)
        };
        w.u32s(&[width, height]);
    });
}

/// 8.6.6
fn edit_list(w: &mut Writer, movie: &Movie, track: &Track) {
    let mut duration = track.milliseconds();
    let delay = match track.kind {
        // the delay of reordered frames
        Kind::Video if !movie.negative_cts => mul_div(
            track.first_offset as u64,
            track.timescale,
            track.timebase_den,
        ),
        // the priming samples of the encoder
        Kind::Audio if track.first_pts < 0 => {
            let delay = mul_div(
                track.first_pts.unsigned_abs(),
                track.timescale,
                track.timebase_den,
            );
            duration = duration.wrapping_sub(mul_div(delay, MOVIE_TIMESCALE, track.timescale));
            delay
        }
        _ => 0,
    };
    w.full_box(b"elst", 0, 0, |w| {
        w.u32(1);
        w.u32(duration as u32); // in the movie's timescale
        w.u32(delay as u32); // in the track's timescale
        w.u32(1 << 16); // rate
    });
}

/// 8.4.2
fn media_header(w: &mut Writer, movie: &Movie, track: &Track) {
    let duration = track.scaled(track.duration);
    let long = needs_u64(movie, duration);
    if long && movie.flavor == Flavor::Mov {
        w.warnings.push(Warning::DurationTooLarge);
    }
    w.full_box(b"mdhd", long.into(), 0, |w| {
        if long {
            w.u64(movie.creation_time);
            w.u64(movie.creation_time);
            w.u32(track.timescale);
            // As in the C, which cuts the duration (#7875).
            w.u64((duration as u32).into());
        } else {
            let created = movie.creation_time as u32;
            w.u32s(&[created, created, track.timescale, duration as u32]);
        }
        // undefined language
        w.u16(match movie.flavor {
            Flavor::Mov => 32767,
            Flavor::Mp4 => 21956,
        });
        w.u16(0);
    });
}

/// 8.4.3. `None` is QTFF's handler of the data reference.
fn handler(w: &mut Writer, movie: &Movie, kind: Option<Kind>) {
    let (handler_type, name): (_, &[u8]) = match kind {
        None => (b"url ", b"OBS Data Handler"),
        Some(Kind::Video) => (b"vide", b"OBS Video Handler"),
        Some(Kind::Chapters) => (b"text", b"OBS Chapter Handler"),
        Some(Kind::Audio) => (b"soun", b"OBS Audio Handler"),
    };
    w.full_box(b"hdlr", 0, 0, |w| {
        match (movie.flavor, kind) {
            (Flavor::Mp4, _) => w.u32(0),
            (Flavor::Mov, None) => w.put(b"dhlr"),
            (Flavor::Mov, Some(_)) => w.put(b"mhlr"),
        }
        w.put(handler_type);
        w.put(&[0; 12]);
        if movie.flavor == Flavor::Mov {
            w.u8(name.len() as u8); // a Pascal string
            w.put(name);
        } else {
            w.put(name);
            w.u8(0);
        }
    });
}

/// 12.1.2, 12.2.2, and QTFF's `gmhd` for text
fn media_information_header(w: &mut Writer, track: &Track) {
    match track.kind {
        Kind::Video => w.full_box(b"vmhd", 0, 1, |w| w.put(&[0; 8])),
        Kind::Audio => w.full_box(b"smhd", 0, 0, |w| w.put(&[0; 4])),
        Kind::Chapters => w.boxed(b"gmhd", |w| {
            // graphics mode, colors, balance
            w.full_box(b"gmin", 0, 0, |w| {
                w.u16s(&[0x40, 0x8000, 0x8000, 0x8000, 0, 0]);
            });
            w.boxed(b"text", |w| {
                // an identity matrix that is not in fixed point
                w.u16(1);
                w.u32s(&[0, 0, 0, 1, 0, 0, 0, 0x4000]);
                w.u16(0);
            });
        }),
    }
}

/// 8.5.1
fn sample_tables(w: &mut Writer, movie: &Movie, track: &Track, fragmented: bool) {
    sample_entry::sample_description(w, movie, track);
    if fragmented {
        w.full_box(b"stts", 0, 0, |w| w.u32(0));
        w.full_box(b"stsc", 0, 0, |w| w.u32(0));
        w.full_box(b"stsz", 0, 0, |w| w.u32s(&[0, 0]));
        w.full_box(b"stco", 0, 0, |w| w.u32(0));
        return;
    }

    // 8.6.1.2
    w.full_box(b"stts", 0, 0, |w| {
        w.u32(track.deltas.len() as u32);
        for run in track.deltas {
            let delta = mul_div(run.delta.into(), track.timescale, track.timebase_den);
            pair(w, run.count, delta as u32);
        }
    });
    // 8.6.2: every ProRes sample is a sync sample
    if track.kind == Kind::Video && track.codec != Codec::ProRes && !track.sync_samples.is_empty() {
        w.full_box(b"stss", 0, 0, |w| {
            w.u32(track.sync_samples.len() as u32);
            w.u32s(track.sync_samples);
        });
    }
    // 8.6.1.3
    if track.needs_ctts {
        w.full_box(b"ctts", movie.negative_cts.into(), 0, |w| {
            w.u32(track.offsets.len() as u32);
            for run in track.offsets {
                pair(w, run.count, track.scaled_offset(run.offset));
            }
        });
    }
    samples_to_chunks(w, track.chunks);
    sample_sizes(w, track);
    chunk_offsets(w, track.chunks);

    // Decoders of AAC and Opus need samples before the one they start at.
    match track.codec {
        Codec::Aac => {
            roll_group(w, -1);
            // 8.9.2
            w.full_box(b"sbgp", 0, 0, |w| {
                w.put(b"roll");
                w.u32s(&[1, track.samples as u32, 1]);
            });
        }
        Codec::Opus => {
            let preroll = opus_preroll(track);
            roll_group(w, preroll.wrapping_neg() as i16);
            w.full_box(b"sbgp", 0, 0, |w| {
                w.put(b"roll");
                let rest = (track.samples as u32).wrapping_sub(preroll.into());
                w.u32s(&[2, preroll.into(), 0, rest, 1]);
            });
        }
        _ => {}
    }
}

/// Two fields in one step: the tables have an entry for each sample at worst.
fn pair(w: &mut Writer, first: u32, second: u32) {
    w.u64(u64::from(first) << 32 | u64::from(second));
}

/// 8.7.4. Chunks with as many samples as the one before share its entry.
fn samples_to_chunks(w: &mut Writer, chunks: &[Chunk]) {
    let runs = || {
        let mut before = None;
        (1u32..).zip(chunks).filter(move |(_, chunk)| {
            let is_new = before != Some(chunk.samples);
            before = Some(chunk.samples);
            is_new
        })
    };
    w.full_box(b"stsc", 0, 0, |w| {
        w.u32(runs().count() as u32);
        for (first_chunk, chunk) in runs() {
            pair(w, first_chunk, chunk.samples);
            w.u32(1); // sample description
        }
    });
}

/// 8.7.3
fn sample_sizes(w: &mut Writer, track: &Track) {
    if track.samples > u32::MAX.into() {
        w.warnings.push(Warning::TooManySamples(track.id));
    }
    w.full_box(b"stsz", 0, 0, |w| {
        if track.sample_size != 0 {
            w.u32s(&[track.sample_size, track.samples as u32]);
        } else {
            w.u32s(&[0, track.sample_sizes.len() as u32]);
            w.u32s(track.sample_sizes);
        }
    });
}

/// 8.7.5
fn chunk_offsets(w: &mut Writer, chunks: &[Chunk]) {
    let long = chunks
        .last()
        .is_some_and(|chunk| chunk.offset > u32::MAX.into());
    w.full_box(if long { b"co64" } else { b"stco" }, 0, 0, |w| {
        w.u32(chunks.len() as u32);
        for chunk in chunks {
            if long {
                w.u64(chunk.offset);
            } else {
                w.u32(chunk.offset as u32);
            }
        }
    });
}

/// 8.9.3 with the `AudioRollRecoveryEntry` of 10.1
fn roll_group(w: &mut Writer, distance: i16) {
    w.full_box(b"sgpd", 1, 0, |w| {
        w.put(b"roll");
        w.u32s(&[2, 1]); // the size of an entry, and their number
        w.u16(distance as u16);
    });
}

/// How many samples have the 80 ms that Opus needs, usually 4.
fn opus_preroll(track: &Track) -> u16 {
    let mut remaining = 3840i64;
    let mut count = 0u16;
    for run in track.deltas {
        for _ in 0..run.count {
            if remaining <= 0 {
                return count;
            }
            remaining -= i64::from(run.delta);
            count = count.wrapping_add(1);
        }
    }
    count
}

/// 8.10.1, with QTFF's user data atoms
fn track_user_data(w: &mut Writer, movie: &Movie, track: &Track) {
    if let Some(name) = track.name {
        w.boxed(b"name", |w| w.put(name));
    }
    if movie.write_encoder_info {
        // as in the C, the ID depends on the name
        if let (Some(_), Some(id)) = (track.name, track.encoder_id) {
            w.boxed(b"\xa9enc", |w| w.put(id));
        }
        if let Some(settings) = track.settings {
            w.boxed(b"json", |w| w.put(settings));
        }
    }
}

/// 8.10.1. The metadata is QTFF's and so inside `udta`, not directly in `moov`.
fn movie_user_data(w: &mut Writer, movie: &Movie) {
    if movie.flavor == Flavor::Mov && !movie.use_mdta {
        w.boxed(b"\xa9swr", |w| {
            let len = movie.tool.len() as u16;
            w.u16(len);
            w.put(b"\x55\xc4"); // undefined language
            w.put(&movie.tool[..len.into()]);
        });
        return;
    }
    // 8.11.1
    w.full_box(b"meta", 0, 0, |w| {
        if movie.use_mdta {
            w.full_box(b"hdlr", 0, 0, |w| {
                w.put(b"\0\0\0\0mdta");
                w.put(&[0; 13]);
            });
            // keys and values, joined by an index that starts at 1
            w.full_box(b"keys", 0, 0, |w| {
                w.u32(1);
                w.boxed(b"mdta", |w| w.put(b"tool"));
            });
            w.boxed(b"ilst", |w| {
                w.boxed(&1u32.to_be_bytes(), |w| utf8_data(w, movie.tool));
            });
        } else {
            w.full_box(b"hdlr", 0, 0, |w| {
                w.put(b"\0\0\0\0mdirappl");
                w.put(&[0; 9]);
            });
            w.boxed(b"ilst", |w| {
                w.boxed(b"\xa9too", |w| utf8_data(w, movie.tool));
            });
        }
    });
}

/// QTFF's data atom
fn utf8_data(w: &mut Writer, text: &[u8]) {
    w.boxed(b"data", |w| {
        w.u32s(&[1, 0]); // UTF-8, default locale
        w.put(text);
    });
}
