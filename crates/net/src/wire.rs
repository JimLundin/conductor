use iroh::endpoint::{ReadExactError, RecvStream, SendStream, WriteError};

const HEADER_LEN: usize = 4;

pub const MAX_FRAME_LEN: usize = 16 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum WireError {
    #[error("stream read failed: {0}")]
    Read(#[from] ReadExactError),
    #[error("stream write failed: {0}")]
    Write(#[from] WriteError),
    #[error("frame of {length} bytes exceeds the {limit}-byte limit")]
    TooLarge { length: usize, limit: usize },
}

pub async fn write(
    send: &mut SendStream,
    body: &[u8],
) -> Result<(), WireError> {
    send.write_all(&header(body.len())?).await?;
    Ok(send.write_all(body).await?)
}

pub async fn read(
    recv: &mut RecvStream,
    limit: usize,
) -> Result<Option<Vec<u8>>, WireError> {
    let mut header = [0u8; HEADER_LEN];
    match recv.read_exact(&mut header).await {
        Ok(()) => {}
        Err(ReadExactError::FinishedEarly(0)) => return Ok(None),
        Err(err) => return Err(err.into()),
    }
    let mut body =
        std::iter::repeat_n(0u8, body_len(header, limit)?).collect::<Vec<u8>>();
    recv.read_exact(&mut body).await?;
    Ok(Some(body))
}

fn header(length: usize) -> Result<[u8; HEADER_LEN], WireError> {
    u32::try_from(length)
        .ok()
        .filter(|_| length <= MAX_FRAME_LEN)
        .map(u32::to_be_bytes)
        .ok_or(WireError::TooLarge {
            length,
            limit: MAX_FRAME_LEN,
        })
}

fn body_len(
    header: [u8; HEADER_LEN],
    bound: usize,
) -> Result<usize, WireError> {
    let limit = bound.min(MAX_FRAME_LEN);
    let length =
        usize::try_from(u32::from_be_bytes(header)).unwrap_or(usize::MAX);
    if length > limit {
        return Err(WireError::TooLarge { length, limit });
    }
    Ok(length)
}

#[cfg(test)]
mod tests;
