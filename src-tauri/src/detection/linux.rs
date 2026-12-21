use super::{Frame, Rect};
use x11rb::{
    connection::Connection,
    protocol::{
        composite::ConnectionExt as _,
        xproto::{AtomEnum, ConnectionExt, ImageFormat, ImageOrder, InputFocus, Window},
    },
    rust_connection::RustConnection,
};

pub struct Game {
    conn: RustConnection,
    window: Window,
    pixmap: Option<u32>,
}
fn player(conn: &RustConnection, window: Window) -> bool {
    let Ok(request) =
        conn.get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 128)
    else {
        return false;
    };
    let Ok(class) = request.reply() else {
        return false;
    };
    String::from_utf8_lossy(&class.value)
        .to_ascii_lowercase()
        .split('\0')
        .any(|s| {
            matches!(
                s,
                "roblox" | "robloxplayerbeta.exe" | "sober" | "org.vinegarhq.sober"
            )
        })
}
fn foreground(conn: &RustConnection) -> Option<Window> {
    Some(conn.get_input_focus().ok()?.reply().ok()?.focus)
}
fn redirected(conn: &RustConnection, window: Window) -> Option<u32> {
    conn.composite_query_version(0, 4).ok()?.reply().ok()?;
    let pixmap = conn.generate_id().ok()?;
    conn.composite_name_window_pixmap(window, pixmap)
        .ok()?
        .check()
        .ok()?;
    Some(pixmap)
}
impl Game {
    pub fn find() -> Result<Self, String> {
        let (conn, index) =
            x11rb::connect(None).map_err(|_| "Roblox focus detection requires X11 or XWayland.")?;
        let root = conn.setup().roots[index].root;
        let window = if let Some(window) = foreground(&conn).filter(|&w| player(&conn, w)) {
            window
        } else {
            let atom = conn
                .intern_atom(false, b"_NET_CLIENT_LIST")
                .map_err(|e| e.to_string())?
                .reply()
                .map_err(|e| e.to_string())?
                .atom;
            let clients = conn
                .get_property(false, root, atom, AtomEnum::WINDOW, 0, 4096)
                .map_err(|e| e.to_string())?
                .reply()
                .map_err(|e| e.to_string())?;
            let games = clients
                .value32()
                .ok_or("Window list unavailable.")?
                .filter(|&w| player(&conn, w))
                .collect();
            super::choose(games)?
        };
        let pixmap = redirected(&conn, window);
        Ok(Self {
            conn,
            window,
            pixmap,
        })
    }
    pub fn activate(&self, active: impl Fn() -> bool) -> Result<(), String> {
        self.conn
            .set_input_focus(InputFocus::PARENT, self.window, x11rb::CURRENT_TIME)
            .map_err(|e| e.to_string())?
            .check()
            .map_err(|_| "Roblox unavailable.")?;
        super::wait_for(|| self.focused(), active)
    }
    pub fn focused(&self) -> bool {
        foreground(&self.conn) == Some(self.window)
    }
    pub fn capture(&self, area: Option<[f64; 4]>) -> Result<Frame, String> {
        let bounds = self
            .conn
            .get_geometry(self.window)
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| e.to_string())?;
        let rect = Rect::new(bounds.width as usize, bounds.height as usize, area)?;
        let image = self
            .conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.pixmap.unwrap_or(self.window),
                rect.x as i16,
                rect.y as i16,
                rect.w as u16,
                rect.h as u16,
                u32::MAX,
            )
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| e.to_string())?;
        if !matches!(image.depth, 24 | 32)
            || self.conn.setup().image_byte_order != ImageOrder::LSB_FIRST
        {
            return Err("Unsupported window color format.".into());
        }
        Frame::new(rect, image.data)
    }
}
