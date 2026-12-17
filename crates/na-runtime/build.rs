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
    println!("cargo:rerun-if-changed=../../native/include/na_no_exceptions.hpp");
    println!("cargo:rerun-if-changed=../../native/dynarmic_compat/boost/variant.hpp");

    let target = std::env::var("TARGET").unwrap_or_default();
    let use_dynarmic = target == "x86_64-pc-windows-gnu";
    let mut dynarmic_lib_dir = None;
    println!("cargo:rerun-if-env-changed=Boost_INCLUDE_DIR");
    if use_dynarmic {
        let boost_include = std::env::var("Boost_INCLUDE_DIR").unwrap_or_else(|_| {
            panic!("Dynarmic ARM64 translation requires Boost headers. Set Boost_INCLUDE_DIR to the Boost include directory.")
        });
        let probe = cc::Build::new().cpp(true).get_compiler();
        let c_probe = cc::Build::new().get_compiler();
        let zlib_probe = std::process::Command::new(probe.path())
            .arg("-print-file-name=libz.a")
            .output()
            .expect("failed to query the GNU toolchain for zlib");
        let zlib_archive = String::from_utf8_lossy(&zlib_probe.stdout).trim().to_owned();
        let zlib_path = std::path::Path::new(&zlib_archive);
        if !zlib_path.is_file() {
            panic!("the x86_64 GNU toolchain's static zlib (libz.a) was not found");
        }
        let zlib_lib_dir = zlib_path.parent().expect("zlib archive has no parent");
        let zlib_include = zlib_lib_dir.parent().expect("zlib lib directory has no parent").join("include");
        let mut cfg = cmake::Config::new("../../native");
        let cmake_install = cfg.generator("Ninja")
            .define("CMAKE_BUILD_TYPE", "Release")
            .define("CMAKE_POLICY_VERSION_MINIMUM", "3.5")
            .define("CMAKE_C_COMPILER", c_probe.path())
            .define("CMAKE_CXX_COMPILER", probe.path())
            .define("ZLIB_LIBRARY", zlib_path)
            .define("ZLIB_INCLUDE_DIR", zlib_include)
            .define("Boost_INCLUDE_DIR", boost_include)
            .define("DYNARMIC_TESTS", "OFF")
            .define("DYNARMIC_USE_BUNDLED_EXTERNALS", "ON")
            .define("DYNARMIC_USE_PRECOMPILED_HEADERS", "OFF")
            .define("DYNARMIC_WARNINGS_AS_ERRORS", "OFF")
            .define("DYNARMIC_FRONTENDS", "A64")
            .build_target("dynarmic")
            .build();
        dynarmic_lib_dir = Some(cmake_install.join("build"));
        println!("cargo:rerun-if-changed=../../native/vendor/dynarmic");
    }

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

    if use_dynarmic {
        build.include("../../native/dynarmic_compat");
        build.include("../../native/vendor/dynarmic/src");
        build.include(std::env::var("Boost_INCLUDE_DIR").expect("Boost_INCLUDE_DIR checked above"));
        build.define("NA_HAS_DYNARMIC", None);
        build.define("NA_DISABLE_CPP_EXCEPTIONS", None);
        build.flag_if_supported("-fno-exceptions");
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        build.cpp_link_stdlib_static(true);
    }
    build.compile("na_native");

    if let Some(lib_dir) = dynarmic_lib_dir {
        for relative in [
            "vendor/dynarmic/src/dynarmic",
            "vendor/dynarmic/externals/zydis",
            "vendor/dynarmic/externals/zydis/zycore",
            "vendor/dynarmic/externals/mcl/src",
            "vendor/dynarmic/externals/fmt",
        ] {
            println!("cargo:rustc-link-search=native={}", lib_dir.join(relative).display());
        }
        for lib in ["dynarmic", "Zydis", "Zycore", "mcl", "fmt"] {
            println!("cargo:rustc-link-lib=static={lib}");
        }
        let compiler = cc::Build::new().cpp(true).get_compiler();
        let gcc_archive = std::process::Command::new(compiler.path())
            .arg("-print-libgcc-file-name")
            .output()
            .expect("failed to locate the GNU exception runtime");
        let gcc_archive = String::from_utf8_lossy(&gcc_archive.stdout).trim().to_owned();
        if let Some(dir) = std::path::Path::new(&gcc_archive).parent() {
            println!("cargo:rustc-link-search=native={}", dir.display());
        }
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-lib=opengl32");
        println!("cargo:rustc-link-lib=gdi32");
        println!("cargo:rustc-link-lib=user32");
        println!("cargo:rustc-link-lib=winmm");
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
            let compiler = build.get_compiler();
            if let Ok(output) = std::process::Command::new(compiler.path())
                .arg("-print-file-name=libz.a")
                .output()
            {
                let candidate = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                let archive = std::path::Path::new(&candidate);
                if archive.is_file() {
                    if let Some(parent) = archive.parent() {
                        println!("cargo:rustc-link-search=native={}", parent.display());
                    }
                }
            }
            println!("cargo:rustc-link-lib=static=z");
        } else {
            println!("cargo:rustc-link-lib=z");
        }
    } else {
        println!("cargo:rustc-link-lib=z");
    }
}
