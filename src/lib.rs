//! Native renderer for Ondine Mermaid diagrams.

pub mod ascii;
pub mod markdown;

use std::ffi::{CStr, CString, c_char};
use std::io::{self, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct CompileError {
    pub column: u32,
    pub line: u32,
    pub message: String,
}

impl CompileError {
    pub fn formatted(&self) -> String {
        if self.line > 0 {
            format!("{}:{}: {}", self.line, self.column, self.message)
        } else {
            self.message.clone()
        }
    }
}

pub fn compile(source: &str, now: f64) -> Result<String, CompileError> {
    ondine_compiler::render(source, "", now)
        .map(|rendered| rendered.svg)
        .map_err(|error| CompileError {
            column: error.column,
            line: error.line,
            message: error.message,
        })
}

pub fn render_svg(source: &str, now: f64) -> Result<String, CompileError> {
    compile(source, now)
}

pub fn render_ascii(source: &str, now: f64) -> Result<String, CompileError> {
    compile(source, now).map(|svg| ascii::from_svg(&svg))
}

pub fn write_stdout(text: &str) -> bool {
    let mut stdout = io::stdout();
    match stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => true,
        Err(error) => {
            eprintln!("<stdout>: {error}");
            false
        }
    }
}

pub fn now_millis() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |duration| duration.as_secs_f64() * 1000.0)
}

pub const ONDINE_ABI_VERSION: u32 = 1;

static FFI_RENDER_LOCK: Mutex<()> = Mutex::new(());

unsafe fn set_error(err_out: *mut *mut c_char, message: impl Into<String>) {
    if err_out.is_null() {
        return;
    }
    let cleaned = message.into().replace('\0', " ");
    let text = CString::new(cleaned)
        .unwrap_or_else(|_| CString::new("ondine error").expect("static error string"));
    unsafe {
        *err_out = text.into_raw();
    }
}

unsafe fn cstr_source<'a>(source: *const u8, source_len: usize) -> Result<&'a str, String> {
    if source_len == 0 {
        return Ok("");
    }
    if source.is_null() {
        return Err("source is null".to_string());
    }
    let bytes = unsafe { std::slice::from_raw_parts(source, source_len) };
    std::str::from_utf8(bytes).map_err(|err| format!("source is not valid UTF-8: {err}"))
}

unsafe fn return_string(text: String) -> Result<*mut c_char, String> {
    CString::new(text)
        .map(|c| c.into_raw())
        .map_err(|_| "output contains NUL byte".to_string())
}

fn ffi_render<F>(
    source: *const u8,
    source_len: usize,
    now_ms: f64,
    err_out: *mut *mut c_char,
    render: F,
) -> *mut c_char
where
    F: FnOnce(&str, f64) -> Result<String, CompileError>,
{
    if !err_out.is_null() {
        unsafe {
            *err_out = ptr::null_mut();
        }
    }
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<*mut c_char, String> {
        let source = unsafe { cstr_source(source, source_len)? };
        let _guard = FFI_RENDER_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let text = render(source, now_ms).map_err(|error| error.formatted())?;
        unsafe { return_string(text) }
    }));
    match result {
        Ok(Ok(text)) => text,
        Ok(Err(err)) => {
            unsafe {
                set_error(err_out, err);
            }
            ptr::null_mut()
        }
        Err(_) => {
            unsafe {
                set_error(err_out, "panic in ondine render");
            }
            ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ondine_abi_version() -> u32 {
    ONDINE_ABI_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn ondine_render_svg(
    source: *const u8,
    source_len: usize,
    now_ms: f64,
    err_out: *mut *mut c_char,
) -> *mut c_char {
    ffi_render(source, source_len, now_ms, err_out, render_svg)
}

#[unsafe(no_mangle)]
pub extern "C" fn ondine_render_ascii(
    source: *const u8,
    source_len: usize,
    now_ms: f64,
    err_out: *mut *mut c_char,
) -> *mut c_char {
    ffi_render(source, source_len, now_ms, err_out, render_ascii)
}

#[unsafe(no_mangle)]
pub extern "C" fn ondine_string_free(text: *mut c_char) {
    if text.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(CString::from_raw(text));
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_svg_and_ascii_roundtrip() {
        let source = "flowchart LR\n  A --> B\n";
        let mut err: *mut c_char = ptr::null_mut();
        let svg = ondine_render_svg(source.as_ptr(), source.len(), 0.0, &mut err);
        assert!(!svg.is_null(), "ondine_render_svg failed");
        assert!(err.is_null());
        let svg_text = unsafe { CStr::from_ptr(svg) }.to_str().unwrap().to_string();
        ondine_string_free(svg);
        assert!(svg_text.contains("<svg"));

        let ascii = ondine_render_ascii(source.as_ptr(), source.len(), 0.0, &mut err);
        assert!(!ascii.is_null(), "ondine_render_ascii failed");
        assert!(err.is_null());
        let ascii_text = unsafe { CStr::from_ptr(ascii) }
            .to_str()
            .unwrap()
            .to_string();
        ondine_string_free(ascii);
        assert!(ascii_text.contains('A'));
        assert!(ascii_text.contains('B'));

        let bad = ondine_render_svg(b"not a diagram {{{".as_ptr(), 17, 0.0, &mut err);
        assert!(bad.is_null());
        assert!(!err.is_null());
        let message = unsafe { CStr::from_ptr(err) }.to_str().unwrap().to_string();
        ondine_string_free(err);
        assert!(!message.is_empty());
        assert_eq!(ondine_abi_version(), ONDINE_ABI_VERSION);
    }
}
