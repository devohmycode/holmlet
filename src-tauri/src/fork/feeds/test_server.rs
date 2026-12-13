//! A small HTTP server on this PC for the reader's tests: each path gets its canned reply, and the requests are kept.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// A server on this PC that answers each path with its canned reply, and keeps the requests it got.
pub struct Server {
    pub base: String,
    pub requests: Arc<Mutex<Vec<String>>>,
}

pub fn serve(routes: Vec<(&'static str, Vec<u8>)>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = Vec::new();
            let mut buf = [0; 4096];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&buf[..n]),
                }
            }
            let request = String::from_utf8_lossy(&request).into_owned();
            // The path without its query: `/feed?1` and `/feed?2` get the same reply.
            let path = request.split_whitespace().nth(1).unwrap_or("").split('?').next().unwrap_or("").to_string();
            seen.lock().unwrap().push(request);
            let reply = routes.iter().find(|(p, _)| *p == path).map(|(_, r)| r.clone());
            let _ = stream.write_all(&reply.unwrap_or_else(|| reply_with("404 Not Found", "", b"")));
        }
    });
    Server { base, requests }
}

pub fn reply_with(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut reply = format!("HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
    reply.extend_from_slice(body);
    reply
}
