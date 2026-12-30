// A session with a disk backend and a plugin of its own, and a call that rlt.h does not have.
#include "rlt.hpp"

#include <atomic>
#include <memory>

#include "libtorrent/extensions.hpp"

namespace lt = libtorrent;

extern "C" {

// Mirrored by Counts in lib.rs. It must outlive the session.
struct example_counts {
    std::atomic<int32_t> disks;    // disk backends created
    std::atomic<int32_t> torrents; // torrents seen by the session plugin
    std::atomic<int32_t> added;    // torrents seen by the plugin of add_torrent_params
};

} // extern "C"

namespace {

struct counter final : lt::plugin {
    explicit counter(example_counts* c) : m_counts(c) {}
    std::shared_ptr<lt::torrent_plugin> new_torrent(lt::torrent_handle const&, lt::client_data_t) override
    {
        ++m_counts->torrents;
        return {};
    }

private:
    example_counts* m_counts;
};

} // namespace

extern "C" {

// Starts a session, or restores one when `len` is not 0. Null when it fails.
rlt_session* example_session_new(const rlt_settings* settings, const uint8_t* state, size_t len, example_counts* counts)
{
    try {
        lt::session_params params;
        if (len > 0)
            params = lt::read_session_params(
                lt::span<char const>(reinterpret_cast<char const*>(state), static_cast<std::ptrdiff_t>(len)));
        params.settings = rlt::native(*settings);
        // A backend of your own is a class that implements lt::disk_interface. This one is libtorrent's, counted.
        params.disk_io_constructor = [counts](lt::io_context& io, lt::settings_interface const& s, lt::counters& c) {
            ++counts->disks;
            return lt::default_disk_io_constructor(io, s, c);
        };
        params.extensions.push_back(std::make_shared<counter>(counts));
        return rlt::new_session(std::move(params));
    } catch (...) {
        return nullptr;
    }
}

// Gives a torrent that is going to be added a plugin.
void example_extend(rlt_atp* params, example_counts* counts)
{
    rlt::native(*params).extensions.push_back(
        [counts](lt::torrent_handle const&, lt::client_data_t) -> std::shared_ptr<lt::torrent_plugin> {
            ++counts->added;
            return {};
        });
}

// Announces the torrent to the local network now.
int example_announce_locally(const rlt_torrent* torrent)
{
    try {
        rlt::native(*torrent).force_lsd_announce();
        return 0;
    } catch (...) {
        return -1;
    }
}

} // extern "C"
