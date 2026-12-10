use serde::{Serialize, de::DeserializeOwned};
use std::io::{self, ErrorKind};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

/// Maximum UTF-8 bytes before the newline.
pub const MAX_FRAME: usize = 512 * 1024;

/// Read exactly one bounded frame. Preserve partial bytes if a select cancels the read.
pub async fn read_frame<R: AsyncBufRead + Unpin, T: DeserializeOwned>(
    reader: &mut R,
    buffer: &mut Vec<u8>,
) -> io::Result<Option<T>> {
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            return if buffer.is_empty() {
                Ok(None)
            } else {
                Err(ErrorKind::UnexpectedEof.into())
            };
        }
        let end = chunk.iter().position(|&b| b == b'\n');
        let len = end.unwrap_or(chunk.len());
        if len + buffer.len() > MAX_FRAME {
            return Err(io::Error::new(ErrorKind::InvalidData, "frame too large"));
        }
        buffer.extend_from_slice(&chunk[..len]);
        reader.consume(len + usize::from(end.is_some()));
        if end.is_some() {
            let parsed = serde_json::from_slice(buffer);
            buffer.clear();
            return parsed
                .map(Some)
                .map_err(|_| io::Error::new(ErrorKind::InvalidData, "invalid frame"));
        }
    }
}

/// Flush a single NDJSON message. Only one writer may own each transport.
pub async fn write_frame<W: AsyncWrite + Unpin, T: Serialize>(
    writer: &mut W,
    value: &T,
) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(value)?;
    if bytes.len() > MAX_FRAME {
        return Err(io::Error::new(ErrorKind::InvalidData, "frame too large"));
    }
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await
}
