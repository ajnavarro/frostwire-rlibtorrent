# Builds the pinned libtorrent (static) and the rlt C ABI shim (static) for rlibtorrent-sys/build.rs.
# MIT, Copyright FrostWire, LLC. libtorrent is BSD-3-Clause (vendor/libtorrent/LICENSE).
cmake_minimum_required(VERSION 3.16)
project(rlt_native CXX C)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

set(RLT_LIBTORRENT_DIR "" CACHE PATH "libtorrent source tree")
option(RLT_WEBTORRENT "build libtorrent with WebTorrent (needs vendor/libtorrent/deps/libdatachannel)" OFF)

set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
set(build_tests OFF CACHE BOOL "" FORCE)
set(build_examples OFF CACHE BOOL "" FORCE)
set(build_tools OFF CACHE BOOL "" FORCE)
set(python-bindings OFF CACHE BOOL "" FORCE)
set(deprecated-functions OFF CACHE BOOL "" FORCE)
set(webtorrent ${RLT_WEBTORRENT} CACHE BOOL "" FORCE)

add_subdirectory(${RLT_LIBTORRENT_DIR} libtorrent EXCLUDE_FROM_ALL)

add_library(rlt STATIC rlt.cpp)
target_include_directories(rlt PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(rlt PUBLIC torrent-rasterbar)
set(RLT_LT_REVISION "unknown" CACHE STRING "git revision of the libtorrent sources")
target_compile_definitions(rlt PRIVATE RLT_LT_REVISION="${RLT_LT_REVISION}")

# What other C++ needs to use the same headers, for the metadata that build.rs emits. One file per configuration,
# because some definitions depend on it.
file(GENERATE OUTPUT ${CMAKE_CURRENT_BINARY_DIR}/rlt-include-$<CONFIG>.txt
    CONTENT "$<REMOVE_DUPLICATES:$<TARGET_PROPERTY:rlt,INTERFACE_INCLUDE_DIRECTORIES>>")
file(GENERATE OUTPUT ${CMAKE_CURRENT_BINARY_DIR}/rlt-defines-$<CONFIG>.txt
    CONTENT "$<TARGET_PROPERTY:rlt,INTERFACE_COMPILE_DEFINITIONS>")
