// SPDX-License-Identifier: MIT OR Apache-2.0

//! An Electrum server on loopback for tests, scripted per request

use std::io::{self, BufRead, BufReader};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;

/// Answers each request with `respond`, on a thread per connection.
pub(crate) struct FakeServer {
    pub(crate) addr: SocketAddr,
}

impl FakeServer {
    pub(crate) fn start(respond: fn(&serde_json::Value, &mut TcpStream) -> io::Result<()>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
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
        FakeServer { addr }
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
