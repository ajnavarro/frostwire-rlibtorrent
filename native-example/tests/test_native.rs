//! C++ outside this library reaches the session, the torrents and what is needed to create them.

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
