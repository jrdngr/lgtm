//! Reading a file lgterm keeps: one it can't read is set aside rather than written over, and
//! the last good copy takes its place.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub struct Loaded<T> {
    pub value: Option<T>,
    /// Where the file went, when it couldn't be read.
    pub set_aside: Option<PathBuf>,
}

impl<T> Default for Loaded<T> {
    fn default() -> Self {
        Loaded {
            value: None,
            set_aside: None,
        }
    }
}

/// Reads the file at `path` with `parse`, keeping a copy of a good one beside it.
pub fn load<T>(path: &Path, parse: impl Fn(&[u8]) -> Option<T>) -> Loaded<T> {
    let bytes = match std::fs::read(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Loaded::default();
        }
        read => read.ok(),
    };
    let good = beside(path, "good");
    if let Some(value) = bytes.as_deref().and_then(&parse) {
        let _ = std::fs::copy(path, good);
        return Loaded {
            value: Some(value),
            set_aside: None,
        };
    }
    let bad = beside(path, "bad");
    let _ = std::fs::rename(path, &bad);
    let value = std::fs::read(&good).ok().and_then(|b| parse(&b));
    if value.is_some() {
        let _ = std::fs::copy(good, path);
    }
    Loaded {
        value,
        set_aside: Some(bad),
    }
}

/// `path` with `.ext` after its name.
fn beside(path: &Path, ext: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(ext);
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_cannot_be_read_is_kept_and_the_last_good_one_used() {
        let dir = std::env::temp_dir().join(format!("lgterm-saved-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("n.json");
        let parse = |b: &[u8]| std::str::from_utf8(b).ok()?.parse::<u32>().ok();
        assert!(load(&path, parse).set_aside.is_none());

        std::fs::write(&path, "4").unwrap();
        assert_eq!(load(&path, parse).value, Some(4));
        std::fs::write(&path, "4x").unwrap();
        let loaded = load(&path, parse);
        assert_eq!(loaded.value, Some(4));
        let bad = loaded.set_aside.unwrap();
        assert_eq!(bad, dir.join("n.json.bad"));
        assert_eq!(std::fs::read(bad).unwrap(), b"4x");
        assert_eq!(std::fs::read(&path).unwrap(), b"4");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
