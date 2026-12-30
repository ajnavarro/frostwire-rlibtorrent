//! How a crate adds C++ of its own to the libtorrent that `frostwire-rlibtorrent-sys` builds.
//!
//! `build.rs` compiles `native.cpp` with the headers and definitions of that build. The C++ reaches libtorrent's
//! objects through `rlt.hpp`. See "C++ of your own" in docs/BUILD.md.

use rlibtorrent_sys as sys;
use std::sync::atomic::AtomicI32;

/// What the C++ has seen. It must outlive the session.
#[repr(C)]
#[derive(Debug, Default)]
pub struct Counts {
    /// Disk backends created.
    pub disks: AtomicI32,
    /// Torrents seen by the session plugin.
    pub torrents: AtomicI32,
    /// Torrents seen by the plugin of [`example_extend`].
    pub added: AtomicI32,
}

extern "C" {
    /// Starts a session, or restores the one saved in `state` when `len` is not 0. Null when it fails.
    pub fn example_session_new(
        settings: *const sys::rlt_settings,
        state: *const u8,
        len: usize,
        counts: *const Counts,
    ) -> *mut sys::rlt_session;
    /// Gives a torrent that is going to be added a plugin.
    pub fn example_extend(params: *mut sys::rlt_atp, counts: *const Counts);
    /// Announces the torrent to the local network now.
    pub fn example_announce_locally(torrent: *const sys::rlt_torrent) -> i32;
}
