//! Torrents Prism creates are read back as they were meant, and shared from the original files.

use prism_torrent::create::{Options, create, scan};
use prism_torrent::{TorrentEngine, TorrentSource};
use std::path::Path;

fn write(dir: &Path, name: &str, len: usize) {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let data: Vec<u8> = (0..len).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(path, data).unwrap();
}

/// Creates a torrent of `path` and shares it: every byte checks out, and nothing is changed.
async fn round_trip(path: &Path, files: usize) {
    let content = scan(path).unwrap();
    assert_eq!(content.files.len(), files);
    let made = create(&content, &Options::default(), &mut |_| true).unwrap();
    let source = TorrentSource::File(made.bytes);
    let elsewhere = tempfile::tempdir().unwrap();
    let engine = TorrentEngine::start_offline(elsewhere.path().to_path_buf())
        .await
        .unwrap();
    let meta = engine.inspect(&source).await.unwrap();
    assert_eq!(meta.info_hash, made.info_hash);
    assert_eq!(meta.name, content.name);
    assert_eq!(meta.total_size, content.size);
    let hash = engine.share(&source, &content).await.unwrap();
    assert_eq!(hash, made.info_hash);
    let p = engine.progress(&hash).unwrap();
    assert!(p.finished, "{p:?}");
    engine.remove(&hash, false).await.unwrap();
    engine.shutdown().await;
    assert_eq!(scan(path).unwrap(), content, "the files stay as they were");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_single_file() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "film ž.mkv", 100_000);
    round_trip(&dir.path().join("film ž.mkv"), 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_ends_at_a_piece_and_with_an_empty_file() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Album");
    write(&folder, "01.flac", 16 * 1024);
    write(&folder, "cd2/02.flac", 16 * 1024);
    write(&folder, "zz-empty.txt", 0);
    round_trip(&folder, 3).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_with_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Only");
    write(&folder, "one.bin", 40_000);
    round_trip(&folder, 1).await;
}

/// Files changed after the torrent was made aren't shared, and aren't "repaired" either.
#[tokio::test(flavor = "multi_thread")]
async fn changed_files_are_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.bin");
    write(dir.path(), "a.bin", 50_000);
    let content = scan(&file).unwrap();
    let made = create(&content, &Options::default(), &mut |_| true).unwrap();
    let changed = vec![1u8; 50_000];
    std::fs::write(&file, &changed).unwrap();
    let engine = TorrentEngine::start_offline(dir.path().join("out"))
        .await
        .unwrap();
    let source = TorrentSource::File(made.bytes);
    assert!(engine.share(&source, &content).await.is_err());
    assert!(!engine.is_managed(&made.info_hash));
    assert_eq!(std::fs::read(&file).unwrap(), changed);
    std::fs::write(&file, b"shorter").unwrap();
    assert!(engine.share(&source, &content).await.is_err());
    engine.shutdown().await;
    assert_eq!(std::fs::read(&file).unwrap(), b"shorter");
}
