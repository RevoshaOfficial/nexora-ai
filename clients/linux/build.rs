use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=native/overlay_wayland.c");
    println!("cargo:rerun-if-changed=native/wlr-layer-shell-unstable-v1.xml");
    println!("cargo:rerun-if-changed=native/control_window.c");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    if env::var_os("CARGO_FEATURE_KDE").is_none() {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let native_dir = manifest_dir.join("native");

    let xml = native_dir.join("wlr-layer-shell-unstable-v1.xml");
    let proto_h = out_dir.join("wlr-layer-shell-client-protocol.h");
    let proto_c = out_dir.join("wlr-layer-shell-client-protocol.c");

    // 1. Generate wlr-layer-shell protocol header & glue with wayland-scanner
    let status = Command::new("wayland-scanner")
        .args(["client-header", xml.to_str().unwrap(), proto_h.to_str().unwrap()])
        .status()
        .expect("wayland-scanner not found");
    assert!(status.success(), "wayland-scanner client-header failed");

    let status = Command::new("wayland-scanner")
        .args(["private-code", xml.to_str().unwrap(), proto_c.to_str().unwrap()])
        .status()
        .expect("wayland-scanner private-code failed");
    assert!(status.success(), "wayland-scanner private-code failed");

    // 2. Query pkg-config cflags & libs for wayland-client, cairo, pangocairo
    let cflags = pkg_config(&["--cflags", "wayland-client", "cairo", "pangocairo"]);
    let libs = pkg_config(&["--libs", "wayland-client", "cairo", "pangocairo"]);

    let proto_o = out_dir.join("wlr-layer-shell-protocol.o");
    let overlay_o = out_dir.join("overlay_wayland.o");
    let lib_a = out_dir.join("libfreefall_kde_native.a");

    compile_c(&proto_c, &proto_o, &out_dir, &cflags);
    compile_c(&native_dir.join("overlay_wayland.c"), &overlay_o, &out_dir, &cflags);

    let mut objs = vec![proto_o, overlay_o];

    // Optional native GTK3 + WebKit2GTK Control Center window (when control_window.c exists)
    let win_c = native_dir.join("control_window.c");
    if win_c.is_file() {
        let gtk_cflags = pkg_config(&["--cflags", "gtk+-3.0", "webkit2gtk-4.1"]);
        let gtk_libs = pkg_config(&["--libs", "gtk+-3.0", "webkit2gtk-4.1"]);
        let win_o = out_dir.join("control_window.o");
        compile_c(&win_c, &win_o, &out_dir, &gtk_cflags);
        objs.push(win_o);
        emit_libs(&gtk_libs);
        println!("cargo:rustc-cfg=has_kde_window");
    }

    let mut ar = Command::new("ar");
    ar.arg("rcs").arg(&lib_a);
    for obj in &objs {
        ar.arg(obj);
    }
    let status = ar.status().expect("ar failed");
    assert!(status.success(), "ar rcs failed");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=freefall_kde_native");
    emit_libs(&libs);
    println!("cargo:rustc-link-lib=m");
    println!("cargo:rustc-link-lib=pthread");
}

fn pkg_config(args: &[&str]) -> Vec<String> {
    let out = Command::new("pkg-config")
        .args(args)
        .output()
        .expect("pkg-config not found");
    assert!(
        out.status.success(),
        "pkg-config {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn compile_c(src: &PathBuf, obj: &PathBuf, include_dir: &PathBuf, cflags: &[String]) {
    let mut cmd = Command::new("gcc");
    cmd.arg("-O3")
        .arg("-fPIC")
        .arg("-Wall")
        .arg("-Wextra")
        .arg(format!("-I{}", include_dir.display()))
        .args(cflags)
        .arg("-c")
        .arg(src)
        .arg("-o")
        .arg(obj);
    let status = cmd.status().expect("gcc failed");
    assert!(status.success(), "gcc failed compiling {}", src.display());
}

fn emit_libs(flags: &[String]) {
    for tok in flags {
        if let Some(lib) = tok.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={lib}");
        } else if let Some(dir) = tok.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={dir}");
        }
    }
}
