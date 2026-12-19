//! Clipboard helpers: snapshot/restore of every copyable format, reading the
//! copied selection, and writing text that stays out of clipboard history.

use std::time::Duration;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};

const CF_UNICODETEXT: u32 = 13;

/// Formats whose handle is not an `HGLOBAL` (GDI objects, metafiles, owner
/// drawn data), so their bytes can't be copied. Windows synthesizes the
/// common ones (e.g. `CF_BITMAP` from `CF_DIB`) when the clipboard is restored.
fn is_copyable_format(format: u32) -> bool {
    !matches!(
        format,
        2       // CF_BITMAP
        | 3     // CF_METAFILEPICT
        | 9     // CF_PALETTE
        | 14    // CF_ENHMETAFILE
        | 0x80  // CF_OWNERDISPLAY
        | 0x82  // CF_DSPBITMAP
        | 0x83  // CF_DSPMETAFILEPICT
        | 0x8E  // CF_DSPENHMETAFILE
        | 0x0200..=0x03FF // CF_PRIVATEFIRST..CF_GDIOBJLAST
    )
}

/// Current clipboard sequence number; changes whenever the content changes.
pub fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// RAII guard for an open clipboard.
pub struct Open(());

impl Open {
    /// Opens the clipboard, retrying for ~200 ms if another app holds it.
    pub fn new(owner: HWND) -> Option<Open> {
        for _ in 0..20 {
            if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
                return Some(Open(()));
            }
            super::wait::sleep(Duration::from_millis(10));
        }
        None
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// A copy of everything that was on the clipboard.
#[derive(Default)]
pub struct Snapshot {
    formats: Vec<(u32, Vec<u8>)>,
}

impl Snapshot {
    pub fn format_count(&self) -> usize {
        self.formats.len()
    }
}

fn read_global(handle: HANDLE) -> Option<Vec<u8>> {
    let hglobal = HGLOBAL(handle.0);
    unsafe {
        let size = GlobalSize(hglobal);
        let ptr = GlobalLock(hglobal) as *const u8;
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
        let _ = GlobalUnlock(hglobal);
        Some(bytes)
    }
}

/// Puts `bytes` on the (already open and emptied) clipboard as `format`.
fn set_bytes(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        let Ok(hglobal) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else {
            return false;
        };
        let ptr = GlobalLock(hglobal) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(Some(hglobal));
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(hglobal);
        if SetClipboardData(format, Some(HANDLE(hglobal.0))).is_ok() {
            true // the clipboard owns the memory now
        } else {
            let _ = GlobalFree(Some(hglobal));
            false
        }
    }
}

fn register_format(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}

/// Adds the formats that tell Windows (and well-behaved clipboard managers)
/// not to record this content in clipboard history or sync it to the cloud.
fn mark_private() {
    let zero = 0u32.to_ne_bytes();
    let exclude = register_format(w!("ExcludeClipboardContentFromMonitorProcessing"));
    let history = register_format(w!("CanIncludeInClipboardHistory"));
    let cloud = register_format(w!("CanUploadToCloudClipboard"));
    if exclude != 0 {
        set_bytes(exclude, &zero);
    }
    if history != 0 {
        set_bytes(history, &zero);
    }
    if cloud != 0 {
        set_bytes(cloud, &zero);
    }
}

/// Saves every copyable clipboard format.
pub fn save(owner: HWND) -> Option<Snapshot> {
    let _open = Open::new(owner)?;
    let mut snapshot = Snapshot::default();
    let mut format = 0;
    loop {
        format = unsafe { EnumClipboardFormats(format) };
        if format == 0 {
            break;
        }
        if !is_copyable_format(format) {
            continue;
        }
        if let Ok(handle) = unsafe { GetClipboardData(format) } {
            if let Some(bytes) = read_global(handle) {
                snapshot.formats.push((format, bytes));
            }
        }
    }
    Some(snapshot)
}

/// Puts a snapshot back. The restored content is marked private too: it is
/// already in clipboard history from when it was first copied.
pub fn restore(owner: HWND, snapshot: &Snapshot) -> bool {
    let Some(_open) = Open::new(owner) else { return false };
    if unsafe { EmptyClipboard() }.is_err() {
        return false;
    }
    let mut ok = true;
    for (format, bytes) in &snapshot.formats {
        ok &= set_bytes(*format, bytes);
    }
    if !snapshot.formats.is_empty() {
        mark_private();
    }
    ok
}

/// Result of reading the clipboard after a simulated Ctrl+C.
pub enum Copied {
    /// Another app still holds the clipboard open.
    Busy,
    /// The clipboard has no text (e.g. it was just emptied).
    NoText,
    /// Text, but the app copied a whole line because nothing was selected
    /// (VS Code, Visual Studio, Scintilla editors do this).
    EmptySelectionLine,
    Text(String),
}

/// Reads `CF_UNICODETEXT` from the clipboard.
pub fn read_text(owner: HWND) -> Copied {
    let Some(_open) = Open::new(owner) else { return Copied::Busy };
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
            return Copied::NoText;
        }
        if copied_from_empty_selection() {
            return Copied::EmptySelectionLine;
        }
        let Ok(handle) = GetClipboardData(CF_UNICODETEXT) else {
            return Copied::NoText;
        };
        let Some(bytes) = read_global(handle) else { return Copied::NoText };
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_ne_bytes(c))
            .take_while(|&u| u != 0)
            .collect();
        Copied::Text(String::from_utf16_lossy(&units))
    }
}

/// Editors that copy the current line on Ctrl+C with an empty selection tag
/// the clipboard with a private format. Detect those tags.
unsafe fn copied_from_empty_selection() -> bool {
    for name in [
        w!("VisualStudioEditorOperationsLineCutCopyClipboardTag"),
        w!("MSDEVLineSelect"),
    ] {
        let f = register_format(name);
        if f != 0 && unsafe { IsClipboardFormatAvailable(f) }.is_ok() {
            return true;
        }
    }
    // VS Code: JSON metadata with "isFromEmptySelection":true.
    let f = register_format(w!("vscode-editor-data"));
    if f != 0 && unsafe { IsClipboardFormatAvailable(f) }.is_ok() {
        if let Ok(handle) = unsafe { GetClipboardData(f) } {
            if let Some(bytes) = read_global(handle) {
                let text = String::from_utf8_lossy(&bytes);
                let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
                return compact.contains("\"isFromEmptySelection\":true");
            }
        }
    }
    false
}

/// Replaces the clipboard with `text`, excluded from clipboard history.
pub fn set_text_private(owner: HWND, text: &str) -> bool {
    let Some(_open) = Open::new(owner) else { return false };
    if unsafe { EmptyClipboard() }.is_err() {
        return false;
    }
    let mut bytes: Vec<u8> = Vec::with_capacity(text.len() * 2 + 2);
    for unit in text.encode_utf16().chain(std::iter::once(0)) {
        bytes.extend_from_slice(&unit.to_ne_bytes());
    }
    mark_private();
    set_bytes(CF_UNICODETEXT, &bytes)
}
