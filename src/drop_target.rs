use crate::{send, Event};
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    core::{implement, Result},
    Win32::{
        Foundation::POINTL,
        System::{
            Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL},
            Ole::*,
            SystemServices::MODIFIERKEYS_FLAGS,
        },
    },
};
use windows_sys::Win32::UI::Shell::DragQueryFileW;

#[implement(IDropTarget)]
pub struct Target;
fn format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        obj: Option<&IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        e: *mut DROPEFFECT,
    ) -> Result<()> {
        unsafe {
            let yes = obj.is_some_and(|o| o.QueryGetData(&format()).is_ok()) && (*e).0 & 1 != 0;
            *e = if yes {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            };
            send(Event::Drag(yes));
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            (*e).0 &= 1;
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        send(Event::Drag(false));
        Ok(())
    }
    fn Drop(
        &self,
        obj: Option<&IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        e: *mut DROPEFFECT,
    ) -> Result<()> {
        send(Event::Drag(false));
        unsafe {
            let allowed = (*e).0 & 1 != 0;
            *e = DROPEFFECT_NONE;
            if let Some(o) = obj.filter(|_| allowed) {
                let mut m = o.GetData(&format())?;
                let drop = m.u.hGlobal.0;
                let n = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
                if n == 1 {
                    let len = DragQueryFileW(drop, 0, std::ptr::null_mut(), 0);
                    let mut b = vec![0; len as usize + 1];
                    if DragQueryFileW(drop, 0, b.as_mut_ptr(), len + 1) == len {
                        send(Event::File(PathBuf::from(OsString::from_wide(
                            &b[..len as usize],
                        ))));
                        *e = DROPEFFECT_COPY;
                    }
                } else {
                    send(Event::Multiple)
                }
                ReleaseStgMedium(&mut m);
            }
        }
        Ok(())
    }
}
