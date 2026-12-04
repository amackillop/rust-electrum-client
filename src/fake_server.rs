// SPDX-License-Identifier: MIT OR Apache-2.0

//! An Electrum server on loopback for tests, scripted per request

use std::io::{self, BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// Answers each request with `respond`, on a thread per connection.
pub(crate) struct FakeServer {
    pub(crate) addr: SocketAddr,
    connections: Arc<AtomicUsize>,
}

impl FakeServer {
    pub(crate) fn start(respond: fn(&serde_json::Value, &mut TcpStream) -> io::Result<()>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let accepted = Arc::clone(&connections);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                accepted.fetch_add(1, Ordering::SeqCst);
                thread::spawn(move || {
                    let reader = BufReader::new(stream.try_clone().unwrap());
                    for line in reader.lines() {
                        let request = line.and_then(|line| Ok(serde_json::from_str(&line)?));
                        if request
                            .and_then(|request| respond(&request, &mut stream))
                            .is_err()
                        {
                            return;
                        }
                    }
                });
            }
        });
        FakeServer { addr, connections }
    }

    pub(crate) fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }
}

/// A `server.version` answer to `request`, padded with spaces to `len` bytes if it is shorter.
pub(crate) fn version_response(request: &serde_json::Value, len: usize) -> Vec<u8> {
    let body = format!(
        r#"{{"jsonrpc":"2.0","id":{},"result":["fake","1.4"]"#,
        request["id"]
    );
    let padding = len.saturating_sub(body.len() + 2);
    format!("{body}{}}}\n", " ".repeat(padding)).into_bytes()
}

/// Answers `server.version` and leaves every other request unanswered.
pub(crate) fn silent(request: &serde_json::Value, stream: &mut TcpStream) -> io::Result<()> {
    match request["method"].as_str() {
        Some("server.version") => stream.write_all(&version_response(request, 0)),
        _ => Ok(()),
    }
}

/// Answers `server.version`, then answers any other request with a header notification every
/// 100 ms until the client goes away.
pub(crate) fn notifying(request: &serde_json::Value, stream: &mut TcpStream) -> io::Result<()> {
    if request["method"] == "server.version" {
        return stream.write_all(&version_response(request, 0));
    }
    loop {
        stream.write_all(&notification())?;
        thread::sleep(Duration::from_millis(100));
    }
}

/// Answers `server.version`, then on request 1 sends a header notification every 100 ms, with
/// the answer to request 2 after the 25th.
pub(crate) fn answering_2_late(
    request: &serde_json::Value,
    stream: &mut TcpStream,
) -> io::Result<()> {
    if request["method"] == "server.version" {
        return stream.write_all(&version_response(request, 0));
    }
    if request["id"] != 1 {
        return Ok(());
    }
    for tick in 1.. {
        stream.write_all(&notification())?;
        if tick == 25 {
            stream.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":null}\n")?;
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn notification() -> Vec<u8> {
    let header = "00".repeat(80);
    format!(
        r#"{{"jsonrpc":"2.0","method":"blockchain.headers.subscribe","params":[{{"height":1,"hex":"{header}"}}]}}"#
    )
    .into_bytes()
    .into_iter()
    .chain(*b"\n")
    .collect()
}
