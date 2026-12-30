//! A stand-in for GitHub's releases, for the tests of the update check and the updater.

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};

/// What the stand-in answers for a path.
pub(crate) enum Answer {
    /// A redirect with this status line, to this path on the stand-in.
    Redirect(&'static str, &'static str),
    Body(Vec<u8>),
}

/// A stand-in for GitHub: answers each request from a fixed table, one connection at a time,
/// until the test process ends.
pub(crate) struct StandIn {
    listener: TcpListener,
}

impl StandIn {
    pub(crate) fn bind() -> Self {
        Self {
            listener: TcpListener::bind("127.0.0.1:0").unwrap(),
        }
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.listener.local_addr().unwrap())
    }

    pub(crate) fn serve(self, answers: HashMap<&'static str, Answer>) {
        let base = self.url("");
        std::thread::spawn(move || {
            for stream in self.listener.incoming().flatten() {
                answer(stream, &answers, &base);
            }
        });
    }
}

fn answer(mut stream: TcpStream, answers: &HashMap<&'static str, Answer>, base: &str) {
    let mut request = BufReader::new(&stream);
    let mut request_line = String::new();
    request.read_line(&mut request_line).unwrap();
    // The headers aren't needed, but must be read before answering.
    let mut header = String::new();
    while request.read_line(&mut header).unwrap_or(0) > 2 {
        header.clear();
    }
    let path = request_line.split_whitespace().nth(1).unwrap_or_default();
    let response = match answers.get(path) {
        Some(Answer::Redirect(status, to)) => format!(
            "HTTP/1.1 {status}\r\nLocation: {base}{to}\r\nContent-Length: 0\r\n\
             Connection: close\r\n\r\n"
        )
        .into_bytes(),
        Some(Answer::Body(body)) => {
            let mut response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .into_bytes();
            response.extend_from_slice(body);
            response
        }
        None => {
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
        }
    };
    stream.write_all(&response).unwrap();
}

/// A `latest.json` that offers `version` to every platform: the package at `url`, with
/// `signature`.
pub(crate) fn manifest(version: &str, url: &str, signature: &str) -> String {
    let platform = serde_json::json!({"url": url, "signature": signature, "format": "app"});
    let platforms: serde_json::Map<_, _> = [
        "macos-aarch64",
        "macos-x86_64",
        "linux-x86_64",
        "linux-aarch64",
        "windows-x86_64",
        "windows-aarch64",
    ]
    .into_iter()
    .map(|target| (target.to_owned(), platform.clone()))
    .collect();
    serde_json::json!({
        "version": version,
        "pub_date": "2026-10-28T00:00:00Z",
        "platforms": platforms,
    })
    .to_string()
}
