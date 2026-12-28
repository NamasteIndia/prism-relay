//! Creating a `.torrent` file (BitTorrent v1, BEP 3) from a file or a folder.
//!
//! Prism writes it itself: librqbit's own creator leaves out or adds a piece hash when the data
//! ends exactly at a piece's end or with an empty file, and such a torrent can't be shared.

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use sha1::{Digest, Sha1};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

const MIN_PIECE: u64 = 16 * 1024;
const MAX_PIECE: u64 = 16 * 1024 * 1024;
/// About as many pieces as other clients aim for: enough for peers to share, few enough to keep
/// the `.torrent` file small.
const PIECES: u64 = 1500;
/// Files a folder collects by itself, never meant to be shared.
const JUNK: &[&str] = &["thumbs.db", "desktop.ini", ".ds_store"];

/// What a torrent of a file or folder would hold.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Content {
    pub path: PathBuf,
    /// The torrent's name: the file's or the folder's.
    pub name: String,
    pub folder: bool,
    pub size: u64,
    /// Path inside the folder (one part for a single file) and size, in the torrent's order.
    #[serde(skip)]
    pub files: Vec<(Vec<String>, u64)>,
    pub piece_length: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub trackers: Vec<String>,
    pub comment: String,
    /// Only the torrent's own trackers may find peers for it (BEP 27).
    pub private: bool,
    /// Seconds since 1970, or none.
    pub created_at: Option<i64>,
}

/// A torrent made by [`create`].
#[derive(Debug, Clone)]
pub struct Created {
    pub bytes: Vec<u8>,
    pub info_hash: String,
}

fn piece_length(size: u64) -> u64 {
    (size / PIECES)
        .max(1)
        .next_power_of_two()
        .clamp(MIN_PIECE, MAX_PIECE)
}

fn text(name: &std::ffi::OsStr) -> Result<String> {
    name.to_str().map(str::to_string).with_context(|| {
        format!(
            "the name {} can't be written in a torrent",
            name.to_string_lossy()
        )
    })
}

/// Lists a file or a folder's files. Links to other places aren't followed.
pub fn scan(path: &Path) -> Result<Content> {
    let info = std::fs::metadata(path).with_context(|| format!("open {}", path.display()))?;
    let name = text(
        path.file_name()
            .context("a whole drive can't be shared: choose a folder on it")?,
    )?;
    let folder = info.is_dir();
    let mut files = Vec::new();
    if folder {
        walk(path, &mut Vec::new(), &mut files)?;
        files.sort();
    } else {
        files.push((vec![name.clone()], info.len()));
    }
    let size = files.iter().map(|(_, s)| s).sum();
    ensure!(
        size > 0,
        "there is nothing to share: no files, or only empty ones"
    );
    Ok(Content {
        path: path.to_path_buf(),
        name,
        folder,
        size,
        files,
        piece_length: piece_length(size),
    })
}

fn walk(dir: &Path, at: &mut Vec<String>, out: &mut Vec<(Vec<String>, u64)>) -> Result<()> {
    let entries = std::fs::read_dir(dir).with_context(|| format!("open {}", dir.display()))?;
    for entry in entries {
        let entry = entry.with_context(|| format!("read {}", dir.display()))?;
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            continue;
        }
        let name = text(&entry.file_name())?;
        if JUNK.contains(&name.to_lowercase().as_str()) {
            continue;
        }
        at.push(name);
        if kind.is_dir() {
            walk(&entry.path(), at, out)?;
        } else {
            out.push((at.clone(), entry.metadata()?.len()));
        }
        at.pop();
    }
    Ok(())
}

/// Reads the content and builds its `.torrent` file. `progress` gets the bytes read so far and
/// stops it by returning false.
pub fn create(
    content: &Content,
    options: &Options,
    progress: &mut dyn FnMut(u64) -> bool,
) -> Result<Created> {
    let pieces = hash_pieces(content, progress)?;
    let mut info = b"d".to_vec();
    if content.folder {
        string(&mut info, b"files");
        info.push(b'l');
        for (path, size) in &content.files {
            info.push(b'd');
            string(&mut info, b"length");
            integer(&mut info, *size as i64);
            string(&mut info, b"path");
            info.push(b'l');
            for part in path {
                string(&mut info, part.as_bytes());
            }
            info.extend_from_slice(b"ee");
        }
        info.push(b'e');
    } else {
        string(&mut info, b"length");
        integer(&mut info, content.size as i64);
    }
    string(&mut info, b"name");
    string(&mut info, content.name.as_bytes());
    string(&mut info, b"piece length");
    integer(&mut info, content.piece_length as i64);
    string(&mut info, b"pieces");
    string(&mut info, &pieces);
    if options.private {
        string(&mut info, b"private");
        integer(&mut info, 1);
    }
    info.push(b'e');
    let hash: [u8; 20] = Sha1::digest(&info).into();

    // A dictionary's keys are in alphabetical order.
    let mut out = b"d".to_vec();
    if let Some(first) = options.trackers.first() {
        string(&mut out, b"announce");
        string(&mut out, first.as_bytes());
        string(&mut out, b"announce-list");
        out.push(b'l');
        for tracker in &options.trackers {
            out.push(b'l');
            string(&mut out, tracker.as_bytes());
            out.push(b'e');
        }
        out.push(b'e');
    }
    if !options.comment.is_empty() {
        string(&mut out, b"comment");
        string(&mut out, options.comment.as_bytes());
    }
    string(&mut out, b"created by");
    string(
        &mut out,
        concat!("Prism Relay ", env!("CARGO_PKG_VERSION")).as_bytes(),
    );
    if let Some(at) = options.created_at {
        string(&mut out, b"creation date");
        integer(&mut out, at);
    }
    string(&mut out, b"info");
    out.extend_from_slice(&info);
    out.push(b'e');
    Ok(Created {
        bytes: out,
        info_hash: hash.iter().map(|b| format!("{b:02x}")).collect(),
    })
}

/// The SHA-1 of every piece, the files read one after another as one stream.
fn hash_pieces(content: &Content, progress: &mut dyn FnMut(u64) -> bool) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(content.size.div_ceil(content.piece_length) as usize * 20);
    let mut buf = vec![0u8; 256 * 1024];
    let mut piece = Sha1::new();
    let mut left = content.piece_length;
    let mut done = 0u64;
    for (parts, size) in &content.files {
        let path = if content.folder {
            parts.iter().fold(content.path.clone(), |p, s| p.join(s))
        } else {
            content.path.clone()
        };
        let changed = || format!("{} changed while it was being read", path.display());
        let mut file = File::open(&path).with_context(|| format!("open {}", path.display()))?;
        let mut unread = *size;
        while unread > 0 {
            let want = unread.min(left).min(buf.len() as u64) as usize;
            let n = file
                .read(&mut buf[..want])
                .with_context(|| format!("read {}", path.display()))?;
            ensure!(n > 0, changed());
            piece.update(&buf[..n]);
            unread -= n as u64;
            left -= n as u64;
            done += n as u64;
            if left == 0 {
                push_hash(&mut out, std::mem::replace(&mut piece, Sha1::new()));
                left = content.piece_length;
            }
            if !progress(done) {
                bail!("cancelled");
            }
        }
        ensure!(file.read(&mut buf[..1])? == 0, changed());
    }
    if left < content.piece_length {
        push_hash(&mut out, piece);
    }
    Ok(out)
}

fn push_hash(out: &mut Vec<u8>, piece: Sha1) {
    let hash: [u8; 20] = piece.finalize().into();
    out.extend_from_slice(&hash);
}

fn string(out: &mut Vec<u8>, s: &[u8]) {
    out.extend_from_slice(format!("{}:", s.len()).as_bytes());
    out.extend_from_slice(s);
}

fn integer(out: &mut Vec<u8>, n: i64) {
    out.extend_from_slice(format!("i{n}e").as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_grow_with_the_size() {
        assert_eq!(piece_length(1), MIN_PIECE);
        assert_eq!(piece_length(700 << 20), 512 * 1024);
        assert_eq!(piece_length(u64::from(u32::MAX) * 1000), MAX_PIECE);
    }

    #[test]
    fn keys_are_in_order_and_nothing_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.bin");
        std::fs::write(&file, b"hello").unwrap();
        let made = create(
            &scan(&file).unwrap(),
            &Options {
                trackers: vec!["udp://a.example:1/announce".into()],
                comment: "hi".into(),
                private: true,
                created_at: Some(5),
            },
            &mut |_| true,
        )
        .unwrap();
        let text = String::from_utf8_lossy(&made.bytes).into_owned();
        let order: Vec<usize> = [
            "8:announce",
            "13:announce-list",
            "7:comment",
            "10:created by",
            "13:creation datei5e",
            "4:infod6:lengthi5e4:name5:a.bin12:piece lengthi16384e6:pieces20:",
        ]
        .iter()
        .map(|k| text.find(k).unwrap_or_else(|| panic!("{k} in {text}")))
        .collect();
        assert!(order.is_sorted(), "{order:?}");
        assert!(text.ends_with("7:privatei1eee"), "{text}");
    }

    #[test]
    fn empty_and_junk_are_refused_and_it_can_be_stopped() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Thumbs.db"), b"junk").unwrap();
        std::fs::write(dir.path().join("empty"), b"").unwrap();
        assert!(scan(dir.path()).is_err());
        std::fs::write(dir.path().join("full"), b"data").unwrap();
        let content = scan(dir.path()).unwrap();
        assert_eq!(content.files.len(), 2);
        assert!(create(&content, &Options::default(), &mut |_| false).is_err());
    }
}
