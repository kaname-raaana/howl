//! Builds the vendored RNNoise, which rnnoise/update.sh regenerates, and
//! on iOS the app's side of the call's Live Activity.

use std::env::var;
use std::path::Path;

fn main() {
    if var("CARGO_CFG_TARGET_OS").unwrap() == "ios" {
        swift_call_activity();
    }
    let dir = Path::new("rnnoise");
    println!("cargo::rerun-if-changed={}", dir.display());
    let src = dir.join("src");
    let mut sources = vec![
        "denoise.c",
        "rnn.c",
        "pitch.c",
        "kiss_fft.c",
        "celt_lpc.c",
        "nnet.c",
        "nnet_default.c",
        "parse_lpcnet_weights.c",
        "rnnoise_data.c",
        "rnnoise_tables.c",
    ];
    let mut base = cc::Build::new();
    base.include(dir.join("include"))
        .include(&src)
        // RNNoise writes `restrict` and `inline`, which MSVC's default C
        // mode rejects.
        .std("c11")
        // The model comes from weights.bin, so the 140k-line array file is
        // not built.
        .define("USE_WEIGHTS_FILE", None)
        // The audio callback runs RNNoise; unoptimized it would not keep up
        // in a debug build of the app.
        .opt_level(2)
        // Upstream code: its warnings are not ours to fix.
        .warnings(false);
    let compiler = base.get_compiler();
    let msvc = compiler.is_like_msvc();
    let alloc = dir.join("alloc.h");
    match msvc {
        true => base.flag(format!("/FI{}", alloc.display())),
        false => base.flag("-include").flag(&alloc),
    };
    let mut simd = Vec::new();
    // Every x86_64 CPU has SSE2, which RNNoise's base build uses. Its SSE4.1
    // and AVX2 builds come in their own objects, and rnn_select_arch in
    // denoise.rs picks one when a state is created.
    if var("CARGO_CFG_TARGET_ARCH").unwrap() == "x86_64" {
        base.define("RNN_ENABLE_X86_RTCD", None);
        sources.push("x86/x86_dnn_map.c");
        if msvc {
            // MSVC defines no SSE macros. Upstream's OPUS_X86_MAY_HAVE_SSE2
            // would define this one but also include opus_defines.h, which
            // RNNoise does not ship.
            base.define("__SSE2__", None);
        }
        // cl.exe has no -m flags, so its macros stand in for what each one
        // implies: without __SSSE3__ and __FMA__, vec_avx.h falls back to
        // slower code. clang-cl takes the -m flags and needs them, as it
        // rejects intrinsics that its target features do not cover.
        let cl = msvc && !compiler.is_like_clang_cl();
        let levels: [(&str, &[&str], &[&str]); 2] = [
            (
                "x86/nnet_sse4_1.c",
                &["-msse4.1"],
                &["/D__SSE4_1__", "/D__SSSE3__"],
            ),
            (
                "x86/nnet_avx2.c",
                &["-mavx", "-mfma", "-mavx2"],
                &["/arch:AVX2", "/D__FMA__"],
            ),
        ];
        for (file, gnu, ms) in levels {
            let mut build = base.clone();
            for flag in if cl { ms } else { gnu } {
                build.flag(flag);
            }
            simd.extend(build.file(src.join(file)).compile_intermediates());
        }
    }
    base.files(sources.iter().map(|f| src.join(f)))
        .objects(simd)
        .compile("rnnoise");
}

/// Builds ios/Call into a static library that the app links, as
/// ActivityKit has only a Swift API.
fn swift_call_activity() {
    use std::path::PathBuf;
    use std::process::Command;
    let sim = var("CARGO_CFG_TARGET_ABI").unwrap_or_default() == "sim";
    let arch = match var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64".to_owned(),
        other => other.to_owned(),
    };
    // MinimumOSVersion in apps/mobile/nsh.json.
    let (sdk_name, triple) = match sim {
        true => ("iphonesimulator", format!("{arch}-apple-ios17.0-simulator")),
        false => ("iphoneos", format!("{arch}-apple-ios17.0")),
    };
    let xcrun = |args: &[&str]| {
        let out = Command::new("xcrun").args(args).output().expect("xcrun");
        assert!(out.status.success(), "xcrun {args:?} failed");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let sdk = xcrun(&["--sdk", sdk_name, "--show-sdk-path"]);
    let swiftc = xcrun(&["--sdk", sdk_name, "-f", "swiftc"]);
    let crate_dir = var("CARGO_MANIFEST_DIR").unwrap();
    let out = PathBuf::from(var("OUT_DIR").unwrap());
    let sources = ["ios/Call/CallActivity.swift", "ios/Call/Bridge.swift"];
    for source in sources {
        println!("cargo::rerun-if-changed={source}");
    }
    let status = Command::new(&swiftc)
        .args([
            "-wmo",
            "-parse-as-library",
            "-emit-library",
            "-static",
            "-O",
        ])
        .args(["-swift-version", "5", "-module-name", "HowlCall"])
        .args(["-target", &triple, "-sdk", &sdk])
        // No path of this machine in a package.
        .arg("-file-prefix-map")
        .arg(format!("{crate_dir}=crates/howl-audio"))
        .args(sources)
        .arg("-o")
        .arg(out.join("libhowl_call.a"))
        .current_dir(&crate_dir)
        .status()
        .expect("swiftc");
    assert!(status.success(), "swiftc failed");
    println!("cargo::rustc-link-search=native={}", out.display());
    println!("cargo::rustc-link-lib=static=howl_call");
    // The Swift runtime and overlays: the system's, which the objects name
    // by autolink, and the toolchain's back-deployment shims.
    let toolchain = Path::new(&swiftc).parent().unwrap().parent().unwrap();
    println!("cargo::rustc-link-search=native={sdk}/usr/lib/swift");
    println!(
        "cargo::rustc-link-search=native={}",
        toolchain.join("lib/swift").join(sdk_name).display()
    );
}
