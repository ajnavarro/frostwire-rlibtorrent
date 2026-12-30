/*
 * rlt.hpp: the libtorrent objects behind the handles of rlt.h, for C++ of other crates.
 *
 * MIT, Copyright FrostWire, LLC. libtorrent itself is BSD-3-Clause (see vendor/libtorrent/LICENSE).
 *
 * Whatever libtorrent offers only to C++ (a disk backend, a plugin, a function that rlt.h has no entry for) can be
 * written in the crate that needs it. docs/BUILD.md ("C++ of your own") says how to compile it.
 *
 *  - The code must see the same libtorrent headers and definitions as this library: take both from the build
 *    metadata of this crate (DEP_RLT_INCLUDE and DEP_RLT_DEFINES).
 *  - These functions are C++: they may throw. Catch before returning to Rust.
 *  - A reference lives as long as its handle.
 */
#ifndef RLT_HPP
#define RLT_HPP

#include "rlt.h"

#include "libtorrent/add_torrent_params.hpp"
#include "libtorrent/session.hpp"
#include "libtorrent/session_params.hpp"
#include "libtorrent/settings_pack.hpp"
#include "libtorrent/torrent_handle.hpp"

namespace rlt {

/** Starts a session with everything session_params holds, such as disk_io_constructor and extensions. To restore a
 *  session, start from libtorrent::read_session_params. Release it with rlt_session_free. */
rlt_session* new_session(libtorrent::session_params params);

libtorrent::session& native(rlt_session& s);
libtorrent::torrent_handle const& native(rlt_torrent const& t);
libtorrent::settings_pack const& native(rlt_settings const& s);
libtorrent::add_torrent_params const& native(rlt_atp const& p);
libtorrent::add_torrent_params& native(rlt_atp& p);

} // namespace rlt

#endif
