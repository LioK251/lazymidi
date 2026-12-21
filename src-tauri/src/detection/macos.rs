use super::{Frame, Rect};
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};
use screencapturekit::{
    cg::CGRect,
    prelude::*,
    screenshot_manager::{CGImageExt, SCScreenshotManager},
};

pub struct Game(SCWindow, i32);
fn front() -> Option<i32> {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map(|app| app.processIdentifier())
}
impl Game {
    pub fn find() -> Result<Self, String> {
        let applications = NSWorkspace::sharedWorkspace().runningApplications();
        let pids: Vec<_> = (0..applications.count())
            .map(|i| applications.objectAtIndex(i))
            .filter(|app| {
                app.bundleIdentifier().is_some_and(|name| {
                    name.to_string()
                        .eq_ignore_ascii_case("com.roblox.RobloxPlayer")
                })
            })
            .map(|app| app.processIdentifier())
            .collect();
        let pid = match front() {
            Some(pid) if pids.contains(&pid) => pid,
            _ => super::choose(pids)?,
        };
        let content =
            SCShareableContent::get().map_err(|_| "Allow Screen Recording in System Settings.")?;
        let window = content
            .windows()
            .into_iter()
            .filter(|w| {
                w.is_on_screen()
                    && w.owning_application().is_some_and(|app| {
                        app.process_id() == pid
                            && app
                                .bundle_identifier()
                                .eq_ignore_ascii_case("com.roblox.RobloxPlayer")
                    })
            })
            .max_by_key(|w| {
                let size = w.frame().size;
                (size.width * size.height) as usize
            })
            .ok_or("Open the Roblox game window.")?;
        Ok(Self(window, pid))
    }
    pub fn activate(&self, active: impl Fn() -> bool) -> Result<(), String> {
        let app = NSRunningApplication::runningApplicationWithProcessIdentifier(self.1)
            .ok_or("Roblox is not open.")?;
        app.activateWithOptions(NSApplicationActivationOptions::empty());
        super::wait_for(|| self.focused(), active)
    }
    pub fn focused(&self) -> bool {
        front() == Some(self.1)
    }
    pub fn capture(&self, area: Option<[f64; 4]>) -> Result<Frame, String> {
        let size = self.0.frame().size;
        let rect = Rect::new(size.width as usize, size.height as usize, area)?;
        let filter = SCContentFilter::create()
            .with_window(&self.0)
            .build()
            .map_err(|e| e.to_string())?;
        let config = SCStreamConfiguration::new()
            .with_source_rect(CGRect::new(
                rect.x as f64,
                rect.y as f64,
                rect.w as f64,
                rect.h as f64,
            ))
            .with_width(rect.w as u32)
            .with_height(rect.h as u32);
        let image =
            SCScreenshotManager::capture_image(&filter, &config).map_err(|e| e.to_string())?;
        Frame::new(rect, image.bgra_data().map_err(|e| e.to_string())?)
    }
}
