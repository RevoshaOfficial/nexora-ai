//! Build steps for the app (Freefall.exe), no tools beyond Cargo:
//!
//! 1. The page: every file in `ui/` (not the .md notes) goes into the binary
//!    with `include_bytes!`, listed in `$OUT_DIR/ui_files.rs`. The app serves
//!    them from memory, so nothing in the install folder changes the page.
//! 2. The icon: `assets/freefall.ico` becomes a Windows resource file
//!    (`$OUT_DIR/freefall.res`, written here byte by byte: no rc.exe needed)
//!    that the linker puts into Freefall.exe only. Windows MSVC targets only.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    ui_files(&manifest.join("ui"), &out.join("ui_files.rs"));

    let ico = manifest.join("assets").join("freefall.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    let windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if windows && msvc {
        let bytes = fs::read(&ico).expect("assets/freefall.ico");
        let res = out.join("freefall.res");
        fs::write(&res, icon_res(&bytes).expect("assets/freefall.ico is not a valid .ico")).expect("write .res");
        println!("cargo:rustc-link-arg-bin=Freefall={}", res.display());
    }
}

fn ui_files(dir: &Path, out: &Path) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("clients/windows/ui")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.ends_with(".md") && !n.starts_with('.'))
        .collect();
    names.sort();
    let mut code = String::from(
        "/// The page's files, served from memory (build.rs).\npub static UI_FILES: &[(&str, &[u8])] = &[\n",
    );
    for name in &names {
        let path = dir.join(name);
        println!("cargo:rerun-if-changed={}", path.display());
        code.push_str(&format!(
            "    ({name:?}, include_bytes!({:?})),\n",
            path.display().to_string()
        ));
    }
    code.push_str("];\n");
    fs::write(out, code).expect("write ui_files.rs");
}

/// A .res file with the .ico's images as RT_ICON 1..n and one RT_GROUP_ICON 1.
fn icon_res(ico: &[u8]) -> Option<Vec<u8>> {
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    let u16_at = |i: usize| Some(u16::from_le_bytes(ico.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_le_bytes(ico.get(i..i + 4)?.try_into().ok()?));
    if u16_at(0)? != 0 || u16_at(2)? != 1 {
        return None;
    }
    let count = u16_at(4)? as usize;
    let mut res = Vec::new();
    // Every .res file starts with an empty entry.
    resource(&mut res, 0, 0, 0, &[]);
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes());
    group.extend_from_slice(&(count as u16).to_le_bytes());
    for n in 0..count {
        let e = 6 + n * 16;
        let size = u32_at(e + 8)? as usize;
        let offset = u32_at(e + 12)? as usize;
        let image = ico.get(offset..offset + size)?;
        let id = (n + 1) as u16;
        resource(&mut res, RT_ICON, id, 0x1010, image);
        group.extend_from_slice(ico.get(e..e + 8)?); // width, height, colours, reserved, planes, bits
        group.extend_from_slice(&(size as u32).to_le_bytes());
        group.extend_from_slice(&id.to_le_bytes());
    }
    resource(&mut res, RT_GROUP_ICON, 1, 0x1030, &group);
    Some(res)
}

/// One RESOURCEHEADER (type and name as ordinals, US English) and its data,
/// each padded to four bytes.
fn resource(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    let mut h = Vec::with_capacity(32);
    h.extend_from_slice(&(data.len() as u32).to_le_bytes());
    h.extend_from_slice(&32u32.to_le_bytes());
    for ordinal in [kind, name] {
        h.extend_from_slice(&0xFFFFu16.to_le_bytes());
        h.extend_from_slice(&ordinal.to_le_bytes());
    }
    h.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    h.extend_from_slice(&flags.to_le_bytes());
    let language: u16 = if kind == 0 { 0 } else { 0x0409 };
    h.extend_from_slice(&language.to_le_bytes());
    h.extend_from_slice(&0u32.to_le_bytes()); // Version
    h.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    res.extend_from_slice(&h);
    res.extend_from_slice(data);
    while res.len() % 4 != 0 {
        res.push(0);
    }
}
