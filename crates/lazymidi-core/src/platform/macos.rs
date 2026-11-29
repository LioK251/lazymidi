use crate::Result;
use core_graphics::{
    event::{CGEvent, CGEventFlags, CGEventTapLocation},
    event_source::{CGEventSource, CGEventSourceStateID},
};
const CONTROL_FLAGS: CGEventFlags =
    CGEventFlags::from_bits_retain(CGEventFlags::CGEventFlagControl.bits() | 0x2001);

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceFlagsState(state: CGEventSourceStateID) -> CGEventFlags;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const std::ffi::c_void) -> bool;
    static kAXTrustedCheckOptionPrompt: *const std::ffi::c_void;
}
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFBooleanTrue: *const std::ffi::c_void;
    fn CFDictionaryCreate(
        allocator: *const std::ffi::c_void,
        keys: *const *const std::ffi::c_void,
        values: *const *const std::ffi::c_void,
        count: isize,
        key_callbacks: *const std::ffi::c_void,
        value_callbacks: *const std::ffi::c_void,
    ) -> *const std::ffi::c_void;
    fn CFRelease(object: *const std::ffi::c_void);
}
pub struct Keyboard {
    modifiers: std::collections::HashSet<u16>,
}
impl Keyboard {
    pub fn new() -> Result<Self> {
        // SAFETY: no-argument system permission query.
        let trusted = unsafe {
            if AXIsProcessTrusted() {
                true
            } else {
                // Borrowed system constants remain live through the permission call.
                let keys = [kAXTrustedCheckOptionPrompt];
                let values = [kCFBooleanTrue];
                let options = CFDictionaryCreate(
                    std::ptr::null(),
                    keys.as_ptr(),
                    values.as_ptr(),
                    1,
                    std::ptr::null(),
                    std::ptr::null(),
                );
                if options.is_null() {
                    false
                } else {
                    let trusted = AXIsProcessTrustedWithOptions(options);
                    CFRelease(options);
                    trusted
                }
            }
        };
        if !trusted {
            return Err("Allow lazymidi in System Settings → Privacy & Security → Accessibility, then enable output again.".into());
        }
        Ok(Self {
            modifiers: Default::default(),
        })
    }
    pub fn write(&mut self, hid: u16, down: bool) -> Result<()> {
        // Posting to the session keeps our events out of the hardware state we read here.
        // SAFETY: Core Graphics accepts this system source ID and returns its flags by value.
        let physical = unsafe { CGEventSourceFlagsState(CGEventSourceStateID::HIDSystemState) };
        self.event(hid, down, physical)?
            .post(CGEventTapLocation::Session);
        Ok(())
    }

    fn event(&mut self, hid: u16, down: bool, physical: CGEventFlags) -> Result<CGEvent> {
        let (_, code) = super::key_codes(hid)?;
        if (224..=231).contains(&hid) {
            if down {
                self.modifiers.insert(hid);
            } else {
                self.modifiers.remove(&hid);
            }
        }
        let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
            .map_err(|_| "Cannot create keyboard event source.")?;
        let event = CGEvent::new_keyboard_event(source, code, down)
            .map_err(|_| "Cannot create keyboard event.")?;
        // Physical Shift can be the Wooting transposition input. Only carry through Control.
        let mut flags = physical & CONTROL_FLAGS;
        for &m in &self.modifiers {
            // Include the left/right NX_DEVICE*KEYMASK from IOKit for each held key.
            let (modifier, side) = match m {
                224 => (CGEventFlags::CGEventFlagControl, 0x0001),
                225 => (CGEventFlags::CGEventFlagShift, 0x0002),
                226 => (CGEventFlags::CGEventFlagAlternate, 0x0020),
                227 => (CGEventFlags::CGEventFlagCommand, 0x0008),
                228 => (CGEventFlags::CGEventFlagControl, 0x2000),
                229 => (CGEventFlags::CGEventFlagShift, 0x0004),
                230 => (CGEventFlags::CGEventFlagAlternate, 0x0040),
                231 => (CGEventFlags::CGEventFlagCommand, 0x0010),
                _ => continue,
            };
            flags |= modifier | CGEventFlags::from_bits_retain(side);
        }
        event.set_flags(flags);
        Ok(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_chords_preserve_left_and_right_key_state() {
        let mut keyboard = Keyboard {
            modifiers: Default::default(),
        };
        let mut flags = |hid, down| {
            keyboard
                .event(hid, down, CGEventFlags::empty())
                .unwrap()
                .get_flags()
                .bits()
        };
        let control = CGEventFlags::CGEventFlagControl.bits();

        assert_eq!(flags(224, true), control | 0x0001);
        assert_eq!(flags(28, true), control | 0x0001);
        assert_eq!(flags(228, true), control | 0x2001);
        assert_eq!(flags(224, false), control | 0x2000);
        assert_eq!(flags(28, false), control | 0x2000);
        assert_eq!(flags(228, false), 0);
        assert_eq!(flags(28, true), 0);
    }

    #[test]
    fn physical_control_survives_generated_modifier_releases() {
        let mut keyboard = Keyboard {
            modifiers: Default::default(),
        };
        let control = CGEventFlags::CGEventFlagControl | CGEventFlags::from_bits_retain(1);
        let physical = control | CGEventFlags::CGEventFlagShift;
        for (hid, down) in [(28, true), (224, true), (224, false), (28, false)] {
            let flags = keyboard.event(hid, down, physical).unwrap().get_flags();
            assert_eq!(flags, control);
        }
        let flags = keyboard
            .event(28, true, CGEventFlags::empty())
            .unwrap()
            .get_flags();
        assert!(flags.is_empty());
    }
}
