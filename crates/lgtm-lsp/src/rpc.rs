//! JSON-RPC over a byte stream, framed with `Content-Length` headers.

use std::io::{self, BufRead, Write};

use serde_json::Value;

/// Writes `msg` with its header.
pub fn write(out: &mut impl Write, msg: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(msg)?;
    write!(out, "Content-Length: {}\r\n\r\n", body.len())?;
    out.write_all(&body)?;
    out.flush()
}

/// Reads the next message, `None` at the stream's end. Lines before a header that aren't
/// headers are skipped, so a shell's startup files printing to stdout don't break the stream.
pub fn read(input: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut len = None;
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let header = line.trim_end();
        if header.is_empty() {
            if len.is_some() {
                break;
            }
            continue;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            len = value.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0; len.unwrap_or(0)];
    input.read_exact(&mut body)?;
    match serde_json::from_slice(&body) {
        Ok(v) => Ok(Some(v)),
        Err(e) => Err(io::Error::new(io::ErrorKind::InvalidData, e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn messages_survive_the_trip_and_junk_before_a_header_is_skipped() {
        let mut out = b"Welcome to zsh!\n".to_vec();
        write(&mut out, &json!({"id": 1, "result": "é"})).unwrap();
        write(&mut out, &json!({"method": "x"})).unwrap();
        let mut input = io::Cursor::new(out);
        assert_eq!(
            read(&mut input).unwrap(),
            Some(json!({"id": 1, "result": "é"}))
        );
        assert_eq!(read(&mut input).unwrap(), Some(json!({"method": "x"})));
        assert_eq!(read(&mut input).unwrap(), None);
    }
}
