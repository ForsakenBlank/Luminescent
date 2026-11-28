//! What Boost and System Settings share on Windows: the user's registry, `SystemParametersInfo`, telling every
//! window a setting changed, and powercfg. None of it needs administrator rights.

use std::time::Duration;

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE};

use crate::nvidia::{find_program, run};

/// SPIF_UPDATEINIFILE | SPIF_SENDCHANGE: keep it in the profile and tell every program.
const SPIF: u32 = 0x1 | 0x2;

pub(crate) fn reg_read(path: &str, name: &str) -> Option<u32> {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey(path).ok()?.get_value::<u32, _>(name).ok()
}

/// A text value (Windows keeps many of the old Control Panel settings as text).
pub(crate) fn reg_read_text(path: &str, name: &str) -> Option<String> {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey(path).ok()?.get_value::<String, _>(name).ok()
}

pub(crate) fn machine_text(path: &str, name: &str) -> Option<String> {
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(path).ok()?.get_value::<String, _>(name).ok()
}

fn user_key(path: &str) -> Result<RegKey, String> {
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey_with_flags(path, KEY_SET_VALUE)
        .map(|(key, _)| key)
        .map_err(|e| format!("could not write the setting: {e}"))
}

pub(crate) fn reg_write(path: &str, name: &str, value: u32) -> Result<(), String> {
    user_key(path)?.set_value(name, &value).map_err(|e| format!("could not write the setting: {e}"))
}

pub(crate) fn reg_write_text(path: &str, name: &str, value: &str) -> Result<(), String> {
    user_key(path)?.set_value(name, &value).map_err(|e| format!("could not write the setting: {e}"))
}

/// Tells every window a setting changed (Explorer, the taskbar and apps pick it up).
pub(crate) fn broadcast(area: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    let wide: Vec<u16> = area.encode_utf16().chain(std::iter::once(0)).collect();
    let mut result = 0usize;
    // SAFETY: the string lives until the call returns; the result is a plain number.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            wide.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            1000,
            &mut result,
        )
    };
}

/// A `SystemParametersInfo` getter that writes one number (or BOOL).
pub(crate) fn spi_get(action: u32) -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    let mut value: u32 = 0;
    // SAFETY: these actions write one 32-bit value into `value`.
    let ok = unsafe { SystemParametersInfoW(action, 0, (&raw mut value).cast(), 0) };
    (ok != 0).then_some(value)
}

/// A setter. Some actions take the value as `uiParam`, others in the pointer itself (`via_pointer`).
pub(crate) fn spi_set(action: u32, value: u32, via_pointer: bool) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    let (ui, pv) = if via_pointer {
        (0, value as usize as *mut core::ffi::c_void)
    } else {
        (value, std::ptr::null_mut())
    };
    // SAFETY: for these actions nothing is read through the pointer; it only carries the number.
    let ok = unsafe { SystemParametersInfoW(action, ui, pv, SPIF) };
    if ok != 0 { Ok(()) } else { Err(format!("Windows refused it ({})", std::io::Error::last_os_error())) }
}

/// The mouse's two thresholds and acceleration (SPI_GETMOUSE): the last one is "Enhance pointer precision".
pub(crate) fn mouse_precision() -> Option<bool> {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    let mut arr = [0i32; 3];
    // SAFETY: SPI_GETMOUSE writes three ints.
    let ok = unsafe { SystemParametersInfoW(0x3, 0, arr.as_mut_ptr().cast(), 0) };
    (ok != 0).then_some(arr[2] != 0)
}

pub(crate) fn set_mouse_precision(on: bool) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    let mut arr: [i32; 3] = if on { [6, 10, 1] } else { [0, 0, 0] };
    // SAFETY: SPI_SETMOUSE reads three ints from the array, which lives until the call returns.
    let ok = unsafe { SystemParametersInfoW(0x4, 0, arr.as_mut_ptr().cast(), SPIF) };
    if ok != 0 { Ok(()) } else { Err("Windows refused it".into()) }
}

pub(crate) fn powercfg(args: &[&str]) -> Option<String> {
    run(&find_program("powercfg")?, args, Duration::from_secs(5))
}

pub(crate) fn powercfg_err(args: &[&str]) -> Result<(), String> {
    powercfg(args).map(|_| ()).ok_or_else(|| "powercfg refused it".to_owned())
}

/// The plugged-in value of a setting of the current plan.
pub(crate) fn powercfg_query(sub: &str, setting: &str) -> Option<i64> {
    crate::power::powercfg_value(&powercfg(&["/query", "SCHEME_CURRENT", sub, setting])?)
}

/// Sets a setting of the current plan for both plugged in and on battery, and makes it count.
pub(crate) fn powercfg_put(sub: &str, setting: &str, value: i64) -> Result<(), String> {
    let v = value.to_string();
    let err = powercfg_err(&["/setacvalueindex", "SCHEME_CURRENT", sub, setting, &v]);
    // a desktop has no battery: this one failing is harmless
    let _ = powercfg_err(&["/setdcvalueindex", "SCHEME_CURRENT", sub, setting, &v]);
    err.and_then(|()| powercfg_err(&["/setactive", "SCHEME_CURRENT"]))
}
