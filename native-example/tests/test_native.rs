//! C++ outside this library reaches the session, the torrents and what is needed to create them.

use rlibtorrent::{settings::bools, settings::strings, AddTorrentParams, Session, SettingsPack};
use rlibtorrent_native_example::{
    example_announce_locally, example_extend, example_session_new, Counts,
};
use rlibtorrent_sys as sys;
use std::sync::atomic::{AtomicI32, Ordering};

fn seen(count: &AtomicI32) -> i32 {
    count.load(Ordering::SeqCst)
}

/// Settings for a session that talks to nobody.
fn quiet() -> *mut sys::rlt_settings {
    // SAFETY: the pack is live, and the names and values are C strings.
    unsafe {
        let s = sys::rlt_settings_new(0);
        assert!(!s.is_null());
        let ok = sys::rlt_settings_set_str(
            s,
            c"listen_interfaces".as_ptr(),
            c"127.0.0.1:0".as_ptr(),
        );
        assert_eq!(ok, 0);
        for name in [
            c"enable_dht",
            c"enable_lsd",
            c"enable_upnp",
            c"enable_natpmp",
        ] {
            assert_eq!(sys::rlt_settings_set_bool(s, name.as_ptr(), 0), 0);
        }
        s
    }
}

#[test]
fn own_disk_backend_and_plugins_in_new_and_restored_sessions() {
    let counts = Counts::default();
    // SAFETY: every handle is live until it is freed below, and `counts` outlives both sessions.
    unsafe {
        let settings = quiet();
        let first = example_session_new(settings, std::ptr::null(), 0, &counts);
        assert!(!first.is_null());
        assert_eq!(seen(&counts.disks), 1);

        let state = sys::rlt_session_save_state(first, u32::MAX);
        assert!(state.len > 0);
        let second = example_session_new(settings, state.data, state.len, &counts);
        assert!(!second.is_null());
        assert_eq!(seen(&counts.disks), 2);

        let params = sys::rlt_atp_new();
        let mut hash: sys::rlt_info_hash = std::mem::zeroed();
        hash.v1 = [7; 20];
        hash.has_v1 = 1;
        sys::rlt_atp_set_info_hash(params, &hash);
        let folder = std::env::temp_dir();
        let folder = std::ffi::CString::new(folder.to_str().unwrap()).unwrap();
        sys::rlt_atp_set_save_path(params, folder.as_ptr());
        example_extend(params, &counts);
        let torrent = sys::rlt_session_add_torrent(second, params);
        assert!(!torrent.is_null());
        assert_eq!(seen(&counts.torrents), 1);
        assert_eq!(seen(&counts.added), 1);
        assert_eq!(example_announce_locally(torrent), 0);

        sys::rlt_torrent_free(torrent);
        sys::rlt_atp_free(params);
        sys::rlt_session_free(second);
        sys::rlt_bytes_free(state);
        sys::rlt_session_free(first);
        sys::rlt_settings_free(settings);
    }
}

#[test]
fn a_state_that_cannot_be_read_gives_no_session() {
    let counts = Counts::default();
    let state = b"not bencoded";
    let settings = quiet();
    // SAFETY: the pack and the slice are live for the call.
    unsafe {
        let s = example_session_new(settings, state.as_ptr(), state.len(), &counts);
        assert!(s.is_null());
        sys::rlt_settings_free(settings);
    }
    assert_eq!(seen(&counts.disks), 0);
}

#[test]
fn the_safe_api_works_on_a_session_of_that_code() {
    let counts = Counts::default();
    let mut settings = SettingsPack::new();
    settings
        .set_str(strings::LISTEN_INTERFACES, "127.0.0.1:0")
        .unwrap();
    for name in [
        bools::ENABLE_DHT,
        bools::ENABLE_LSD,
        bools::ENABLE_UPNP,
        bools::ENABLE_NATPMP,
    ] {
        settings.set_bool(name, false).unwrap();
    }
    // SAFETY: the settings are live for the call, `counts` outlives the session, and only `Session` frees it.
    let session = unsafe {
        let raw = example_session_new(settings.as_ptr(), std::ptr::null(), 0, &counts);
        Session::from_raw(raw).unwrap()
    };
    // SAFETY: null is allowed.
    assert!(unsafe { Session::from_raw(std::ptr::null_mut()) }.is_err());
    assert!(!session.as_ptr().is_null());

    let hash = "0707070707070707070707070707070707070707";
    let mut params = AddTorrentParams::from_magnet(&format!("magnet:?xt=urn:btih:{hash}")).unwrap();
    params
        .set_save_path(std::env::temp_dir().to_str().unwrap())
        .unwrap();
    // SAFETY: the params are live for the call, and `counts` outlives the session.
    unsafe { example_extend(params.as_mut_ptr(), &counts) };
    let torrent = session.add_torrent(&params).unwrap();
    assert_eq!(seen(&counts.disks), 1);
    assert_eq!(seen(&counts.torrents), 1);
    assert_eq!(seen(&counts.added), 1);
    // SAFETY: the handle is live for the call.
    assert_eq!(unsafe { example_announce_locally(torrent.as_ptr()) }, 0);
}
