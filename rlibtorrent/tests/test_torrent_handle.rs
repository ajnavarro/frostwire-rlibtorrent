//! TorrentHandle operations on a live seeding torrent, plus Session accessors.

mod common;

use common::{bytes, loopback_session, wait_for_alert, wait_until_invalid, TempDir};
use rlibtorrent::{
    AddTorrentParams, AlertKind, CreateTorrent, Error, InfoHash, RemoveFlags, StatusFlags,
    TorrentFlags, TorrentState, Tracker,
};
use std::time::Duration;

fn setup() -> (
    TempDir,
    rlibtorrent::Session,
    rlibtorrent::TorrentHandle,
    Vec<u8>,
) {
    let dir = TempDir::new("handle");
    let root = dir.path().join("payload");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.bin"), bytes(100_000, 3)).unwrap();
    std::fs::write(root.join("b.bin"), bytes(60_000, 4)).unwrap();
    let t = CreateTorrent::new()
        .piece_size(16 * 1024)
        .build(&root)
        .unwrap();
    let session = loopback_session();
    let mut p = AddTorrentParams::from_bytes(&t).unwrap();
    p.set_save_path(dir.path().to_str().unwrap()).unwrap();
    let h = session.add_torrent(&p).unwrap();
    let (ok, _) = wait_for_alert(&session, Duration::from_secs(30), |a| {
        matches!(a.kind, AlertKind::TorrentChecked)
    });
    assert!(ok);
    (dir, session, h, t)
}

#[test]
fn test_status_reports_a_complete_seed() {
    let (_d, _s, h, _t) = setup();
    let st = h.status().unwrap();
    assert_eq!(st.state, TorrentState::Seeding);
    assert_eq!(st.total_wanted, 160_000);
    assert_eq!(st.num_pieces, 11);
    assert!(st.has_metadata && st.is_finished);
    let cheap = h.status_with(StatusFlags::NONE).unwrap();
    assert!(cheap.name.is_empty(), "name is only filled when asked for");
    assert_eq!(
        h.status_with(StatusFlags::QUERY_NAME).unwrap().name,
        st.name
    );
    assert!(h.have_piece(0).unwrap());
    assert!(!h.have_piece(999).unwrap());
    assert_eq!(h.info_hash().unwrap(), st.info_hash);
    assert_eq!(h.torrent_info().unwrap().unwrap().num_files(), 4);
}

#[test]
fn test_limits_flags_priorities_and_queue() {
    let (_d, _s, h, _t) = setup();
    h.set_upload_limit(50_000).unwrap();
    h.set_download_limit(60_000).unwrap();
    assert_eq!(h.upload_limit().unwrap(), 50_000);
    assert_eq!(h.download_limit().unwrap(), 60_000);
    h.set_max_connections(7).unwrap();
    h.set_max_uploads(3).unwrap();
    assert_eq!(h.max_connections().unwrap(), 7);
    assert_eq!(h.max_uploads().unwrap(), 3);
    h.set_flags(TorrentFlags::SEQUENTIAL_DOWNLOAD).unwrap();
    assert!(h
        .flags()
        .unwrap()
        .contains(TorrentFlags::SEQUENTIAL_DOWNLOAD));
    h.unset_flags(TorrentFlags::SEQUENTIAL_DOWNLOAD).unwrap();
    assert!(!h
        .flags()
        .unwrap()
        .contains(TorrentFlags::SEQUENTIAL_DOWNLOAD));
    // The hybrid torrent has pad files between the real ones: four entries.
    h.prioritize_files(&[4, 0, 4, 0]).unwrap();
    // A finished torrent keeps every file at normal priority; the call must still succeed.
    assert_eq!(h.file_priorities().unwrap().len(), 4);
    h.set_piece_priority(0, 7).unwrap();
    // Seeds ignore piece priorities; the call must succeed and read back a valid priority.
    assert!(h.piece_priority(0).unwrap() <= 7);
    let pos = h.queue_position().unwrap();
    h.queue_position_top().unwrap();
    h.queue_position_bottom().unwrap();
    h.queue_position_up().unwrap();
    h.queue_position_down().unwrap();
    assert!(pos >= -1);
}

#[test]
fn test_trackers_and_web_seeds() {
    let (_d, _s, h, _t) = setup();
    h.add_tracker("http://tracker.invalid/announce", 0).unwrap();
    assert_eq!(h.trackers().unwrap().len(), 1);
    h.replace_trackers(&[Tracker {
        url: "http://b.invalid/a".into(),
        tier: 2,
    }])
    .unwrap();
    let t = h.trackers().unwrap();
    assert_eq!((t[0].url.as_str(), t[0].tier), ("http://b.invalid/a", 2));
    h.add_url_seed("http://seed.invalid/").unwrap();
    h.remove_url_seed("http://seed.invalid/").unwrap();
}

#[test]
fn test_actions_post_alerts_and_progress_is_complete() {
    let (_d, s, h, _t) = setup();
    h.force_recheck().unwrap();
    let (ok, _) = wait_for_alert(&s, Duration::from_secs(30), |a| {
        matches!(a.kind, AlertKind::TorrentChecked)
    });
    assert!(ok);
    h.post_status(StatusFlags::ALL).unwrap();
    h.post_peer_info().unwrap();
    let (got, _) = wait_for_alert(&s, Duration::from_secs(30), |a| {
        matches!(a.kind, AlertKind::PeerInfoList { .. })
    });
    assert!(got);
    s.post_torrent_updates(StatusFlags::ALL).unwrap();
    s.post_session_stats().unwrap();
    let (stats, _) = wait_for_alert(
        &s,
        Duration::from_secs(30),
        |a| matches!(&a.kind, AlertKind::SessionStats { counters } if !counters.is_empty()),
    );
    assert!(stats);
    assert_eq!(
        h.file_progress(false).unwrap(),
        vec![100_000, 14_688, 60_000, 5_536]
    );
    h.read_piece(0).unwrap();
    let (rp, alerts) = wait_for_alert(&s, Duration::from_secs(30), |a| {
        matches!(a.kind, AlertKind::ReadPiece { .. })
    });
    assert!(rp);
    if let Some(AlertKind::ReadPiece { data, .. }) = alerts.last().map(|a| &a.kind) {
        assert_eq!(data.len(), 16 * 1024);
    }
    h.force_reannounce(0, -1).unwrap();
    h.force_dht_announce().unwrap();
    h.flush_cache().unwrap();
    h.clear_error().unwrap();
    assert!(h.need_save_resume_data().is_ok());
}

#[test]
fn test_session_lookup_state_and_settings() {
    let (_d, s, h, t) = setup();
    assert_eq!(s.torrents().len(), 1);
    assert_eq!(s.find_torrent(h.info_hash().unwrap()).unwrap(), h);
    assert!(s.find_torrent(InfoHash::from_v1([9; 20])).is_none());
    assert!(!s.is_dht_running());
    s.pause().unwrap();
    assert!(s.is_paused());
    s.resume().unwrap();
    assert!(!s.is_paused());
    assert_eq!(s.ssl_listen_port(), 0);
    let mut pack = s.settings().unwrap();
    pack.set_int(rlibtorrent::settings::ints::UPLOAD_RATE_LIMIT, 12345)
        .unwrap();
    s.apply_settings(&pack).unwrap();
    assert_eq!(
        s.settings()
            .unwrap()
            .get_int(rlibtorrent::settings::ints::UPLOAD_RATE_LIMIT)
            .unwrap(),
        12345
    );
    let state = s.save_state().unwrap();
    let s2 = rlibtorrent::Session::from_state(&state, Some(&common::loopback_settings())).unwrap();
    assert!(s2.torrents().is_empty());
    let mut p = AddTorrentParams::from_bytes(&t).unwrap();
    p.set_save_path("/tmp").unwrap();
    s2.async_add_torrent(&p).unwrap();
    let (added, _) = wait_for_alert(&s2, Duration::from_secs(30), |a| {
        matches!(a.kind, AlertKind::AddTorrent { .. })
    });
    assert!(added);
    assert!(format!("{s:?}").contains("Session"));
}

#[test]
fn test_removed_torrent_handles_fail_cleanly_and_threads_can_share_handles() {
    let (_d, s, h, _t) = setup();
    let h2 = h.clone();
    let worker = std::thread::spawn(move || h2.status().map(|st| st.num_pieces));
    assert_eq!(worker.join().unwrap().unwrap(), 11);
    s.remove_torrent(&h, RemoveFlags::NONE).unwrap();
    let (gone, _) = wait_for_alert(&s, Duration::from_secs(30), |a| {
        matches!(a.kind, AlertKind::TorrentRemoved { .. })
    });
    assert!(gone);
    wait_until_invalid(&h);
    assert!(matches!(h.pause(), Err(Error::InvalidHandle)));
    assert!(matches!(h.trackers(), Err(Error::InvalidHandle)));
    assert!(matches!(h.announce_entries(), Err(Error::InvalidHandle)));
    assert!(matches!(h.url_seeds(), Err(Error::InvalidHandle)));
    assert!(matches!(h.info_hash(), Err(Error::InvalidHandle)));
    assert!(!format!("{h:?}").is_empty());
}

/// `torrent_file_with_hashes` returns metadata with the same identity as `torrent_info`, rebuilt with the
/// trackers and web seeds the live torrent holds (jlibtorrent `torrentFileWithHashes`).
#[test]
fn test_torrent_file_with_hashes_matches_the_torrent() {
    let (_d, _s, h, _t) = setup();
    h.add_tracker("http://tracker.invalid/announce", 0).unwrap();
    h.add_url_seed("http://seed.invalid/files/").unwrap();
    let plain = h.torrent_info().unwrap().unwrap();
    let with = h.torrent_file_with_hashes().unwrap().unwrap();
    assert_eq!(with.info_hash(), plain.info_hash());
    assert_eq!(with.name(), plain.name());
    assert_eq!(with.trackers().len(), 1);
    assert_eq!(with.web_seeds().len(), 1);
}

/// The peer networks chosen in the params are kept by the torrent (jlibtorrent `peerNetworks()`), appear in
/// its flags, and a `.i2p` tracker marks it as an I2P torrent.
#[test]
fn test_peer_networks_and_i2p_flag_follow_the_params() {
    use rlibtorrent::PeerNetworks;
    let (dir, session, plain, t) = setup();
    assert_eq!(plain.peer_networks(), PeerNetworks::Auto);
    assert!(!plain.is_i2p_torrent());
    assert!(!plain.has_flag(TorrentFlags::PAUSED));
    // A second session so the same payload can be added again with other options.
    drop(session);
    let session = loopback_session();
    let mut p = AddTorrentParams::from_bytes(&t).unwrap();
    p.set_save_path(dir.path().to_str().unwrap()).unwrap();
    p.set_peer_networks(PeerNetworks::I2pOnly);
    p.add_tracker("http://tracker.example.i2p/announce", 0)
        .unwrap();
    let h = session.add_torrent(&p).unwrap();
    assert_eq!(h.peer_networks(), PeerNetworks::I2pOnly);
    assert!(h.has_flag(TorrentFlags::ALLOW_I2P_PEERS));
    assert!(!h.has_flag(TorrentFlags::ALLOW_CLEARNET_PEERS));
    assert!(h.is_i2p_torrent(), "a .i2p tracker sets the flag on add");
    // The choice is saved with the resume data and applied again when read back.
    h.save_resume_data(rlibtorrent::ResumeDataFlags::NONE)
        .unwrap();
    let (ok, alerts) = wait_for_alert(&session, Duration::from_secs(10), |a| {
        matches!(a.kind, AlertKind::SaveResumeData { .. })
    });
    assert!(ok, "{} alerts, none with resume data", alerts.len());
    let AlertKind::SaveResumeData { params, .. } = &alerts.last().unwrap().kind else {
        unreachable!()
    };
    let again = AddTorrentParams::from_resume_data(&params.write_resume_data().unwrap()).unwrap();
    assert_eq!(again.peer_networks(), PeerNetworks::I2pOnly);
}

/// Handle identity: equal handles share an id and hash, an invalid handle has id 0, and a set of handles
/// deduplicates clones (jlibtorrent `equals`, `hashCode`, `id`).
#[test]
fn test_handle_identity_id_and_hash_agree() {
    let (_d, _s, h, _t) = setup();
    let copy = h.clone();
    assert_eq!(h, copy);
    assert_eq!(h.id(), copy.id());
    assert_ne!(h.id(), 0);
    let set: std::collections::HashSet<_> = [h.clone(), copy].into_iter().collect();
    assert_eq!(set.len(), 1);
    assert_eq!(h.info_hash().unwrap(), h.info_hash().unwrap());
}

/// Removal leaves the session before the last reference necessarily expires.
#[test]
fn test_in_session_tracks_removal() {
    let (_dir, s, h, _) = setup();
    assert!(h.in_session());
    s.remove_torrent(&h, RemoveFlags::NONE).unwrap();
    assert!(!h.in_session());
    assert!(
        wait_for_alert(&s, Duration::from_secs(10), |a| matches!(
            a.kind,
            AlertKind::TorrentRemoved { .. }
        ))
        .0
    );
    assert!(!h.in_session());
    wait_until_invalid(&h);
    assert!(!h.in_session());
}

/// Reject invalid requests synchronously, even on a seed.
#[test]
fn test_handle_piece_and_file_bounds() {
    let (_dir, _s, h, _) = setup();
    let files = h.file_priorities().unwrap();
    // The calls that do not block leave the range check to libtorrent, which ignores them.
    for i in [11, -1] {
        h.read_piece(i).unwrap();
        h.set_piece_deadline(i, 100, false).unwrap();
        h.reset_piece_deadline(i).unwrap();
        h.set_piece_priority(i, 1).unwrap();
        assert_ne!(h.piece_priority(i).unwrap(), 1);
        assert!(h.add_piece(i, &[], false).is_err());
        assert!(!h.have_piece(i).unwrap());
    }
    for i in [4, -1] {
        h.rename_file(i, "new").unwrap();
        assert_eq!(h.file_priority(i).unwrap(), 0);
    }
    assert_eq!(h.file_priorities().unwrap(), files);
    assert!(h.rename_file(0, "").is_err());
    assert!(h.set_piece_priority(0, 8).is_err());
}

/// Piece injection requires exactly the request length.
#[test]
fn test_add_piece_length() {
    let (_dir, _s, h, _) = setup();
    for len in [16385, 16383, 0] {
        assert!(h.add_piece(0, &vec![0; len], false).is_err());
    }
}

/// The live setters use the same URL rules as add_torrent_params.
#[test]
fn test_live_url_input() {
    let (_dir, _s, h, _) = setup();
    assert!(h.add_tracker("bad", 0).is_err());
    assert!(h
        .replace_trackers(&[Tracker {
            url: "bad".into(),
            tier: 0
        }])
        .is_err());
    let seed = "http://127.0.0.1/a b/";
    h.add_url_seed(seed).unwrap();
    assert_eq!(h.url_seeds().unwrap(), ["http://127.0.0.1/a%20b/"]);
    h.remove_url_seed(seed).unwrap();
    assert!(h.url_seeds().unwrap().is_empty());
}

/// SessionLeechTest#addPieceNeverOverwritesAPieceWeHave.
#[test]
fn test_add_piece_never_overwrites_a_piece_we_have() {
    const PIECE: usize = 16384;
    const TIMEOUT: Duration = Duration::from_secs(10);
    let src = TempDir::new("piece-source");
    let dst = TempDir::new("piece-download");
    let data = bytes(40000, 106);
    let path = src.path().join("o.bin");
    std::fs::write(&path, &data).unwrap();
    let raw = CreateTorrent::new()
        .piece_size(PIECE as i32)
        .build(path)
        .unwrap();
    let s = loopback_session();
    let mut p = AddTorrentParams::from_bytes(&raw).unwrap();
    p.set_save_path(dst.path().to_str().unwrap()).unwrap();
    let h = s.add_torrent(&p).unwrap();
    assert!(wait_for_alert(&s, TIMEOUT, |a| matches!(a.kind, AlertKind::TorrentChecked)).0);
    h.add_piece(0, &data[..PIECE], false).unwrap();
    assert!(
        wait_for_alert(&s, TIMEOUT, |a| matches!(
            a.kind,
            AlertKind::PieceFinished { piece: 0 }
        ))
        .0
    );
    assert!(h.have_piece(0).unwrap());

    for overwrite in [true, false] {
        h.add_piece(0, &[0x5a; PIECE], overwrite).unwrap();
    }
    // Piece 1 orders both attempts before the flush on the network thread.
    h.add_piece(1, &data[PIECE..2 * PIECE], false).unwrap();
    let check = |a: &rlibtorrent::Alert| {
        assert!(!matches!(a.kind, AlertKind::HashFailed { piece: 0 }));
    };
    assert!(
        wait_for_alert(&s, TIMEOUT, |a| {
            check(a);
            matches!(a.kind, AlertKind::PieceFinished { piece: 1 })
        })
        .0
    );
    h.flush_cache().unwrap();
    assert!(
        wait_for_alert(&s, TIMEOUT, |a| {
            check(a);
            a.type_name() == Some("cache_flushed_alert")
        })
        .0
    );
    assert!(h.have_piece(0).unwrap());
    let disk = std::fs::read(dst.path().join("o.bin")).unwrap();
    assert_eq!(&disk[..PIECE], &data[..PIECE]);
}

/// The live API clamps tiers like the engine does when loading params.
#[test]
fn test_live_tracker_tiers() {
    let (_dir, _s, h, _) = setup();
    h.add_tracker("http://127.0.0.1/low", -1).unwrap();
    h.add_tracker("http://127.0.0.1/high", 256).unwrap();
    let trackers = h.trackers().unwrap();
    assert_eq!(
        trackers
            .iter()
            .find(|t| t.url.ends_with("/low"))
            .unwrap()
            .tier,
        0
    );
    assert_eq!(
        trackers
            .iter()
            .find(|t| t.url.ends_with("/high"))
            .unwrap()
            .tier,
        255
    );
}

/// Vector priority updates cannot address nonexistent pieces or exceed top priority.
#[test]
fn test_piece_priority_vector_bounds() {
    let (_dir, _s, h, _) = setup();
    assert!(h.prioritize_pieces(&[4; 12]).is_err());
    assert!(h.prioritize_pieces(&[8; 11]).is_err());
    h.prioritize_pieces(&[4; 11]).unwrap();
}

/// An unknown move mode must never fall back to replacing files.
#[test]
fn test_move_storage_modes() {
    let (dir, s, h, _) = setup();
    let path = dir.path().to_str().unwrap();
    assert!(h.move_storage(path, 5).is_err());
    h.move_storage(path, 0).unwrap();
    assert!(
        wait_for_alert(&s, Duration::from_secs(10), |a| matches!(
            a.kind,
            AlertKind::StorageMoved { .. }
        ))
        .0
    );
    assert_eq!(
        std::fs::read(dir.path().join("payload/a.bin")).unwrap(),
        bytes(100_000, 3)
    );
}

/// Equal handles keep equal hashes after the torrent is gone, so a map still finds them.
#[test]
fn test_handle_hash_survives_removal() {
    let (_dir, s, h, _) = setup();
    let set: std::collections::HashSet<_> = [h.clone()].into();
    s.remove_torrent(&h, RemoveFlags::NONE).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while h.is_valid() {
        assert!(std::time::Instant::now() < deadline, "the torrent lives on");
        s.pop_alerts();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(set.contains(&h));
}

/// Without metadata nobody knows how many pieces there are.
#[test]
fn test_prioritize_pieces_needs_metadata() {
    let s = common::loopback_session();
    let mut p = AddTorrentParams::from_info_hash(rlibtorrent::InfoHash::from_v1([7; 20]));
    let dir = common::TempDir::new("no-metadata");
    p.set_save_path(dir.path().to_str().unwrap()).unwrap();
    let h = s.add_torrent(&p).unwrap();
    assert!(h.prioritize_pieces(&[]).is_err());
}

fn assert_tracker_snapshots(read: impl Fn(&rlibtorrent::TorrentHandle) -> Vec<Tracker>) {
    let (_d, _s, h, _t) = setup();
    h.pause().unwrap();
    assert!(read(&h).is_empty());
    let tracker = |tier| Tracker {
        url: format!("http://127.0.0.1/{tier}"),
        tier,
    };
    let short = [tracker(1), tracker(2)];
    let long = [tracker(3), tracker(4), tracker(5)];
    h.replace_trackers(&short).unwrap();
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            start.wait();
            for _ in 0..500 {
                for list in [long.as_slice(), short.as_slice()] {
                    h.replace_trackers(list).unwrap();
                    // Flush the asynchronous replacement before posting the next one.
                    h.flags().unwrap();
                }
            }
        });
        start.wait();
        for _ in 0..500 {
            let list = read(&h);
            assert!(
                list == short || list == long,
                "mixed tracker list: {list:?}"
            );
        }
    });
}

/// A tracker read sees one complete replacement, including its tiers.
#[test]
fn trackers_snapshot_during_replacement() {
    assert_tracker_snapshots(|h| h.trackers().unwrap());
}

/// Announce entries all belong to the same tracker list.
#[test]
fn announce_entries_snapshot_during_replacement() {
    assert_tracker_snapshots(|h| {
        h.announce_entries()
            .unwrap()
            .into_iter()
            .map(|e| Tracker {
                url: e.url,
                tier: e.tier,
            })
            .collect()
    });
}

/// Web seed reads include every attached URL.
#[test]
fn url_seeds_snapshot() {
    let (_d, _s, h, _t) = setup();
    let seeds = [
        "http://127.0.0.1/a/",
        "http://127.0.0.1/b/",
        "http://127.0.0.1/c/",
    ];
    for url in seeds {
        h.add_url_seed(url).unwrap();
    }
    assert_eq!(h.url_seeds().unwrap(), seeds);
}
