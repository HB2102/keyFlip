//! Embeds the application icon, version information and manifest into the exe.
//!
//! Instead of depending on `rc.exe` or `windres`, this writes a compiled
//! resource file (`.res`) directly and passes it to the linker. Both MSVC's
//! `link.exe` and LLVM's `lld` accept `.res` files as input.

use std::env;
use std::fs;
use std::path::PathBuf;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;
const LANG_EN_US: u16 = 0x0409;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/keyflip.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let icon = fs::read("assets/keyflip.ico").expect("assets/keyflip.ico");
    let mut res = ResFile::new();
    add_icon(&mut res, &icon);
    res.add(RT_VERSION, 1, &version_info());
    res.add(RT_MANIFEST, 1, manifest().as_bytes());

    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("keyflip.res");
    fs::write(&out, &res.bytes).expect("write keyflip.res");
    println!("cargo:rustc-link-arg-bins={}", out.display());
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Our resource already contains the manifest.
        println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
    }
}

fn pad4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect()
}

/// Writer for the 32-bit `.res` format: a sequence of resource headers, each
/// followed by DWORD-aligned data. Type and name are always numeric ids.
struct ResFile {
    bytes: Vec<u8>,
}

impl ResFile {
    fn new() -> Self {
        let mut f = ResFile { bytes: Vec::new() };
        // A .res file starts with an empty entry (type 0, name 0).
        f.entry(0, 0, &[], 0, 0);
        f
    }

    fn add(&mut self, kind: u16, id: u16, data: &[u8]) {
        self.entry(kind, id, data, 0x1030, LANG_EN_US); // MOVEABLE | PURE | DISCARDABLE
    }

    fn entry(&mut self, kind: u16, id: u16, data: &[u8], flags: u16, lang: u16) {
        let b = &mut self.bytes;
        b.extend((data.len() as u32).to_le_bytes()); // DataSize
        b.extend(32u32.to_le_bytes()); // HeaderSize
        b.extend([0xFF, 0xFF]);
        b.extend(kind.to_le_bytes()); // TYPE
        b.extend([0xFF, 0xFF]);
        b.extend(id.to_le_bytes()); // NAME
        b.extend(0u32.to_le_bytes()); // DataVersion
        b.extend(flags.to_le_bytes()); // MemoryFlags
        b.extend(lang.to_le_bytes()); // LanguageId
        b.extend(0u32.to_le_bytes()); // Version
        b.extend(0u32.to_le_bytes()); // Characteristics
        b.extend_from_slice(data);
        pad4(b);
    }
}

/// Splits an `.ico` file into RT_ICON images plus one RT_GROUP_ICON directory.
fn add_icon(res: &mut ResFile, ico: &[u8]) {
    let u16_at = |o: usize| u16::from_le_bytes([ico[o], ico[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes([ico[o], ico[o + 1], ico[o + 2], ico[o + 3]]);
    let count = u16_at(4);
    let mut group = Vec::new();
    group.extend(0u16.to_le_bytes()); // reserved
    group.extend(1u16.to_le_bytes()); // type: icon
    group.extend(count.to_le_bytes());
    for i in 0..count as usize {
        let e = 6 + i * 16;
        let size = u32_at(e + 8);
        let offset = u32_at(e + 12) as usize;
        let id = i as u16 + 1;
        res.add(RT_ICON, id, &ico[offset..offset + size as usize]);
        group.extend_from_slice(&ico[e..e + 8]); // width, height, colors, reserved, planes, bpp
        group.extend(size.to_le_bytes());
        group.extend(id.to_le_bytes());
    }
    res.add(RT_GROUP_ICON, 1, &group);
}

enum Value<'a> {
    None,
    Text(&'a str),
    Binary(Vec<u8>),
}

/// One node of the VS_VERSIONINFO tree.
fn block(key: &str, value: Value, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0u8; 6]; // wLength, wValueLength, wType: filled in below
    b.extend(utf16z(key));
    pad4(&mut b);
    let (value_len, kind) = match &value {
        Value::None => (0, 1),
        Value::Text(t) => {
            b.extend(utf16z(t));
            (t.encode_utf16().count() as u16 + 1, 1) // in WORDs, including the null
        }
        Value::Binary(bytes) => {
            b.extend_from_slice(bytes);
            (bytes.len() as u16, 0)
        }
    };
    for child in children {
        pad4(&mut b);
        b.extend_from_slice(child);
    }
    let len = b.len() as u16;
    b[0..2].copy_from_slice(&len.to_le_bytes());
    b[2..4].copy_from_slice(&value_len.to_le_bytes());
    b[4..6].copy_from_slice(&(kind as u16).to_le_bytes());
    b
}

fn version_info() -> Vec<u8> {
    let num = |name: &str| env::var(name).unwrap().parse::<u16>().unwrap_or(0);
    let (major, minor, patch) = (
        num("CARGO_PKG_VERSION_MAJOR"),
        num("CARGO_PKG_VERSION_MINOR"),
        num("CARGO_PKG_VERSION_PATCH"),
    );
    let ms = (major as u32) << 16 | minor as u32;
    let ls = (patch as u32) << 16;

    let mut fixed = Vec::new();
    for v in [
        0xFEEF_04BDu32, // signature
        0x0001_0000,    // struct version
        ms,             // file version
        ls,
        ms, // product version
        ls,
        0x3F,      // flags mask
        0,         // flags
        0x0004_0004, // VOS_NT_WINDOWS32
        1,         // VFT_APP
        0,         // subtype
        0,         // date
        0,
    ] {
        fixed.extend(v.to_le_bytes());
    }

    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let description = "KeyFlip - Persian/English keyboard-layout fixer";
    let strings = [
        ("CompanyName", "KeyFlip"),
        ("FileDescription", description),
        ("FileVersion", version.as_str()),
        ("InternalName", "keyflip"),
        ("LegalCopyright", "MIT License"),
        ("OriginalFilename", "keyflip.exe"),
        ("ProductName", "KeyFlip"),
        ("ProductVersion", version.as_str()),
    ];
    let string_nodes: Vec<Vec<u8>> =
        strings.iter().map(|(k, v)| block(k, Value::Text(v), &[])).collect();
    let table = block("040904B0", Value::None, &string_nodes);
    let string_file_info = block("StringFileInfo", Value::None, &[table]);

    let mut translation = Vec::new();
    translation.extend(LANG_EN_US.to_le_bytes());
    translation.extend(1200u16.to_le_bytes()); // Unicode code page
    let var = block("Translation", Value::Binary(translation), &[]);
    let var_file_info = block("VarFileInfo", Value::None, &[var]);

    let mut root = block("VS_VERSION_INFO", Value::Binary(fixed), &[string_file_info, var_file_info]);
    root[4..6].copy_from_slice(&0u16.to_le_bytes()); // the root's wType is 0
    root
}

fn manifest() -> String {
    let v = |name: &str| env::var(name).unwrap();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="KeyFlip" version="{}.{}.{}.0"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#,
        v("CARGO_PKG_VERSION_MAJOR"),
        v("CARGO_PKG_VERSION_MINOR"),
        v("CARGO_PKG_VERSION_PATCH"),
    )
}
