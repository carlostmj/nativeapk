cmake_minimum_required(VERSION 3.20)
project(nativeapk_core VERSION 0.1.0 LANGUAGES CXX)

find_package(ZLIB REQUIRED)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

add_library(na_native STATIC
    src/platform_detect.cpp
    src/asset_bridge.cpp
    src/bionic_bridge.cpp
    src/jni_bridge.cpp
    src/native_activity.cpp
    src/gles_bridge.cpp
    src/input_audio_bridge.cpp
    src/arm64_decoder.cpp
    src/elf_loader.cpp
    src/na_native.cpp
)

target_include_directories(na_native
    PUBLIC
        ${CMAKE_CURRENT_SOURCE_DIR}/include
)

if(WIN32)
    target_link_libraries(na_native PUBLIC opengl32 gdi32 user32 winmm ZLIB::ZLIB)
else()
    target_link_libraries(na_native PUBLIC ZLIB::ZLIB)
endif()

if(MSVC)
    target_compile_options(na_native PRIVATE /W4)
else()
    target_compile_options(na_native PRIVATE -Wall -Wextra -Wpedantic)
endif()

add_executable(na_native_selftest
    src/na_native_selftest.cpp
)
target_link_libraries(na_native_selftest PRIVATE na_native)

enable_testing()
add_test(NAME na_native_selftest COMMAND na_native_selftest)
