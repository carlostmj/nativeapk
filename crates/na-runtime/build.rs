fn main() {
    println!("cargo:rerun-if-changed=../../native/src/na_native.cpp");
    println!("cargo:rerun-if-changed=../../native/src/platform_detect.cpp");
    println!("cargo:rerun-if-changed=../../native/include/na_native.h");

    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .include("../../native/include")
        .file("../../native/src/platform_detect.cpp")
        .file("../../native/src/na_native.cpp")
        .compile("na_native");
}
