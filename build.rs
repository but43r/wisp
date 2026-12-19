#[path = "src/mark.rs"]
mod mark;
use std::{env, fs, path::PathBuf, process::Command};
fn word(buf: &mut Vec<u8>, x: u16) {
    buf.extend(x.to_le_bytes())
}
fn dword(buf: &mut Vec<u8>, x: u32) {
    buf.extend(x.to_le_bytes())
}
// Write a Win32 .res record directly so the glyph is shared with the renderer.
fn resource(buf: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    dword(buf, data.len() as u32);
    dword(buf, 32);
    for x in [
        65535,
        kind,
        65535,
        id,
        0,
        0,
        if kind == 0 { 0 } else { 0x1030 },
        0,
        0,
        0,
        0,
        0,
    ] {
        word(buf, x)
    }
    buf.extend(data);
    while !buf.len().is_multiple_of(4) {
        buf.push(0)
    }
}
fn utf16(t: &str) -> Vec<u8> {
    t.encode_utf16()
        .chain(Some(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}
// VS_VERSIONINFO stores text lengths in UTF-16 units and binary lengths in bytes.
fn block(key: &str, value: &[u8], text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0; 2];
    word(&mut b, (value.len() / if text { 2 } else { 1 }) as u16);
    word(&mut b, text as u16);
    b.extend(utf16(key));
    for bytes in std::iter::once(value).chain(children.iter().map(Vec::as_slice)) {
        while !b.len().is_multiple_of(4) {
            b.push(0)
        }
        b.extend(bytes)
    }
    let len = b.len() as u16;
    b[..2].copy_from_slice(&len.to_le_bytes());
    b
}
fn version() -> Vec<u8> {
    let v = env!("CARGO_PKG_VERSION");
    let fields = [
        ("FileDescription", "Wisp Office metadata cleaner"),
        ("ProductName", "Wisp"),
        ("OriginalFilename", "Wisp.exe"),
        ("ProductVersion", v),
        ("FileVersion", v),
    ]
    .map(|(key, t)| block(key, &utf16(t), true, &[]));
    let strings = block(
        "StringFileInfo",
        &[],
        true,
        &[block("040904B0", &[], true, &fields)],
    );
    let language = block(
        "VarFileInfo",
        &[],
        true,
        &[block("Translation", &[9, 4, 176, 4], false, &[])],
    );
    let mut fixed = vec![];
    let ver = |s: &str| s.parse::<u32>().unwrap();
    let high = (ver(env!("CARGO_PKG_VERSION_MAJOR")) << 16) | ver(env!("CARGO_PKG_VERSION_MINOR"));
    let low = ver(env!("CARGO_PKG_VERSION_PATCH")) << 16;
    for i in [
        0xfeef04bd, 0x10000, high, low, high, low, 63, 0, 0x40004, 1, 0, 0, 0,
    ] {
        dword(&mut fixed, i)
    }
    block("VS_VERSION_INFO", &fixed, false, &[strings, language])
}
fn main() {
    println!("cargo:rerun-if-changed=src/mark.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut res = vec![];
    resource(&mut res, 0, 0, &[]);
    let dims = [16, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut group = vec![];
    for x in [0, 1, dims.len() as u16] {
        word(&mut group, x)
    }
    let mut ico = group.clone();
    let mut images = Vec::new();
    for (i, n) in dims.into_iter().enumerate() {
        let data = mark::mark(n).encode_png().unwrap();
        let id = 10 + i as u16;
        resource(&mut res, 3, id, &data);
        for header in [&mut group, &mut ico] {
            header.extend([n as u8, n as u8, 0, 0]);
            word(header, 1);
            word(header, 32);
            dword(header, data.len() as u32);
        }
        dword(&mut ico, (6 + 16 * dims.len() + images.len()) as u32);
        images.extend(data);
        word(&mut group, id)
    }
    ico.extend(images);
    fs::write(out.join("Wisp.ico"), ico).unwrap();
    mark::mark(128).save_png(out.join("Wisp.png")).unwrap();
    resource(&mut res, 14, 1, &group);
    resource(&mut res, 16, 1, &version());
    let path = out.join("wisp.res");
    fs::write(&path, res).unwrap();
    if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "gnu" {
        let obj = out.join("wisp.o");
        assert!(Command::new("windres")
            .args(["-J", "res", "-O", "coff", "-i"])
            .arg(path)
            .arg("-o")
            .arg(&obj)
            .status()
            .unwrap()
            .success());
        // Some GNU windres versions leave the code page and reserved fields of
        // IMAGE_RESOURCE_DATA_ENTRY uninitialized when reading binary .res.
        let mut data = fs::read(&obj).unwrap();
        let read = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize;
        assert_eq!(&data[20..25], b".rsrc");
        let base = read(40);
        let reloc = read(44);
        let count = u16::from_le_bytes(data[52..54].try_into().unwrap()) as usize;
        let entries: Vec<_> = (0..count).map(|i| base + read(reloc + i * 10)).collect();
        for entry in entries {
            data[entry + 8..entry + 16].fill(0)
        }
        fs::write(&obj, data).unwrap();
        println!("cargo:rustc-link-arg={}", obj.display());
    } else {
        println!("cargo:rustc-link-arg={}", path.display())
    }
}
