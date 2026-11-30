use serde_json::Value;
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpStream},
    time::{Duration, Instant},
};

const PRIMARY_PORT: u16 = 8765;
const COMPANION_PORT: u16 = 8766;
const MAX_HEADERS: usize = 16 * 1024;
const MAX_EVENT: usize = 8192; // Receiver's /api/event body limit.

pub(super) fn post_event(event: &Value) {
    let Ok(body) = serde_json::to_vec(event) else {
        return;
    };
    if body.len() <= MAX_EVENT {
        deliver(&body, PRIMARY_PORT, COMPANION_PORT);
    }
}

fn deliver(body: &[u8], primary_port: u16, companion_port: u16) {
    let primary = Endpoint::connect(primary_port, Duration::from_millis(300))
        .and_then(|mut connection| connection.request(Some(body)));
    if let Ok(reply) = primary
        && (((200..300).contains(&reply.status) && reply.tool_kinds)
            || ((400..500).contains(&reply.status) && !matches!(reply.status, 404 | 408 | 429)))
    {
        return;
    }
    // An old primary may have accepted the event without understanding tool kinds.
    // Probe the companion without session data and deliver only on that same socket.
    if let Ok(mut connection) = Endpoint::connect(companion_port, Duration::from_millis(150))
        && let Ok(probe) = connection.request(None)
        && probe.status == 200
        && probe.tool_kinds
        && probe.persistent
    {
        let _ = connection.request(Some(body));
    }
}

struct Endpoint {
    stream: TcpStream,
    port: u16,
    deadline: Instant,
}

impl Endpoint {
    fn connect(port: u16, budget: Duration) -> io::Result<Self> {
        let deadline = Instant::now() + budget;
        let stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), budget)?;
        Ok(Self {
            stream,
            port,
            deadline,
        })
    }

    fn remaining(&self) -> io::Result<Duration> {
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    }

    fn request(&mut self, body: Option<&[u8]>) -> io::Result<Reply> {
        let port = self.port;
        let mut request = match body {
            Some(data) => format!(
                "POST /api/event HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                data.len()
            ).into_bytes(),
            None => format!(
                "HEAD /api/state HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: keep-alive\r\n\r\n"
            ).into_bytes(),
        };
        if let Some(data) = body {
            request.extend_from_slice(data);
        }
        self.stream.set_write_timeout(Some(self.remaining()?))?;
        self.stream.write_all(&request)?;
        let mut response = Vec::new();
        let mut chunk = [0u8; 1024];
        while response.len() < MAX_HEADERS {
            self.stream.set_read_timeout(Some(self.remaining()?))?;
            let remaining = (MAX_HEADERS - response.len()).min(chunk.len());
            let count = self.stream.read(&mut chunk[..remaining])?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let start = response.len().saturating_sub(3);
            response.extend_from_slice(&chunk[..count]);
            if let Some(end) = response[start..].windows(4).position(|w| w == b"\r\n\r\n") {
                return Reply::parse(&response[..start + end]);
            }
        }
        Err(io::ErrorKind::InvalidData.into())
    }
}

struct Reply {
    status: u16,
    tool_kinds: bool,
    persistent: bool,
}

impl Reply {
    fn parse(raw: &[u8]) -> io::Result<Self> {
        let invalid = || io::Error::from(io::ErrorKind::InvalidData);
        let mut lines = std::str::from_utf8(raw)
            .map_err(|_| invalid())?
            .split("\r\n");
        let mut status_line = lines.next().ok_or_else(invalid)?.split_ascii_whitespace();
        let version = status_line.next().ok_or_else(invalid)?;
        let status = status_line
            .next()
            .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse().ok())
            .ok_or_else(invalid)?;
        let mut persistent = match version {
            "HTTP/1.0" => false,
            "HTTP/1.1" => true,
            _ => return Err(invalid()),
        };
        let mut close = false;
        let mut tool_kinds = None;
        for line in lines {
            let (name, value) = line.split_once(':').ok_or_else(invalid)?;
            if name.eq_ignore_ascii_case("X-StackLamp-Tool-Kinds") {
                tool_kinds = Some(tool_kinds.is_none() && value.trim() == "1");
            } else if name.eq_ignore_ascii_case("Connection") {
                for token in value.split(',').map(str::trim) {
                    close |= token.eq_ignore_ascii_case("close");
                    persistent |= token.eq_ignore_ascii_case("keep-alive");
                }
            }
        }
        Ok(Self {
            status,
            tool_kinds: tool_kinds.unwrap_or(false),
            persistent: persistent && !close,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::thread;

    const EVENT: &[u8] = br#"{"source":"codex","session":"test","event":"end"}"#;

    fn listen() -> (TcpListener, u16) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        (listener, port)
    }

    fn accept(listener: TcpListener) -> TcpStream {
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    return stream;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(e) => panic!("expected a loopback connection: {e}"),
            }
        }
    }

    fn read_request(stream: &TcpStream) -> (String, Vec<u8>) {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::new(stream);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
        }
        let len = headers
            .lines()
            .find_map(|line| line.strip_prefix("Content-Length: "))
            .map(|len| len.parse().unwrap())
            .unwrap_or(0);
        let mut body = vec![0; len];
        reader.read_exact(&mut body).unwrap();
        (headers, body)
    }

    fn primary(reply: &'static [u8]) -> (u16, thread::JoinHandle<()>) {
        let (listener, port) = listen();
        let worker = thread::spawn(move || {
            let mut stream = accept(listener);
            let (headers, body) = read_request(&stream);
            assert!(headers.starts_with("POST /api/event HTTP/1.1\r\n"));
            assert!(headers.contains(&format!("Host: 127.0.0.1:{port}\r\n")));
            assert!(headers.contains("Content-Type: application/json\r\n"));
            assert_eq!(body, EVENT);
            stream.write_all(reply).unwrap();
        });
        (port, worker)
    }

    #[test]
    fn legacy_primary_also_delivers_to_verified_companion_on_its_original_socket() {
        let (first, worker) = primary(b"HTTP/1.0 204 No Content\r\n\r\n");
        let (listener, second) = listen();
        let companion = thread::spawn(move || {
            let mut stream = accept(listener);
            let (headers, body) = read_request(&stream);
            assert!(headers.starts_with("HEAD /api/state HTTP/1.1\r\n"));
            assert!(body.is_empty() && !headers.contains("session"));
            stream.write_all(b"HTTP/1.0 200 OK\r\nConnection: Keep-Alive\r\nx-stacklamp-tool-kinds: 1\r\n\r\n").unwrap();
            let (headers, body) = read_request(&stream);
            assert!(headers.starts_with("POST /api/event HTTP/1.1\r\n"));
            assert_eq!(body, EVENT);
            stream
                .write_all(b"HTTP/1.0 204 No Content\r\n\r\n")
                .unwrap();
        });
        deliver(EVENT, first, second);
        worker.join().unwrap();
        companion.join().unwrap();
    }

    #[test]
    fn capable_primary_or_definitive_client_error_skips_companion() {
        for reply in [
            b"HTTP/1.1 204 OK\r\nX-StackLamp-Tool-Kinds: 1\r\n\r\n".as_slice(),
            b"HTTP/1.1 400 Bad Request\r\n\r\n".as_slice(),
        ] {
            let (first, worker) = primary(reply);
            let (listener, second) = listen();
            listener.set_nonblocking(true).unwrap();
            deliver(EVENT, first, second);
            worker.join().unwrap();
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
        }
    }

    #[test]
    fn companion_does_not_receive_identifiers_if_probe_lacks_capability_or_keepalive() {
        for response in [
            b"HTTP/1.1 200 OK\r\n\r\n".as_slice(),
            b"HTTP/1.0 200 OK\r\nX-StackLamp-Tool-Kinds: 1\r\n\r\n".as_slice(),
            b"HTTP/1.1 200 OK\r\nX-StackLamp-Tool-Kinds: 1\r\nConnection: close\r\n\r\n".as_slice(),
        ] {
            let (first, worker) = primary(b"HTTP/1.0 404 Not Found\r\n\r\n");
            let (listener, second) = listen();
            let companion = thread::spawn(move || {
                let mut stream = accept(listener);
                let (headers, body) = read_request(&stream);
                assert!(headers.starts_with("HEAD /api/state HTTP/1.1\r\n"));
                assert!(body.is_empty());
                stream.write_all(response).unwrap();
                assert_eq!(stream.read(&mut [0; 1]).unwrap(), 0);
            });
            deliver(EVENT, first, second);
            worker.join().unwrap();
            companion.join().unwrap();
        }
    }

    #[test]
    fn stalled_receivers_return_before_the_hook_timeout() {
        let (_first_listener, first) = listen();
        let (_second_listener, second) = listen();
        let start = Instant::now();
        deliver(EVENT, first, second);
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
