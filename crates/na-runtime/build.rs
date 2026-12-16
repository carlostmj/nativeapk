fn main() {
    println!("cargo:rerun-if-changed=../../native/src/na_native.cpp");
    println!("cargo:rerun-if-changed=../../native/src/platform_detect.cpp");
    println!("cargo:rerun-if-changed=../../native/src/asset_bridge.cpp");
    println!("cargo:rerun-if-changed=../../native/src/bionic_bridge.cpp");
    println!("cargo:rerun-if-changed=../../native/src/jni_bridge.cpp");
    println!("cargo:rerun-if-changed=../../native/src/native_activity.cpp");
    println!("cargo:rerun-if-changed=../../native/src/gles_bridge.cpp");
    println!("cargo:rerun-if-changed=../../native/src/input_audio_bridge.cpp");
    println!("cargo:rerun-if-changed=../../native/src/arm64_decoder.cpp");
    println!("cargo:rerun-if-changed=../../native/src/elf_loader.cpp");
    println!("cargo:rerun-if-changed=../../native/include/na_native.h");
    println!("cargo:rerun-if-changed=../../native/include/na_elf_types.hpp");
    println!("cargo:rerun-if-changed=../../native/include/na_assets.hpp");
    println!("cargo:rerun-if-changed=../../native/include/na_bionic.hpp");
    println!("cargo:rerun-if-changed=../../native/include/na_jni.hpp");
    println!("cargo:rerun-if-changed=../../native/include/na_native_activity.hpp");
    println!("cargo:rerun-if-changed=../../native/include/na_gles.hpp");
    println!("cargo:rerun-if-changed=../../native/include/na_input_audio.hpp");
    println!("cargo:rerun-if-changed=../../native/include/na_arm64.hpp");

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++20")
        .include("../../native/include")
        .file("../../native/src/platform_detect.cpp")
        .file("../../native/src/asset_bridge.cpp")
        .file("../../native/src/bionic_bridge.cpp")
        .file("../../native/src/jni_bridge.cpp")
        .file("../../native/src/native_activity.cpp")
        .file("../../native/src/gles_bridge.cpp")
        .file("../../native/src/input_audio_bridge.cpp")
        .file("../../native/src/arm64_decoder.cpp")
        .file("../../native/src/elf_loader.cpp")
        .file("../../native/src/na_native.cpp");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        build.cpp_link_stdlib_static(true);
    }
    build.compile("na_native");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-lib=opengl32");
        println!("cargo:rustc-link-lib=gdi32");
        println!("cargo:rustc-link-lib=user32");
        println!("cargo:rustc-link-lib=winmm");
    }
}
