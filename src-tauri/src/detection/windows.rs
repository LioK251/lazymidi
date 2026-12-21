mod covered;
use super::{Frame, Rect};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, POINT, RECT},
    Graphics::Gdi::*,
    System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::WindowsAndMessaging::*,
};

fn player(hwnd: HWND) -> bool {
    unsafe {
        if hwnd.is_null()
            || IsWindowVisible(hwnd) == 0
            || !GetWindow(hwnd, GW_OWNER).is_null()
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
        {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return false;
        }
        let path = String::from_utf16_lossy(&name[..len as usize]);
        matches!(
            path.rsplit('\\')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "robloxplayerbeta.exe" | "robloxplayer.exe" | "windows10universal.exe" | "roblox.exe"
        )
    }
}
unsafe extern "system" fn find_player(hwnd: HWND, param: isize) -> i32 {
    if player(hwnd) {
        (*(param as *mut Vec<HWND>)).push(hwnd);
    }
    1
}
unsafe fn normal(hwnd: HWND) -> bool {
    !hwnd.is_null()
        && IsWindow(hwnd) != 0
        && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0
}
unsafe fn previous_visible(mut hwnd: HWND) -> HWND {
    // Skip hidden helper windows that move whenever the foreground thread changes.
    for _ in 0..256 {
        hwnd = GetWindow(hwnd, GW_HWNDPREV);
        if hwnd.is_null() || (IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0) {
            return hwnd;
        }
    }
    null_mut()
}

unsafe fn behind(mut hwnd: HWND, above: HWND) -> bool {
    for _ in 0..256 {
        hwnd = GetWindow(hwnd, GW_HWNDPREV);
        if hwnd.is_null() || hwnd == above {
            return hwnd == above;
        }
    }
    false
}

fn cloaked(hwnd: HWND) -> bool {
    use ::windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    let mut flags = 0u32;
    // Windows on other virtual desktops can still report IsWindowVisible.
    unsafe {
        DwmGetWindowAttribute(
            ::windows::Win32::Foundation::HWND(hwnd),
            DWMWA_CLOAKED,
            (&mut flags as *mut u32).cast(),
            std::mem::size_of_val(&flags) as u32,
        )
        .is_ok()
            && flags != 0
    }
}
fn covered(hwnd: HWND, origin: POINT, rect: Rect) -> bool {
    unsafe {
        let left = origin.x + rect.x as i32;
        let top = origin.y + rect.y as i32;
        let mut above = hwnd;
        for _ in 0..256 {
            above = GetWindow(above, GW_HWNDPREV);
            if above.is_null() {
                return false;
            }
            let mut b = RECT::default();
            if IsWindowVisible(above) != 0
                && IsIconic(above) == 0
                && GetWindowRect(above, &mut b) != 0
                && b.right > left
                && b.bottom > top
                && b.left < left + rect.w as i32
                && b.top < top + rect.h as i32
                && !cloaked(above)
            {
                return true;
            }
        }
        true
    }
}

pub struct Game(HWND, std::cell::OnceCell<covered::Capture>);
impl Game {
    pub fn find() -> Result<Self, String> {
        unsafe {
            let current = GetForegroundWindow();
            if player(current) {
                return Ok(Self(current, Default::default()));
            }
            let mut games: Vec<HWND> = Vec::new();
            EnumWindows(Some(find_player), (&mut games as *mut Vec<HWND>) as isize);
            Ok(Self(super::choose(games)?, Default::default()))
        }
    }
    pub fn activate(&self, active: impl Fn() -> bool) -> Result<(), String> {
        unsafe {
            let hwnd = self.0;
            let above = previous_visible(hwnd);
            let restore = normal(hwnd) && normal(above);
            if IsIconic(hwnd) != 0 {
                ShowWindowAsync(hwnd, SW_RESTORE);
                super::wait_for(|| IsIconic(hwnd) == 0, &active)?;
            }
            if !active() {
                return Err("Cancelled.".into());
            }
            SetForegroundWindow(hwnd);
            let result = super::wait_for(|| self.focused(), &active);
            // Activation raises Roblox. Put only that window back without changing keyboard focus.
            if restore && normal(above) && !behind(hwnd, above) {
                let flags = SWP_NOACTIVATE
                    | SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOOWNERZORDER
                    | SWP_ASYNCWINDOWPOS;
                if SetWindowPos(hwnd, above, 0, 0, 0, 0, flags) == 0 {
                    return Err("Window order changed.".into());
                }
                // A newly visible overlay between the two windows is fine.
                super::wait_for(|| !normal(above) || behind(hwnd, above), &active)?;
            }
            result
        }
    }
    pub fn focused(&self) -> bool {
        unsafe {
            GetForegroundWindow() == self.0 && IsIconic(self.0) == 0 && IsWindowVisible(self.0) != 0
        }
    }
    pub fn capture(&self, area: Option<[f64; 4]>) -> Result<Frame, String> {
        self.capture_region(area, true)
    }
    pub fn sample(&self, area: Option<[f64; 4]>) -> Result<Frame, String> {
        self.capture_region(area, false)
    }
    fn window_frame(&self, rect: Rect, origin: POINT) -> Result<Frame, String> {
        if self.1.get().is_none() {
            let stream =
                covered::Capture::open(self.0).map_err(|_| "Roblox capture unavailable.")?;
            let _ = self.1.set(stream);
        }
        self.1
            .get()
            .ok_or("Roblox capture unavailable.")?
            .read(rect, origin)
    }
    fn capture_region(&self, area: Option<[f64; 4]>, preview: bool) -> Result<Frame, String> {
        unsafe {
            let mut bounds = RECT::default();
            let mut origin = POINT::default();
            if IsIconic(self.0) != 0 {
                return Err("Restore Roblox to preview the display.".into());
            }
            if !player(self.0)
                || GetClientRect(self.0, &mut bounds) == 0
                || ClientToScreen(self.0, &mut origin) == 0
            {
                return Err("Cannot locate Roblox.".into());
            }
            let rect = Rect::new(bounds.right as usize, bounds.bottom as usize, area)?;
            // A preview must never include windows covering the game.
            if self.1.get().is_some() || !self.focused() {
                return self.window_frame(rect, origin);
            }
            let overlap = covered(self.0, origin, rect);
            if preview && overlap {
                return self.window_frame(rect, origin);
            }
            let (w, h) = (rect.w as i32, rect.h as i32);
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return Err("Screen capture unavailable.".into());
            }
            let dc = CreateCompatibleDC(screen);
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let mut pixels = Vec::new();
            if !dc.is_null() && !bitmap.is_null() && !bits.is_null() {
                let old = SelectObject(dc, bitmap);
                if !old.is_null()
                    && BitBlt(
                        dc,
                        0,
                        0,
                        w,
                        h,
                        screen,
                        origin.x + rect.x as i32,
                        origin.y + rect.y as i32,
                        SRCCOPY,
                    ) != 0
                    && GdiFlush() != 0
                {
                    pixels =
                        std::slice::from_raw_parts(bits.cast::<u8>(), rect.w * rect.h * 4).to_vec();
                }
                SelectObject(dc, old);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            if !dc.is_null() {
                DeleteDC(dc);
            }
            ReleaseDC(null_mut(), screen);
            if !self.focused() {
                return Err("Roblox lost focus.".into());
            }
            let frame = Frame::new(rect, pixels)?;
            // A floating sheet may cover the search area but leave the panel visible.
            // Only trust desktop pixels when the detected panel belongs to the game.
            if overlap && !visible_panel(&frame, |r| covered(self.0, origin, r)) {
                return self.window_frame(rect, origin);
            }
            Ok(frame)
        }
    }
}

pub(super) fn visible_panel(frame: &Frame, covered: impl FnOnce(Rect) -> bool) -> bool {
    frame
        .locate()
        .and_then(|(area, _)| Rect::new(frame.rect.width, frame.rect.height, Some(area)).ok())
        .is_some_and(|panel| !covered(panel))
}
