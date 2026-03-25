use flate2::read::GzDecoder;
use std::{env, fs, path::{Path, PathBuf}};
use bindgen::Builder;
use tar::Archive;

struct Library(&'static str, &'static str);

fn link_static() -> bool {
    cfg!(feature = "static-link")
}

fn lib_kind() -> &'static str {
    if link_static() { "static" } else { "dylib" }
}

fn build_zlib() -> bool {
    !cfg!(feature = "nozlib")
}

fn build_assimp() -> bool {
    cfg!(feature = "build-assimp")
}

fn lib_names() -> Vec<Library> {
    let os = os();

    let mut v = vec![Library("assimp", lib_kind())];

    if build_assimp() && build_zlib() {
        v.push(Library("zlibstatic", "static"));
    } else if os == "windows" {
        v.push(Library("zlibstatic", "dylib"));
    } else {
        v.push(Library("z", "dylib"));
    }

    if os == "linux" {
        v.push(Library("stdc++", "dylib"));
    } else if os == "macos" {
        v.push(Library("c++", "dylib"));
    }
    v
}

fn android_sysroot() -> String {
    env::var("ANDROID_SYSROOT").expect(r#"

Please specify the ANDROID_SYSROOT environmental variable when compiling for Android and set it to the NDK toolchain sysroot you wish to use.
It should be something like: $NDK/toolchains/llvm/prebuilt/$HOST/sysroot

"#)
}

fn os() -> String {
    env::var("CARGO_CFG_TARGET_OS").unwrap()
}

fn add_search_paths(dst: &Path) {
    println!("cargo:rustc-link-search=native={}", dst.join("lib").display());
    println!("cargo:rustc-link-search=native={}", dst.join("lib64").display());
    println!("cargo:rustc-link-search=native={}", dst.join("bin").display());
}

fn add_arch_cmake_flags(config: &mut cmake::Config) {
    if os() == "android" {
        let ndk = env::var("ANDROID_NDK")
            .expect("Set ANDROID_NDK to your NDK root");
        let toolchain = format!("{ndk}/build/cmake/android.toolchain.cmake");
        config.define("CMAKE_TOOLCHAIN_FILE", toolchain);
        config.define("ANDROID_NDK", ndk);
        config.define("ANDROID_PLATFORM", "24");
    }
}

fn build_from_source() {
    let mut config = cmake::Config::new("assimp");
    add_arch_cmake_flags(&mut config);
    config
        .profile("Release")
        .static_crt(true)
        .define("USE_STATIC_CRT", "ON")
        .define("BUILD_SHARED_LIBS", if link_static() { "OFF" } else { "ON" })
        .define("ASSIMP_BUILD_ASSIMP_TOOLS", "OFF")
        .define("ASSIMP_BUILD_TESTS", "OFF")
        .define("ASSIMP_BUILD_ZLIB", if build_zlib() { "ON" } else { "OFF" })
        .define("ASSIMP_WARNINGS_AS_ERRORS", "OFF")
        .define("LIBRARY_SUFFIX", "");

    let dst = config.build();
    add_search_paths(&dst);
}

fn link_from_package() {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let target = env::var("TARGET").unwrap();
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let archive = format!("russimp-{version}-{target}-{kind}.tar.gz", kind = lib_kind());
    let package_dir = env::var("RUSSIMP_PACKAGE_DIR").map(PathBuf::from).unwrap_or_else(|_| out_dir.clone());
    let archive_path = package_dir.join(&archive);

    if fs::File::open(&archive_path).is_err() {
        let url = format!("https://github.com/Kek5chen/russimp-sys-ng/releases/download/v{version}/{archive}");
        let bytes = reqwest::blocking::get(url).unwrap().bytes().unwrap();
        fs::write(&archive_path, bytes).unwrap();
    }

    let dst = out_dir.join(lib_kind());

    Archive::new(GzDecoder::new(fs::File::open(&archive_path).unwrap()))
        .unpack(&dst)
        .unwrap();

    add_search_paths(&dst);
}

fn ensure_config_header() -> bool {
    let path = Path::new("assimp/include/assimp/config.h");
    if path.exists() { false } else { _ = fs::write(path, ""); true }
}

fn generate_bindings(include_dir: &Path) {
    let mut builder = bindgen::builder();
    builder = builder.header("wrapper.h")
        .clang_arg(format!("-I{}", include_dir.display()))
        .clang_arg("-Iassimp/include")
        .parse_callbacks(Box::new(bindgen::CargoCallbacks::new()))
        .allowlist_type("ai.*")
        .allowlist_function("ai.*")
        .allowlist_var("ai.*")
        .allowlist_var("AI_.*")
        .derive_partialeq(true)
        .derive_eq(true)
        .derive_hash(true)
        .derive_debug(true);

    builder = add_arch_bindgen_flags(builder);

    builder.generate()
        .unwrap()
        .write_to_file(PathBuf::from(env::var("OUT_DIR").unwrap()).join("bindings.rs"))
        .unwrap();
}

fn add_arch_bindgen_flags(mut builder: Builder) -> Builder {
    if os() == "android" {
        let triplet = env::var("TARGET").unwrap();
        let sysroot = android_sysroot();

        builder = builder.clang_arg(format!("--sysroot={sysroot}"))
            .clang_arg(format!("--target={triplet}"))
    }

    builder
}

fn main() {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    if os() == "macos" {
        if env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "aarch64" {
            println!("cargo:rustc-link-search=native=/opt/homebrew/lib/");
        } else {
            println!("cargo:rustc-link-search=native=/opt/brew/lib/");
        }
    }
    if build_assimp() {
        build_from_source();
    } else if cfg!(feature = "prebuilt") {
        link_from_package();
    }
    ensure_config_header();
    generate_bindings(&out_dir.join(lib_kind()).join("include"));

    _ = built::write_built_file();

    for Library(n, k) in lib_names() {
        println!("cargo:rustc-link-lib={k}={n}");
    }
}

