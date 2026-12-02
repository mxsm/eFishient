use super::Window;
use std::num::NonZeroU32;
use windows::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
    },
    core::w,
};

// Control IDs from session_limit.rc.
const COUNT: i32 = 100;
const HINT: i32 = 101;

pub(super) struct LimitDialog {
    window: Window,
}

impl LimitDialog {
    pub fn open(owner: HWND, limit: Option<NonZeroU32>) -> windows::core::Result<Self> {
        unsafe {
            let hwnd = CreateDialogParamW(
                Some(GetModuleHandleW(None)?.into()),
                w!("SESSION_LIMIT"),
                Some(owner),
                Some(dialog_proc),
                LPARAM(limit.map_or(0, NonZeroU32::get) as isize),
            )?;
            let dialog = Self {
                window: Window(hwnd),
            };
            let _ = ShowWindow(hwnd, SW_SHOW);
            dialog.activate();
            Ok(dialog)
        }
    }

    pub fn activate(&self) {
        unsafe {
            let _ = SetForegroundWindow(self.window.0);
        }
    }

    pub fn handles(&self, message: &MSG) -> bool {
        unsafe { IsDialogMessageW(self.window.0, message).as_bool() }
    }

    pub fn closed(&self) -> bool {
        unsafe { !IsWindowVisible(self.window.0).as_bool() }
    }

    pub fn submitted(&self) -> Option<u32> {
        unsafe {
            (GetWindowLongPtrW(self.window.0, GWLP_USERDATA) != 0)
                .then(|| GetDlgItemInt(self.window.0, COUNT, None, false))
        }
    }
}

unsafe extern "system" fn dialog_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    unsafe {
        match msg {
            WM_INITDIALOG => {
                let _ = SetDlgItemInt(hwnd, COUNT, lp.0 as u32, false);
                return 1;
            }
            WM_COMMAND if (wp.0 as u16) == IDOK.0 as u16 => {
                let mut text = [0; 12];
                let len = GetDlgItemTextW(hwnd, COUNT, &mut text) as usize;
                if len > 10
                    || String::from_utf16_lossy(&text[..len])
                        .parse::<u32>()
                        .is_err()
                {
                    let _ = SetDlgItemTextW(hwnd, HINT, w!("请输入 0 到 4294967295 之间的整数。"));
                    if let Ok(edit) = GetDlgItem(Some(hwnd), COUNT) {
                        let _ = SetFocus(Some(edit));
                    }
                    return 1;
                }
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 1);
            }
            WM_COMMAND if (wp.0 as u16) == IDCANCEL.0 as u16 => {}
            WM_CLOSE => {}
            _ => return 0,
        }
        let _ = ShowWindow(hwnd, SW_HIDE);
        1
    }
}
