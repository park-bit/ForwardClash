//! Loopback client for the local server.
//!
//! The native desktop window and the CLI both talk to the running server
//! through this module. Requests stay on 127.0.0.1 and carry the pairing token
//! in the X-Token header, the same way the CLI already authenticated.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::Value;

pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

fn connect(port: u16) -> Result<TcpStream, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|_| format!("ForwardClash is not running on 127.0.0.1:{port}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(20)));
    Ok(stream)
}

pub fn send(
    port: u16,
    token: &str,
    method: &str,
    path: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> Result<Response, String> {
    let mut stream = connect(port)?;
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Token: {token}\r\nConnection: close\r\n"
    );
    if let Some(kind) = content_type {
        head.push_str(&format!(
            "Content-Type: {kind}\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .and_then(|_| stream.write_all(body))
        .and_then(|_| stream.flush())
        .map_err(|e| e.to_string())?;

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "malformed response".to_string())?;
    let header_text = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = header_text.lines();
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| "malformed status line".to_string())?;
    let chunked = lines.any(|l| {
        l.split_once(':').is_some_and(|(k, v)| {
            k.eq_ignore_ascii_case("transfer-encoding") && v.contains("chunked")
        })
    });
    let payload = raw[split + 4..].to_vec();
    Ok(Response {
        status,
        body: if chunked {
            decode_chunked(&payload)
        } else {
            payload
        },
    })
}

fn decode_chunked(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(end) = rest.windows(2).position(|w| w == b"\r\n") {
        let size_text = String::from_utf8_lossy(&rest[..end]);
        let size_text = size_text.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_text, 16) else {
            break;
        };
        if size == 0 {
            break;
        }
        let start = end + 2;
        let stop = (start + size).min(rest.len());
        out.extend_from_slice(&rest[start..stop]);
        rest = rest.get(stop + 2..).unwrap_or(&[]);
    }
    out
}

pub fn call(
    port: u16,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, String> {
    let payload = body.map(|v| v.to_string()).unwrap_or_default();
    let kind = body.map(|_| "application/json");
    let res = send(port, token, method, path, kind, payload.as_bytes())?;
    json_of(res)
}

pub fn get(port: u16, token: &str, path: &str) -> Result<Value, String> {
    call(port, token, "GET", path, None)
}

pub fn post(port: u16, token: &str, path: &str, body: &Value) -> Result<Value, String> {
    call(port, token, "POST", path, Some(body))
}

/// Raw bytes for binary endpoints such as photo thumbnails.
pub fn get_bytes(port: u16, token: &str, path: &str) -> Result<Vec<u8>, String> {
    let res = send(port, token, "GET", path, None, &[])?;
    if res.status >= 400 {
        return Err(format!("HTTP {}", res.status));
    }
    Ok(res.body)
}

fn json_of(res: Response) -> Result<Value, String> {
    let text = String::from_utf8_lossy(&res.body);
    let parsed: Value =
        serde_json::from_str(&text).unwrap_or_else(|_| serde_json::json!({ "raw": text }));
    if res.status >= 400 {
        let msg = parsed["error"]
            .as_str()
            .unwrap_or("request failed")
            .to_string();
        return Err(msg);
    }
    Ok(parsed)
}
