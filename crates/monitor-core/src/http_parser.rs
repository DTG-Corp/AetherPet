//! HTTP/1.1 & HTTP/2 framing, chunked transfer decoding, and header extraction.

use std::collections::HashMap;

/// Parsed HTTP/1.1 request head and optional initial body slice.
#[derive(Debug, Clone)]
pub struct ParsedHttpRequest {
    pub method: String,
    pub path: String,
    pub host: Option<String>,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

/// Parsed HTTP/1.1 response head and optional initial body slice.
#[derive(Debug, Clone)]
pub struct ParsedHttpResponse {
    pub status_code: u16,
    pub headers: HashMap<String, String>,
    pub is_chunked: bool,
    pub is_sse: bool,
    pub content_encoding: Option<String>,
    pub body_remainder: Vec<u8>,
}

/// Attempts to parse an HTTP/1.1 request from `buf`. Returns `None` if headers are incomplete.
pub fn try_parse_http1_request(buf: &[u8]) -> Option<ParsedHttpRequest> {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut headers);
    let status = req.parse(buf).ok()?;
    let header_len = match status {
        httparse::Status::Complete(len) => len,
        httparse::Status::Partial => return None,
    };

    let method = req.method?.to_string();
    let path = req.path?.to_string();
    let mut header_map = HashMap::new();
    let mut host = None;
    for h in req.headers.iter() {
        let name = h.name.to_ascii_lowercase();
        let val = String::from_utf8_lossy(h.value).trim().to_string();
        if name == "host" {
            host = Some(val.clone());
        }
        header_map.insert(name, val);
    }

    Some(ParsedHttpRequest {
        method,
        path,
        host,
        headers: header_map,
        body: buf[header_len..].to_vec(),
    })
}

/// Attempts to parse an HTTP/1.1 response from `buf`. Returns `None` if headers are incomplete.
pub fn try_parse_http1_response(buf: &[u8]) -> Option<ParsedHttpResponse> {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut res = httparse::Response::new(&mut headers);
    let status = res.parse(buf).ok()?;
    let header_len = match status {
        httparse::Status::Complete(len) => len,
        httparse::Status::Partial => return None,
    };

    let status_code = res.code?;
    let mut header_map = HashMap::new();
    for h in res.headers.iter() {
        let name = h.name.to_ascii_lowercase();
        let val = String::from_utf8_lossy(h.value).trim().to_string();
        header_map.insert(name, val);
    }

    let is_chunked = header_map
        .get("transfer-encoding")
        .map(|v| v.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false);
    let is_sse = header_map
        .get("content-type")
        .map(|v| v.to_ascii_lowercase().contains("text/event-stream"))
        .unwrap_or(false);
    let content_encoding = header_map.get("content-encoding").cloned();

    Some(ParsedHttpResponse {
        status_code,
        headers: header_map,
        is_chunked,
        is_sse,
        content_encoding,
        body_remainder: buf[header_len..].to_vec(),
    })
}

/// Incremental decoder for `Transfer-Encoding: chunked` HTTP/1.1 bodies.
#[derive(Debug, Default)]
pub struct ChunkedDecoder {
    buffer: Vec<u8>,
    finished: bool,
}

impl ChunkedDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Feeds raw chunked bytes and returns newly decoded payload bytes.
    pub fn push(&mut self, data: &[u8]) -> Vec<u8> {
        if self.finished {
            return Vec::new();
        }
        self.buffer.extend_from_slice(data);
        let mut out = Vec::new();

        loop {
            let Some(crlf_pos) = find_crlf(&self.buffer) else {
                break;
            };
            let size_line = String::from_utf8_lossy(&self.buffer[..crlf_pos]);
            let hex_part = size_line.split(';').next().unwrap_or("").trim();
            let Ok(chunk_size) = usize::from_str_radix(hex_part, 16) else {
                // Malformed chunk header: stop decoding to avoid infinite loop.
                self.buffer.clear();
                break;
            };

            if chunk_size == 0 {
                // Terminating 0-length chunk.
                self.finished = true;
                self.buffer.clear();
                break;
            }

            let needed = crlf_pos + 2 + chunk_size + 2;
            if self.buffer.len() < needed {
                break;
            }

            let start = crlf_pos + 2;
            let end = start + chunk_size;
            out.extend_from_slice(&self.buffer[start..end]);
            self.buffer.drain(..needed);
        }

        out
    }
}

fn find_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(2).position(|w| w == b"\r\n")
}

/// HTTP/2 connection preface bytes (`PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n`).
pub const HTTP2_PREFACE: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";

/// Lightweight incremental HTTP/2 frame sniffer for extracting `DATA` frame payloads
/// from raw decrypted TLS byte streams (e.g., Linux eBPF `SSL_write`/`SSL_read`).
#[derive(Debug, Default)]
pub struct Http2FrameSniffer {
    buffer: Vec<u8>,
    preface_checked: bool,
}

#[derive(Debug, Clone)]
pub struct Http2DataFrame {
    pub stream_id: u32,
    pub end_stream: bool,
    pub payload: Vec<u8>,
}

impl Http2FrameSniffer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns true if the buffer starts with the HTTP/2 client preface.
    pub fn looks_like_http2(data: &[u8]) -> bool {
        data.starts_with(HTTP2_PREFACE)
    }

    /// Feeds raw HTTP/2 wire bytes and returns any complete `DATA` (type 0x0) frames.
    pub fn push(&mut self, data: &[u8]) -> Vec<Http2DataFrame> {
        self.buffer.extend_from_slice(data);
        if !self.preface_checked {
            if self.buffer.starts_with(HTTP2_PREFACE) {
                self.buffer.drain(..HTTP2_PREFACE.len());
            }
            self.preface_checked = true;
        }

        let mut frames = Vec::new();
        while self.buffer.len() >= 9 {
            let len = ((self.buffer[0] as usize) << 16)
                | ((self.buffer[1] as usize) << 8)
                | (self.buffer[2] as usize);
            let frame_type = self.buffer[3];
            let flags = self.buffer[4];
            let stream_id = u32::from_be_bytes([
                self.buffer[5] & 0x7F,
                self.buffer[6],
                self.buffer[7],
                self.buffer[8],
            ]);

            if self.buffer.len() < 9 + len {
                break;
            }

            let payload = self.buffer[9..9 + len].to_vec();
            self.buffer.drain(..9 + len);

            // Frame type 0x00 is DATA.
            if frame_type == 0x00 {
                // Handle PADDED flag (0x08) if set.
                let actual_payload = if (flags & 0x08) != 0 && !payload.is_empty() {
                    let pad_len = payload[0] as usize;
                    if 1 + pad_len <= payload.len() {
                        payload[1..payload.len() - pad_len].to_vec()
                    } else {
                        Vec::new()
                    }
                } else {
                    payload
                };

                frames.push(Http2DataFrame {
                    stream_id,
                    end_stream: (flags & 0x01) != 0,
                    payload: actual_payload,
                });
            }
        }

        frames
    }
}
