//! The menu reflects the current user's Run value, without a second settings flag.
use crate::native::wide;
use std::{ffi::OsString, io, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::*,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Wisp Office";

fn command() -> io::Result<Vec<u16>> {
    let mut value = OsString::from("\"");
    value.push(std::env::current_exe()?);
    value.push("\" --startup");
    Ok(wide(value))
}
fn registered(key: &str, name: &str) -> io::Result<Option<Vec<u16>>> {
    let mut buf = vec![0u16; 32768];
    let mut bytes = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    match status {
        ERROR_FILE_NOT_FOUND => Ok(None),
        ERROR_SUCCESS => {
            buf.truncate(bytes as usize / 2);
            Ok(Some(buf))
        }
        _ => Err(io::Error::from_raw_os_error(status as i32)),
    }
}
pub fn enabled() -> bool {
    matches!((registered(RUN,NAME),command()),(Ok(Some(entry)),Ok(cmd)) if entry==cmd)
}
pub fn toggle() -> io::Result<()> {
    toggle_at(RUN, NAME)
}
fn toggle_at(key: &str, name: &str) -> io::Result<()> {
    let data = command()?;
    let current = registered(key, name)?;
    let key = wide(key);
    let name = wide(name);
    let status = unsafe {
        if current.as_ref() == Some(&data) {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
        } else {
            if data.len() > 260 {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        }
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

#[test]
fn toggle_in_non_startup_key() {
    let name = format!("WispTest-{}", std::process::id());
    let key = "Software";
    assert!(registered(key, &name).unwrap().is_none());
    toggle_at(key, &name).unwrap();
    let result = registered(key, &name);
    toggle_at(key, &name).unwrap();
    assert_eq!(result.unwrap(), Some(command().unwrap()));
    assert!(registered(key, &name).unwrap().is_none())
}
