//! Compiles native.cpp with the headers and definitions of the libtorrent that frostwire-rlibtorrent-sys built.

use std::env;

fn main() {
    println!("cargo:rerun-if-changed=src/native.cpp");
    let list = |name: &str| {
        let value = env::var(name).unwrap_or_default();
        value
            .split(';')
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    let mut build = cc::Build::new();
    // The warnings of the headers of Boost are not ours.
    build.cpp(true).std("c++17").warnings(false);
    build.includes(list("DEP_RLT_INCLUDE"));
    for define in list("DEP_RLT_DEFINES") {
        let (name, value) = define
            .split_once('=')
            .map_or((define.as_str(), None), |(n, v)| (n, Some(v)));
        build.define(name, value);
    }
    build.file("src/native.cpp").compile("rlt_native_example");
}
