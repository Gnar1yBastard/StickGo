//! Reads the container structure straight from the bytes: what the file really
//! is, whether it is animated and whether it was cut short. ffmpeg cannot be
//! trusted with this: it calls MKV `matroska,webm` and decodes a truncated WEBM
//! with exit code 0.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// EBML with DocType `webm`.
    Webm,
    /// EBML with any other DocType.
    Matroska,
    Png,
    Apng,
    Webp,
    AnimatedWebp,
    Jpeg,
    Gif,
    Mp4,
    Unknown,
}

pub struct Container {
    pub format: Format,
    /// The structure ends before the sizes it declares.
    pub truncated: bool,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Self::Webm => "WEBM",
            Self::Matroska => "MKV",
            Self::Png => "PNG",
            Self::Apng => "APNG",
            Self::Webp => "WEBP",
            Self::AnimatedWebp => "анимированный WEBP",
            Self::Jpeg => "JPEG",
            Self::Gif => "GIF",
            Self::Mp4 => "MP4/MOV",
            Self::Unknown => "неизвестный формат",
        }
    }

    /// ffmpeg demuxer to force, so that the file name plays no part in probing.
    pub fn demuxer(self) -> Option<&'static str> {
        match self {
            Self::Webm | Self::Matroska => Some("matroska"),
            Self::Png => Some("png_pipe"),
            Self::Apng => Some("apng"),
            Self::Webp => Some("webp_pipe"),
            Self::Jpeg => Some("jpeg_pipe"),
            Self::Gif => Some("gif"),
            Self::Mp4 => Some("mov"),
            Self::AnimatedWebp => Some("webp_anim"),
            Self::Unknown => None,
        }
    }
}

pub fn inspect(data: &[u8]) -> Container {
    if data.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        ebml(data)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(data)
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        webp(data)
    } else {
        let format = if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Format::Jpeg
        } else if data.starts_with(b"GIF8") {
            Format::Gif
        } else if data.get(4..8) == Some(b"ftyp") {
            Format::Mp4
        } else {
            Format::Unknown
        };
        Container {
            format,
            truncated: false,
        }
    }
}

fn png(data: &[u8]) -> Container {
    let (mut pos, mut animated, mut ended) = (8usize, false, false);
    // Chunk: length, type, data, CRC.
    while let Some(head) = data.get(pos..pos + 8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let Some(end) = pos.checked_add(12 + len).filter(|&e| e <= data.len()) else {
            break;
        };
        animated |= &head[4..8] == b"acTL";
        if &head[4..8] == b"IEND" {
            ended = true;
            break;
        }
        pos = end;
    }
    let format = if animated { Format::Apng } else { Format::Png };
    Container {
        format,
        truncated: !ended,
    }
}

fn webp(data: &[u8]) -> Container {
    let le = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
    let declared = le(&data[4..8]).saturating_add(8);
    let mut truncated = declared > data.len();
    let end = declared.min(data.len());
    let (mut pos, mut animated) = (12usize, false);
    while pos + 8 <= end {
        let kind = &data[pos..pos + 4];
        let len = le(&data[pos + 4..pos + 8]);
        animated |= kind == b"ANIM" || kind == b"ANMF";
        // Bit 1 of the VP8X flags announces an animation.
        animated |= kind == b"VP8X" && data.get(pos + 8).is_some_and(|f| f & 0x02 != 0);
        let next = (pos + 8).saturating_add(len);
        if next > end {
            truncated = true;
            break;
        }
        pos = next + (len & 1);
    }
    let format = if animated {
        Format::AnimatedWebp
    } else {
        Format::Webp
    };
    Container { format, truncated }
}

/// An EBML variable-size integer at `pos`: (value, length, all value bits set).
fn vint(data: &[u8], pos: usize, keep_marker: bool) -> Option<(u64, usize, bool)> {
    let first = *data.get(pos)?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 {
        return None;
    }
    let bytes = data.get(pos..pos + len)?;
    let marker = 0x80u8 >> (len - 1);
    let mut value = u64::from(if keep_marker { first } else { first ^ marker });
    let mut all_ones = first ^ marker == marker.wrapping_sub(1);
    for &b in &bytes[1..] {
        value = value << 8 | u64::from(b);
        all_ones &= b == 0xFF;
    }
    Some((value, len, all_ones))
}

/// Element at `pos`: (id, start of its body, body size or `None` if unknown).
fn element(data: &[u8], pos: usize) -> Option<(u64, usize, Option<u64>)> {
    let (id, id_len, _) = vint(data, pos, true)?;
    let (size, size_len, unknown) = vint(data, pos + id_len, false)?;
    Some((id, pos + id_len + size_len, (!unknown).then_some(size)))
}

fn body_end(data: &[u8], start: usize, size: u64) -> Option<usize> {
    let end = usize::try_from(size).ok()?.checked_add(start)?;
    (end <= data.len()).then_some(end)
}

fn ebml(data: &[u8]) -> Container {
    const DOC_TYPE: u64 = 0x4282;
    const SEGMENT: u64 = 0x1853_8067;
    const CLUSTER: u64 = 0x1F43_B675;

    let broken = |format| Container {
        format,
        truncated: true,
    };
    let Some((_, start, Some(size))) = element(data, 0) else {
        return broken(Format::Matroska);
    };
    let Some(header_end) = body_end(data, start, size) else {
        return broken(Format::Matroska);
    };

    // The DocType defaults to "matroska" when the element is absent.
    let mut format = Format::Matroska;
    let mut pos = start;
    while pos < header_end {
        let Some((id, start, Some(size))) = element(data, pos) else {
            break;
        };
        let Some(end) = body_end(data, start, size) else {
            break;
        };
        if id == DOC_TYPE {
            let doc = &data[start..end];
            let len = doc.iter().position(|&b| b == 0).unwrap_or(doc.len());
            if &doc[..len] == b"webm" {
                format = Format::Webm;
            }
        }
        pos = end;
    }

    // Every element of the segment must fit into the file. A segment or cluster
    // of unknown size (live recording) is walked child by child instead.
    let mut pos = header_end;
    let mut segment_end = None;
    let mut clusters = 0;
    while pos < segment_end.unwrap_or(data.len()) {
        let Some((id, start, size)) = element(data, pos) else {
            return broken(format);
        };
        match size {
            Some(size) => {
                let Some(end) = body_end(data, start, size) else {
                    return broken(format);
                };
                if id == SEGMENT {
                    segment_end = Some(end);
                    pos = start;
                } else {
                    clusters += usize::from(id == CLUSTER);
                    pos = end;
                }
            }
            None if id == SEGMENT || id == CLUSTER => {
                clusters += usize::from(id == CLUSTER);
                pos = start;
            }
            None => return broken(format),
        }
    }
    Container {
        format,
        truncated: clusters == 0,
    }
}
