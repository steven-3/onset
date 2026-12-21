use inflect_core::InflectError;
use std::fmt;
use std::io::{self, Read, Write};

/// Default maximum payload length accepted by [`read_frame`] and [`write_frame`].
pub const DEFAULT_MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

/// Failure reading or writing a length-prefixed binary frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    /// Stream reached EOF after the start of a length header or before the payload completed.
    UnexpectedEof,
    /// Frame length exceeded the configured ceiling.
    Oversized { len: usize, max: usize },
    /// Underlying I/O failure.
    Io(io::ErrorKind, String),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof => f.write_str("unexpected end of stream inside binary frame"),
            Self::Oversized { len, max } => {
                write!(f, "binary frame length {len} exceeds maximum {max} bytes")
            }
            Self::Io(kind, msg) => write!(f, "frame i/o error ({kind:?}): {msg}"),
        }
    }
}

impl std::error::Error for FrameError {}

impl From<io::Error> for FrameError {
    fn from(err: io::Error) -> Self {
        if err.kind() == io::ErrorKind::UnexpectedEof {
            Self::UnexpectedEof
        } else {
            Self::Io(err.kind(), err.to_string())
        }
    }
}

impl From<FrameError> for InflectError {
    fn from(err: FrameError) -> Self {
        InflectError::Stt(err.to_string())
    }
}

/// Read one `[u32 LE len][payload]` frame.
///
/// Returns `Ok(None)` only on clean EOF at a frame boundary. Truncated headers, truncated
/// payloads, and lengths above `max_frame_bytes` fail without allocating oversized buffers.
pub fn read_frame(
    reader: &mut impl Read,
    max_frame_bytes: usize,
) -> Result<Option<Vec<u8>>, FrameError> {
    let mut header = [0u8; 4];
    let mut filled = 0usize;
    while filled < header.len() {
        match reader.read(&mut header[filled..]) {
            Ok(0) => {
                if filled == 0 {
                    return Ok(None);
                }
                return Err(FrameError::UnexpectedEof);
            }
            Ok(n) => filled += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err.into()),
        }
    }

    let len = u32::from_le_bytes(header) as usize;
    if len > max_frame_bytes {
        return Err(FrameError::Oversized {
            len,
            max: max_frame_bytes,
        });
    }

    let mut payload = vec![0u8; len];
    let mut offset = 0usize;
    while offset < len {
        match reader.read(&mut payload[offset..]) {
            Ok(0) => return Err(FrameError::UnexpectedEof),
            Ok(n) => offset += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err.into()),
        }
    }
    Ok(Some(payload))
}

/// Write one `[u32 LE len][payload]` frame and flush the writer.
pub fn write_frame(
    writer: &mut impl Write,
    payload: &[u8],
    max_frame_bytes: usize,
) -> Result<(), FrameError> {
    write_frame_parts(writer, &[payload], max_frame_bytes)
}

/// Write one `[u32 LE len][part0][part1]...` frame without concatenating parts in memory.
pub fn write_frame_parts(
    writer: &mut impl Write,
    parts: &[&[u8]],
    max_frame_bytes: usize,
) -> Result<(), FrameError> {
    let mut total = 0usize;
    for part in parts {
        total = total.checked_add(part.len()).ok_or(FrameError::Oversized {
            len: usize::MAX,
            max: max_frame_bytes,
        })?;
    }
    let len_u32 = validate_len(total, max_frame_bytes)?;
    writer.write_all(&len_u32.to_le_bytes())?;
    for part in parts {
        writer.write_all(part)?;
    }
    writer.flush()?;
    Ok(())
}

/// Write one `[u32 LE len][prefix][samples as LE f32]` frame using a small stack buffer.
pub fn write_frame_with_f32_le(
    writer: &mut impl Write,
    prefix: &[u8],
    samples: &[f32],
    max_frame_bytes: usize,
) -> Result<(), FrameError> {
    let audio_bytes = samples.len().checked_mul(4).ok_or(FrameError::Oversized {
        len: usize::MAX,
        max: max_frame_bytes,
    })?;
    let total = prefix
        .len()
        .checked_add(audio_bytes)
        .ok_or(FrameError::Oversized {
            len: usize::MAX,
            max: max_frame_bytes,
        })?;
    let len_u32 = validate_len(total, max_frame_bytes)?;

    writer.write_all(&len_u32.to_le_bytes())?;
    writer.write_all(prefix)?;

    const CHUNK_SAMPLES: usize = 1024;
    let mut buf = [0u8; CHUNK_SAMPLES * 4];
    for chunk in samples.chunks(CHUNK_SAMPLES) {
        let byte_len = chunk.len() * 4;
        for (idx, sample) in chunk.iter().enumerate() {
            let off = idx * 4;
            buf[off..off + 4].copy_from_slice(&sample.to_le_bytes());
        }
        writer.write_all(&buf[..byte_len])?;
    }
    writer.flush()?;
    Ok(())
}

fn validate_len(len: usize, max_frame_bytes: usize) -> Result<u32, FrameError> {
    if len > max_frame_bytes {
        return Err(FrameError::Oversized {
            len,
            max: max_frame_bytes,
        });
    }
    u32::try_from(len).map_err(|_| FrameError::Oversized {
        len,
        max: max_frame_bytes,
    })
}
