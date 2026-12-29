//! Input contracts at the libtorrent boundary.
mod common;
use common::TempDir;
use rlibtorrent::{CreateTorrent, TorrentInfo};

fn metadata() -> TorrentInfo {
    let dir = TempDir::new("mapping");
    let path = dir.path().join("data");
    std::fs::write(&path, [0; 20000]).unwrap();
    TorrentInfo::from_bytes(&CreateTorrent::new().piece_size(16384).build(&path).unwrap()).unwrap()
}

/// File ranges cannot cross a file boundary.
#[test]
fn test_map_file_bounds() {
    let ti = metadata();
    assert!(ti.map_file(0, 19999, 2).is_err());
    assert!(ti.map_file(0, 20000, 0).is_ok());
    assert!(ti.map_file(0, i64::MAX, 1).is_err());
    assert!(ti.map_file(0, -1, 1).is_err());
    assert!(ti.map_file(0, 0, -1).is_err());
    for i in [-1, ti.num_files()] {
        assert!(ti.file(i).is_err());
        assert!(ti.map_file(i, 0, 1).is_err());
    }
}

/// Empty ranges identify their file even at EOF. Invalid ranges have no slices.
#[test]
fn test_map_block_bounds() {
    let ti = metadata();
    assert_eq!(ti.map_block(0, 0, 0), [(0, 0, 0)]);
    assert_eq!(ti.map_block(1, 3616, 0), [(0, 20000, 0)]);
    for (p, o, s) in [
        (1, 3615, 2),
        (0, -1, 1),
        (-1, 0, 1),
        (2, 0, 0),
        (0, 0, -1),
        (1, i64::MAX, 1),
    ] {
        assert!(ti.map_block(p, o, s).is_empty());
    }
}

/// Both size accessors use zero for missing pieces.
#[test]
fn test_piece_size_bounds() {
    let ti = metadata();
    for i in [ti.num_pieces(), -1] {
        assert_eq!(ti.piece_size(i), 0);
        assert_eq!(ti.piece_size_for_req(i), 0);
    }
}

/// A block spanning many small files must not lose the last slices.
#[test]
fn test_map_block_across_many_files() {
    let dir = TempDir::new("slices");
    for i in 0..65 {
        std::fs::write(dir.path().join(i.to_string()), [1]).unwrap();
    }
    let raw = CreateTorrent::new()
        .flags(rlibtorrent::CreateFlags::V1_ONLY)
        .build(dir.path())
        .unwrap();
    let ti = TorrentInfo::from_bytes(&raw).unwrap();
    assert_eq!(ti.map_block(0, 0, 65).len(), 65);
}

/// Explicit trackers must survive the same validation as parsed trackers.
#[test]
fn test_tracker_input() {
    let mut p = rlibtorrent::AddTorrentParams::new();
    for url in ["http://127.0.0.1/bad path", "file:///tmp", ""] {
        assert!(p.add_tracker(url, 0).is_err());
    }
    assert!(p.trackers().is_empty());
    p.add_tracker("http://127.0.0.1/good%20path", 0).unwrap();
    assert_eq!(p.trackers().len(), 1);
    let dir = TempDir::new("tracker");
    let path = dir.path().join("data");
    std::fs::write(&path, [1]).unwrap();
    let raw = CreateTorrent::new()
        .tracker("http://127.0.0.1/bad path")
        .build(path)
        .unwrap();
    assert!(TorrentInfo::from_bytes(&raw).unwrap().trackers().is_empty());
}

/// Web seed paths use the same encoding as parsed input.
#[test]
fn test_web_seed_encoding() {
    let mut p = rlibtorrent::AddTorrentParams::new();
    p.add_url_seed("http://127.0.0.1/a b").unwrap();
    p.add_url_seed("http://127.0.0.1/c%20d").unwrap();
    assert_eq!(
        p.url_seeds(),
        ["http://127.0.0.1/a%20b", "http://127.0.0.1/c%20d"]
    );
}

/// Mutable items are limited by their encoded size, including the string prefix.
#[test]
fn test_mutable_item_limits() {
    use rlibtorrent::{ed25519, Entry};
    let s = common::loopback_session();
    let (pk, sk) = ed25519::create_keypair(&ed25519::create_seed());
    let put = |salt: &[u8], n| s.dht_put_mutable(&pk, &sk, salt, 1, &Entry::Bytes(vec![0; n]));
    assert!(put(&[], 997).is_err());
    assert!(put(&[0; 65], 1).is_err());
    assert!(s.dht_get_mutable(&pk, &[0; 65]).is_err());
    put(&[0; 64], 996).unwrap();
}

/// Infallible setters clamp priority bytes just as resume-data loading does.
#[test]
fn test_initial_priority_bounds() {
    use rlibtorrent::{AddTorrentParams, Entry};
    let mut p = AddTorrentParams::from_info_hash(metadata().info_hash());
    p.set_piece_priorities(&[0, 8, 255])
        .set_file_priorities(&[255]);
    let resume = Entry::decode(&p.write_resume_data().unwrap()).unwrap();
    assert_eq!(
        resume.get("piece_priority").unwrap().as_bytes().unwrap(),
        &[0, 7, 7]
    );
    assert_eq!(
        resume.get("file_priority").unwrap().as_list().unwrap()[0].as_int(),
        Some(7)
    );
}

/// A tier wider than a native announce_entry saturates at the last tier.
#[test]
fn test_metadata_tracker_tiers() {
    let mut params = rlibtorrent::AddTorrentParams::new();
    params.set_torrent_info(&metadata());
    params.add_tracker("http://127.0.0.1/a", 256).unwrap();
    assert_eq!(params.torrent_info().unwrap().trackers()[0].tier, 255);
}

/// The shim checks the corresponding native filter slots at compile time.
#[test]
fn test_peer_class_socket_ids() {
    use rlibtorrent::PeerClassSocket::*;
    assert_eq!(
        [Tcp, TcpSsl, Utp, UtpSsl, I2p, Rtc].map(|s| s as i32),
        [0, 1, 2, 3, 4, 5]
    );
}

/// Immutable and mutable puts share the same BEP 44 value limit.
#[test]
fn test_immutable_item_limit() {
    let s = common::loopback_session();
    assert!(s
        .dht_put_immutable(&rlibtorrent::Entry::Bytes(vec![0; 997]))
        .is_err());
    s.dht_put_immutable(&rlibtorrent::Entry::Bytes(vec![0; 996]))
        .unwrap();
}

/// V2-only metadata provides no SHA-1 piece hashes.
#[test]
fn test_v2_only_has_no_v1_piece_hash() {
    let dir = TempDir::new("v2-piece");
    let path = dir.path().join("file.bin");
    std::fs::write(&path, [1; 16384]).unwrap();
    let raw = CreateTorrent::new()
        .flags(rlibtorrent::CreateFlags::V2_ONLY)
        .build(path)
        .unwrap();
    let info = TorrentInfo::from_bytes(&raw).unwrap();
    assert!(info.info_hash().v1().is_none());
    assert!(info.hash_for_piece(0).is_err());
}
