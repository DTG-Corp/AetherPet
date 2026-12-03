//! Payload decompression helpers for gzip and brotli HTTP bodies.

use std::io::Read;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DecompressError {
    #[error("gzip decompression failed: {0}")]
    Gzip(#[from] std::io::Error),
    #[error("brotli decompression failed: {0}")]
    Brotli(String),
}

/// Decompresses an HTTP body according to its `Content-Encoding` header value.
pub fn decompress_payload(
    content_encoding: Option<&str>,
    data: &[u8],
) -> Result<Vec<u8>, DecompressError> {
    if data.is_empty() {
        return Ok(Vec::new());
    }

    let encoding = content_encoding
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    match encoding.as_str() {
        "" | "identity" => Ok(data.to_vec()),
        "gzip" | "x-gzip" => {
            let mut decoder = flate2::read::GzDecoder::new(data);
            let mut out = Vec::new();
            decoder.read_to_end(&mut out)?;
            Ok(out)
        }
        "br" => {
            let mut decoder = brotli::Decompressor::new(data, 4096);
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|e| DecompressError::Brotli(e.to_string()))?;
            Ok(out)
        }
        _ => Ok(data.to_vec()),
    }
}
