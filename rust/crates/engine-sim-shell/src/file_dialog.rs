//! Win32's Unicode, single-file engine picker. No current-directory mutation.
#![cfg_attr(test, allow(non_snake_case))]
use std::{ffi::c_void, ptr};
#[repr(C)]
struct OpenFileNameW {
    size: u32,
    owner: isize,
    instance: isize,
    filter: *const u16,
    custom_filter: *mut u16,
    max_custom_filter: u32,
    filter_index: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_file_title: u32,
    initial_dir: *const u16,
    title: *const u16,
    flags: u32,
    file_offset: u16,
    file_extension: u16,
    default_extension: *const u16,
    custom_data: isize,
    hook: Option<unsafe extern "system" fn(isize, u32, usize, isize) -> usize>,
    template_name: *const u16,
    reserved: *mut c_void,
    reserved_word: u32,
    flags_ex: u32,
}
#[cfg(not(test))]
#[link(name = "comdlg32")]
extern "system" {
    fn GetOpenFileNameW(value: *mut OpenFileNameW) -> i32;
    fn CommDlgExtendedError() -> u32;
}
const FLAGS: u32 = 0x0008 | 0x0004 | 0x0800 | 0x1000 | 0x80000 | 0x02000000;
fn decode_file(buffer: &[u16]) -> Result<String, String> {
    let len = buffer
        .iter()
        .position(|c| *c == 0)
        .ok_or("unterminated engine filename")?;
    if len == 0 {
        return Err("no engine filename returned".into());
    }
    String::from_utf16(&buffer[..len]).map_err(|_| "engine filename is not valid Unicode".into())
}
/// None means explicit cancellation, not an error. A large bounded buffer
/// accommodates extended Windows paths without truncating the selected name.
pub(crate) fn choose_engine(owner: isize) -> Result<Option<String>, String> {
    let mut buffer = vec![0u16; 32768];
    let filter: Vec<_> = "Engine scripts (*.mr)\0*.mr\0All files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<_> = "Load an engine — Engine Sim\0".encode_utf16().collect();
    let ext: Vec<_> = "mr\0".encode_utf16().collect();
    let mut value = OpenFileNameW {
        size: std::mem::size_of::<OpenFileNameW>() as u32,
        owner,
        instance: 0,
        filter: filter.as_ptr(),
        custom_filter: ptr::null_mut(),
        max_custom_filter: 0,
        filter_index: 1,
        file: buffer.as_mut_ptr(),
        max_file: buffer.len() as u32,
        file_title: ptr::null_mut(),
        max_file_title: 0,
        initial_dir: ptr::null(),
        title: title.as_ptr(),
        flags: FLAGS,
        file_offset: 0,
        file_extension: 0,
        default_extension: ext.as_ptr(),
        custom_data: 0,
        hook: None,
        template_name: ptr::null(),
        reserved: ptr::null_mut(),
        reserved_word: 0,
        flags_ex: 0,
    };
    let success = unsafe { GetOpenFileNameW(&mut value) };
    if success != 0 {
        decode_file(&buffer).map(Some)
    } else {
        let code = unsafe { CommDlgExtendedError() };
        if code == 0 {
            Ok(None)
        } else {
            Err(format!("engine file dialog failed (Win32 {code:#x})"))
        }
    }
}
#[cfg(test)]
unsafe fn GetOpenFileNameW(value: *mut OpenFileNameW) -> i32 {
    MODE.with(|m| match m.get() {
        1 => {
            let path: Vec<_> = "C:\\Engines\\日本語.mr\0".encode_utf16().collect();
            unsafe {
                std::ptr::copy_nonoverlapping(path.as_ptr(), (*value).file, path.len());
            }
            1
        }
        _ => 0,
    })
}
#[cfg(test)]
unsafe fn CommDlgExtendedError() -> u32 {
    MODE.with(|m| if m.get() == 2 { 0x3003 } else { 0 })
}
#[cfg(test)]
thread_local! {static MODE:std::cell::Cell<u8>=const{std::cell::Cell::new(0)};}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_selection_cancel_and_failure_are_distinct() {
        MODE.with(|m| m.set(0));
        assert_eq!(choose_engine(10).unwrap(), None);
        MODE.with(|m| m.set(1));
        assert_eq!(
            choose_engine(10).unwrap(),
            Some("C:\\Engines\\日本語.mr".into())
        );
        MODE.with(|m| m.set(2));
        assert!(choose_engine(10).unwrap_err().contains("3003"));
    }
    #[test]
    fn malformed_names_are_not_truncated_or_lossily_decoded() {
        assert!(decode_file(&[0]).is_err());
        assert!(decode_file(&[65]).is_err());
        assert!(decode_file(&[0xd800, 0]).is_err());
    }
    #[test]
    #[cfg(target_pointer_width = "64")]
    fn common_dialog_layout_matches_windows_x64() {
        use std::mem::{offset_of, size_of};
        assert_eq!(size_of::<OpenFileNameW>(), 152);
        assert_eq!(offset_of!(OpenFileNameW, file), 48);
        assert_eq!(offset_of!(OpenFileNameW, flags), 96);
        assert_eq!(offset_of!(OpenFileNameW, hook), 120);
        assert_eq!(offset_of!(OpenFileNameW, flags_ex), 148);
        assert_eq!(FLAGS & 8, 8);
    }
}
