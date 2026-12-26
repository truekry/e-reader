use super::Control;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const INVALID: &str = "tts.error_stream";
const TIMEOUT: &str = "tts.error_timeout";

struct Response<'a>(TcpStream, &'a Control, Duration);

impl Read for Response<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let start = Instant::now();
        loop {
            if self.1.stopped.load(Ordering::Acquire) {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            match self.0.read(buf) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) =>
                {
                    if start.elapsed() >= self.2 {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                }
                result => return result,
            }
        }
    }
}

fn error(e: io::Error) -> &'static str {
    if e.kind() == io::ErrorKind::TimedOut {
        TIMEOUT
    } else {
        INVALID
    }
}

pub(super) fn stream(
    mut socket: TcpStream,
    text: &str,
    control: &Control,
    send: impl FnMut(Vec<i16>) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    socket
        .set_write_timeout(Some(Duration::from_secs(1)))
        .map_err(error)?;
    socket
        .set_read_timeout(Some(Duration::from_millis(100)))
        .map_err(error)?;
    let host = socket.peer_addr().map_err(error)?;
    let body = form_urlencoded::Serializer::new(String::new())
        .append_pair("text", text)
        .finish();
    write!(socket, "POST /tts HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}", body.len()).map_err(error)?;
    decode(Response(socket, control, Duration::from_secs(30)), send)
}

fn line(reader: &mut impl BufRead) -> Result<String, &'static str> {
    let mut s = String::new();
    reader.take(4096).read_line(&mut s).map_err(error)?;
    if !s.ends_with("\r\n") {
        return Err(INVALID);
    }
    s.truncate(s.len() - 2);
    Ok(s)
}

// Pocket TTS v4.0.1 uses HTTP chunk framing and a fixed 44-byte PCM header.
fn decode(
    input: impl Read,
    mut send: impl FnMut(Vec<i16>) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    let mut reader = BufReader::new(input);
    if !line(&mut reader)?.starts_with("HTTP/1.1 200 ") {
        return Err(INVALID);
    }
    let mut chunked = false;
    let mut wav = false;
    let mut budget = 16384usize;
    loop {
        let header = line(&mut reader)?;
        if header.is_empty() {
            break;
        }
        budget = budget.checked_sub(header.len()).ok_or(INVALID)?;
        let (key, value) = header.split_once(':').ok_or(INVALID)?;
        match key.to_ascii_lowercase().as_str() {
            "transfer-encoding" => chunked = value.trim().eq_ignore_ascii_case("chunked"),
            "content-type" => wav = value.trim().eq_ignore_ascii_case("audio/wav"),
            "content-length" => return Err(INVALID),
            _ => {}
        }
    }
    if !chunked || !wav {
        return Err(INVALID);
    }
    let mut buffer = [0; 4800];
    let mut filled = 0;
    let mut target = 44;
    let mut total = 0usize;
    let mut declared = 0;
    loop {
        let mut size = usize::from_str_radix(&line(&mut reader)?, 16).map_err(|_| INVALID)?;
        if size == 0 {
            if !line(&mut reader)?.is_empty()
                || total == 0
                || !total.is_multiple_of(2)
                || (declared != 2_000_000_000 && declared != total)
            {
                return Err(INVALID);
            }
            if filled > 0 {
                send(samples(&buffer[..filled]))?;
            }
            return Ok(());
        }
        while size > 0 {
            let n = size.min(target - filled);
            reader
                .read_exact(&mut buffer[filled..filled + n])
                .map_err(error)?;
            size -= n;
            filled += n;
            if target == 44 {
                if filled == 44 {
                    if &buffer[..4] != b"RIFF" || &buffer[8..40] != b"WAVEfmt \x10\0\0\0\x01\0\x01\0\xc0\x5d\0\0\x80\xbb\0\0\x02\0\x10\0data" {
                        return Err(INVALID);
                    }
                    declared = u32::from_le_bytes(buffer[40..44].try_into().unwrap()) as usize;
                    if u32::from_le_bytes(buffer[4..8].try_into().unwrap()) as usize
                        != declared + 36
                    {
                        return Err(INVALID);
                    }
                    target = buffer.len();
                    filled = 0;
                }
            } else {
                total += n;
                if total > 48_000 * 300 {
                    return Err(INVALID);
                }
                if filled == target {
                    send(samples(&buffer))?;
                    filled = 0;
                }
            }
        }
        if !line(&mut reader)?.is_empty() {
            return Err(INVALID);
        }
    }
}

fn samples(bytes: &[u8]) -> Vec<i16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| i16::from_le_bytes(*p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn chunk_boundaries_are_independent_of_headers_and_samples() {
        let mut input = b"HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nRIFF\r\n29\r\n".to_vec();
        input.extend_from_slice(&(2_000_000_036u32).to_le_bytes());
        input.extend_from_slice(
            b"WAVEfmt \x10\0\0\0\x01\0\x01\0\xc0\x5d\0\0\x80\xbb\0\0\x02\0\x10\0data",
        );
        input.extend_from_slice(&2_000_000_000u32.to_le_bytes());
        input.extend_from_slice(b"\xff\r\n3\r\n\xff\x02\0\r\n0\r\n\r\n");
        let mut out = vec![];
        decode(&input[..], |v| {
            out.extend(v);
            Ok(())
        })
        .unwrap();
        assert_eq!(out, [-1, 2]);
        assert_eq!(decode(&input[..input.len() - 3], |_| Ok(())), Err(INVALID));
        let i = input.windows(4).position(|w| w == b"RIFF").unwrap();
        input[i] = 0;
        assert_eq!(decode(&input[..], |_| Ok(())), Err(INVALID));
    }

    #[test]
    fn stalled_loopback_response_times_out_or_cancels() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (_peer, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(15)))
            .unwrap();
        let control = Control::default();
        let mut response = Response(socket, &control, Duration::from_millis(40));
        assert_eq!(decode(&mut response, |_| Ok(())), Err(TIMEOUT));
        control.stopped.store(true, Ordering::Release);
        assert_eq!(decode(response, |_| Ok(())), Err(INVALID));
    }
}
