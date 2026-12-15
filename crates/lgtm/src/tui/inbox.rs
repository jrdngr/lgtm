//! Files lgterm asks this `lgtm` to open, like a ⌘-clicked compiler error in a terminal beside
//! it, on a socket named for the terminal it runs in.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use lgterm_proto::{OpenFile, Reply};

use super::load::Msg;

/// The socket, removed when dropped.
pub struct Inbox {
    path: PathBuf,
}

impl Drop for Inbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Takes files to open, as names in `root`, when lgtm runs in an lgterm terminal.
pub fn listen(root: &Path, tx: Sender<Msg>) -> Option<Inbox> {
    let (term, socket) = lgterm_proto::here()?;
    let path = lgterm_proto::editor_socket(&socket, term);
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).ok()?;
    let root = root.to_path_buf();
    std::thread::Builder::new()
        .name("lgtm-inbox".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                if handle(stream, &root, &tx).is_err() {
                    return;
                }
            }
        })
        .ok()?;
    Some(Inbox { path })
}

/// Answers one request. Errs once the UI is gone.
fn handle(stream: UnixStream, root: &Path, tx: &Sender<Msg>) -> Result<(), ()> {
    let mut line = String::new();
    if BufReader::new(&stream).read_line(&mut line).is_err() {
        return Ok(());
    }
    let reply = match serde_json::from_str::<OpenFile>(&line) {
        Ok(open) => {
            let name = super::workspace_name(root, &open.path);
            tx.send(Msg::Open {
                name,
                line: open.line,
            })
            .map_err(|_| ())?;
            Reply::Ok(String::new())
        }
        Err(e) => Reply::Err(e.to_string()),
    };
    let mut out = serde_json::to_vec(&reply).unwrap_or_default();
    out.push(b'\n');
    let _ = (&stream).write_all(&out);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_file_in_the_workspace_opens_by_its_name_there() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").unwrap();
        let (ours, theirs) = UnixStream::pair().unwrap();
        let open = OpenFile {
            path: dir.path().join("src/../src/main.rs"),
            line: 7,
        };
        let mut out = serde_json::to_vec(&open).unwrap();
        out.push(b'\n');
        (&theirs).write_all(&out).unwrap();
        let (tx, rx) = mpsc::channel();
        handle(ours, dir.path(), &tx).unwrap();
        let Ok(Msg::Open { name, line }) = rx.try_recv() else {
            panic!("no open");
        };
        assert_eq!((name.as_str(), line), ("src/main.rs", 7));
        let mut reply = String::new();
        BufReader::new(&theirs).read_line(&mut reply).unwrap();
        assert_eq!(
            serde_json::from_str::<Reply>(&reply).unwrap(),
            Reply::Ok(String::new())
        );
    }
}
