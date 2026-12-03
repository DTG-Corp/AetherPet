//! Transparent selective MITM proxy powered by `hudsucker` + `rcgen`.

use crate::ca::{ensure_local_root_ca, CaBundlePaths};
use crate::pid_lookup::lookup_pid_by_source_port;
use anyhow::Result;
use bytes::Bytes;
use http::{Request, Response};
use http_body_util::{BodyExt, BodyStream, Full, StreamBody};
use hudsucker::certificate_authority::RcgenAuthority;
use hudsucker::futures::Stream;
use hudsucker::hyper::body::Frame;
use hudsucker::{Body, HttpContext, HttpHandler, Proxy, RequestOrResponse};
use monitor_common::{Direction, RawTlsChunk, TARGET_LLM_DOMAINS};
use hudsucker::rcgen::{Issuer, KeyPair};
use std::net::SocketAddr;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::sync::mpsc;
use tracing::{info, warn};

/// Checks whether a host should be intercepted by the LLM MITM proxy.
pub fn is_llm_target_host(host: &str) -> bool {
    let clean = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    TARGET_LLM_DOMAINS
        .iter()
        .any(|d| *d != "localhost" && *d != "127.0.0.1" && clean == *d)
}

#[derive(Clone)]
pub struct LlmMitmHandler {
    chunk_tx: mpsc::Sender<RawTlsChunk>,
    current_conn_id: u64,
    current_pid: u32,
    current_proc: String,
    should_capture: bool,
}

impl LlmMitmHandler {
    pub fn new(chunk_tx: mpsc::Sender<RawTlsChunk>) -> Self {
        Self {
            chunk_tx,
            current_conn_id: 0,
            current_pid: 0,
            current_proc: "unknown".to_string(),
            should_capture: false,
        }
    }
}

fn now_ns() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

impl HttpHandler for LlmMitmHandler {
    async fn should_intercept(&mut self, ctx: &HttpContext, req: &Request<Body>) -> bool {
        let host = req
            .uri()
            .host()
            .or_else(|| {
                req.headers()
                    .get(http::header::HOST)
                    .and_then(|v| v.to_str().ok())
            })
            .unwrap_or("");
        let intercept = is_llm_target_host(host);
        self.should_capture = intercept;
        if intercept {
            let (pid, proc_name) = lookup_pid_by_source_port(ctx.client_addr.port());
            self.current_pid = pid;
            self.current_proc = proc_name;
            self.current_conn_id =
                RawTlsChunk::make_connection_id(pid, ctx.client_addr.port() as u64);
        }
        intercept
    }

    async fn handle_request(
        &mut self,
        _ctx: &HttpContext,
        req: Request<Body>,
    ) -> RequestOrResponse {
        if !self.should_capture {
            return req.into();
        }

        let (parts, body) = req.into_parts();
        let body_bytes = match body.collect().await {
            Ok(collected) => collected.to_bytes(),
            Err(err) => {
                warn!(error = %err, "failed to collect request body");
                Bytes::new()
            }
        };

        let mut raw_http = Vec::new();
        let path = parts
            .uri
            .path_and_query()
            .map(|pq| pq.as_str())
            .unwrap_or("/");
        raw_http.extend_from_slice(format!("{} {} HTTP/1.1\r\n", parts.method, path).as_bytes());
        for (name, val) in &parts.headers {
            if let Ok(v) = val.to_str() {
                raw_http.extend_from_slice(format!("{}: {}\r\n", name, v).as_bytes());
            }
        }
        raw_http.extend_from_slice(b"\r\n");
        raw_http.extend_from_slice(&body_bytes);

        let _ = self.chunk_tx.try_send(RawTlsChunk {
            pid: self.current_pid,
            process_name: self.current_proc.clone(),
            container_name: None,
            connection_id: self.current_conn_id,
            direction: Direction::OutboundRequest,
            timestamp_ns: now_ns(),
            payload: raw_http,
        });

        let rebuilt = Request::from_parts(parts, Body::from(Full::new(body_bytes)));
        rebuilt.into()
    }

    async fn handle_response(&mut self, _ctx: &HttpContext, res: Response<Body>) -> Response<Body> {
        if !self.should_capture {
            return res;
        }

        let (parts, body) = res.into_parts();
        let mut head = Vec::new();
        head.extend_from_slice(format!("HTTP/1.1 {}\r\n", parts.status).as_bytes());
        for (name, val) in &parts.headers {
            // Strip transfer-encoding: chunked because hudsucker/hyper re-frames the body.
            if name.as_str().eq_ignore_ascii_case("transfer-encoding") {
                continue;
            }
            if let Ok(v) = val.to_str() {
                head.extend_from_slice(format!("{}: {}\r\n", name, v).as_bytes());
            }
        }
        head.extend_from_slice(b"\r\n");

        let _ = self.chunk_tx.try_send(RawTlsChunk {
            pid: self.current_pid,
            process_name: self.current_proc.clone(),
            container_name: None,
            connection_id: self.current_conn_id,
            direction: Direction::InboundResponse,
            timestamp_ns: now_ns(),
            payload: head,
        });

        let tee_stream = TeeBodyStream {
            inner: BodyStream::new(body),
            chunk_tx: self.chunk_tx.clone(),
            conn_id: self.current_conn_id,
            pid: self.current_pid,
            proc_name: self.current_proc.clone(),
        };

        Response::from_parts(parts, Body::from(StreamBody::new(tee_stream)))
    }
}

struct TeeBodyStream {
    inner: BodyStream<Body>,
    chunk_tx: mpsc::Sender<RawTlsChunk>,
    conn_id: u64,
    pid: u32,
    proc_name: String,
}

impl Stream for TeeBodyStream {
    type Item = Result<Frame<Bytes>, hudsucker::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let inner = Pin::new(&mut self.inner);
        match Stream::poll_next(inner, cx) {
            Poll::Ready(Some(Ok(frame))) => {
                if let Some(data) = frame.data_ref() {
                    if !data.is_empty() {
                        let _ = self.chunk_tx.try_send(RawTlsChunk {
                            pid: self.pid,
                            process_name: self.proc_name.clone(),
                            container_name: None,
                            connection_id: self.conn_id,
                            direction: Direction::InboundResponse,
                            timestamp_ns: now_ns(),
                            payload: data.to_vec(),
                        });
                    }
                }
                Poll::Ready(Some(Ok(frame)))
            }
            Poll::Ready(Some(Err(err))) => Poll::Ready(Some(Err(err))),
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

/// Starts the selective MITM proxy on `listen_addr` (e.g. `127.0.0.1:8443`).
pub async fn run_mitm_proxy(
    listen_addr: SocketAddr,
    ca_paths: &CaBundlePaths,
    chunk_tx: mpsc::Sender<RawTlsChunk>,
) -> Result<()> {
    let (cert_pem, key_pem) = ensure_local_root_ca(ca_paths)?;
    let key_pair = KeyPair::from_pem(&key_pem)?;
    let issuer = Issuer::from_ca_cert_pem(&cert_pem, key_pair)?;

    let ca = RcgenAuthority::new(
        issuer,
        1024,
        rustls::crypto::ring::default_provider(),
    );

    let handler = LlmMitmHandler::new(chunk_tx);
    let proxy = Proxy::builder()
        .with_addr(listen_addr)
        .with_ca(ca)
        .with_rustls_connector(rustls::crypto::ring::default_provider())
        .with_http_handler(handler)
        .build()?;

    info!(addr = %listen_addr, "AetherPet selective MITM proxy listening");
    proxy.start().await?;
    Ok(())
}
