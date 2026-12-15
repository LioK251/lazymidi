#[cfg(feature = "wooting")]
use crate::Result;
use crate::{config::AnalogPreset, midi::MidiEvent};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize)]
pub struct AnalogDevice {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SdkLocation {
    Library(PathBuf),
    #[cfg(all(target_os = "macos", feature = "wooting"))]
    BuiltIn,
}

impl SdkLocation {
    pub fn display_name(&self) -> String {
        match self {
            Self::Library(path) => path.display().to_string(),
            #[cfg(all(target_os = "macos", feature = "wooting"))]
            Self::BuiltIn => "Built into lazymidi".into(),
        }
    }
}

pub fn find_sdk(custom: Option<&Path>) -> Option<SdkLocation> {
    if let Some(path) = custom {
        return (path.is_absolute() && path.is_file())
            .then(|| SdkLocation::Library(path.to_owned()));
    }
    #[cfg(all(target_os = "macos", feature = "wooting"))]
    {
        Some(SdkLocation::BuiltIn)
    }
    #[cfg(not(all(target_os = "macos", feature = "wooting")))]
    {
        let paths: &[&str] = if cfg!(windows) {
            &["C:/Program Files/wooting-analog-sdk/wooting_analog_sdk.dll"]
        } else if cfg!(target_os = "macos") {
            &["/usr/local/lib/libwooting_analog_sdk.dylib"]
        } else {
            &[
                "/usr/lib/libwooting_analog_sdk.so",
                "/usr/local/lib/libwooting_analog_sdk.so",
            ]
        };
        paths
            .iter()
            .map(PathBuf::from)
            .find(|path| path.is_file())
            .map(SdkLocation::Library)
    }
}

#[derive(Default)]
struct KeyState {
    depth: f32,
    depth_since: Option<Instant>,
    start: Option<(Instant, f32)>,
    notes: Vec<(u8, u8, u8)>,
    blocked: bool,
}
#[derive(Default)]
pub struct AnalogProcessor {
    keys: HashMap<u16, KeyState>,
    preset: Option<AnalogPreset>,
    preset_revision: Option<u64>,
    bindings: HashMap<u16, Vec<(u8, u8)>>,
}
impl AnalogProcessor {
    pub fn reset(&mut self) -> Vec<MidiEvent> {
        let releases = self
            .keys
            .values()
            .flat_map(|k| k.notes.iter().map(|&(c, _, n)| MidiEvent::note_off(c, n)))
            .collect();
        for state in self.keys.values_mut() {
            state.notes.clear();
            state.blocked = state.depth > 0.0;
            state.depth_since = None;
        }
        releases
    }
    pub fn process(
        &mut self,
        values: &[f32; 256],
        preset: &AnalogPreset,
        aftertouch: bool,
        now: Instant,
    ) -> Vec<MidiEvent> {
        self.process_with_revision(values, preset, None, aftertouch, now)
    }
    pub fn process_with_revision(
        &mut self,
        values: &[f32; 256],
        preset: &AnalogPreset,
        preset_revision: Option<u64>,
        aftertouch: bool,
        now: Instant,
    ) -> Vec<MidiEvent> {
        let mut events = Vec::new();
        let needs_rebuild = match preset_revision {
            Some(rev) => self.preset_revision != Some(rev),
            None => self.preset.as_ref() != Some(preset),
        };
        if needs_rebuild {
            self.bindings.clear();
            for (&channel, pairs) in &preset.keymapping {
                for &(hid, note) in pairs {
                    self.bindings.entry(hid).or_default().push((channel, note));
                }
            }
            self.preset = Some(preset.clone());
            self.preset_revision = preset_revision;
        }
        for (&hid, pairs) in &self.bindings {
            let Some(&depth) = values.get(usize::from(hid)) else {
                continue;
            };
            if !depth.is_finite() || !(0.0..=1.0).contains(&depth) {
                continue;
            }
            let state = self.keys.entry(hid).or_default();
            if state.blocked {
                state.depth = depth;
                if depth > preset.note_config.threshold {
                    continue;
                }
                state.blocked = false;
            }
            // A brief duplicate can be a cached SDK sample during a moving strike.
            if depth == 0.0 || depth > preset.note_config.threshold {
                state.depth_since = None;
            } else if depth != state.depth || state.depth_since.is_none() {
                state.depth_since = Some(now);
            }
            if depth == 0.0
                || state.depth == 0.0 && depth <= preset.note_config.threshold
                || state.depth_since.is_some_and(|since| {
                    now.saturating_duration_since(since) >= Duration::from_millis(20)
                })
            {
                state.start = Some((now, depth));
            }
            // Wooting's depth/time model measures before refreshing a resting/releasing anchor.
            let speed = state
                .start
                .map(|(start, previous)| {
                    (depth - previous).max(0.0)
                        / now
                            .saturating_duration_since(start)
                            .as_secs_f32()
                            .max(0.000001)
                })
                .unwrap_or(100.0);
            if state.start.is_some_and(|(_, previous)| {
                (previous - depth).abs() < 0.01 || depth < state.depth - 0.01
            }) {
                state.start = Some((now, depth));
            }
            if depth <= preset.note_config.threshold {
                for (c, _, n) in state.notes.drain(..) {
                    events.push(MidiEvent::note_off(c, n));
                }
            } else {
                for &(channel, note) in pairs {
                    if !state
                        .notes
                        .iter()
                        .any(|&(c, base, _)| c == channel && base == note)
                    {
                        let velocity = ((speed * preset.note_config.velocity_scale / 100.0)
                            .clamp(0.0, 1.0)
                            * 127.0)
                            .clamp(1.0, 127.0) as u8;
                        let shift = if values[225] >= 0.2 {
                            preset.shift_amount
                        } else {
                            0
                        };
                        let effective = note as i16 + shift;
                        if (0..=127).contains(&effective) {
                            events.push(MidiEvent::note_on(channel, effective as u8, velocity));
                            state.notes.push((channel, note, effective as u8));
                        }
                    } else if aftertouch && (depth - state.depth).abs() >= 1.0 / 127.0 {
                        for &(c, base, n) in &state.notes {
                            if c == channel && base == note {
                                events.push(MidiEvent {
                                    status: 0xa0 | c,
                                    data1: n,
                                    data2: (depth * 127.0).round() as u8,
                                });
                            }
                        }
                    }
                }
            }
            state.depth = depth;
        }
        events
    }
}

#[cfg(feature = "wooting")]
mod sdk {
    use super::*;
    use libloading::Library;
    use std::ffi::{c_char, CStr};
    #[cfg(target_os = "macos")]
    use wooting_analog_sdk::DeviceInfo_FFI as DeviceInfo;
    // C ABI declarations independently expressed from the published SDK contract.
    #[cfg(not(target_os = "macos"))]
    #[repr(C)]
    struct DeviceInfo {
        vendor: u16,
        product: u16,
        manufacturer: *const c_char,
        name: *const c_char,
        id: u64,
        kind: i32,
    }
    type Init = unsafe extern "C" fn() -> i32;
    type Version = unsafe extern "C" fn() -> i32;
    type Semver = unsafe extern "C" fn() -> *const c_char;
    type Mode = unsafe extern "C" fn(u32) -> i32;
    type Devices = unsafe extern "C" fn(*mut *const DeviceInfo, u32) -> i32;
    type Read = unsafe extern "C" fn(*mut u16, *mut f32, u32, u64) -> i32;

    // The Universal Analog Plugin combines the USB vendor and product IDs into the device ID.
    const DRUNKDEER_A75: u64 = 0x352d_2383;

    fn decode_depths(
        codes: &[u16],
        depths: &[f32],
        id: u64,
        a75_high_precision: &mut bool,
    ) -> Result<[f32; 256]> {
        let a75 = id == DRUNKDEER_A75;
        // shortcut: the SDK exposes no firmware version, so detect high precision when a reading exceeds the legacy range.
        let high_precision = a75
            && (*a75_high_precision
                || codes
                    .iter()
                    .zip(depths)
                    .any(|(&code, &depth)| code < 256 && depth > 1.0));
        // The plugin divides the depth byte by 40. High-precision firmware uses 200 for full travel.
        let (full_travel, max_depth) = if high_precision {
            (5.0, 255.0 / 40.0)
        } else {
            (1.0, 1.0)
        };
        let mut values = [0.0; 256];
        for (&code, &depth) in codes.iter().zip(depths) {
            if let Some(value) = values.get_mut(usize::from(code)) {
                if !(0.0..=max_depth).contains(&depth) {
                    return Err("SDK returned invalid analog depth.".into());
                }
                *value = (depth / full_travel).min(1.0);
            }
        }
        *a75_high_precision |= high_precision;
        Ok(values)
    }

    #[cfg(test)]
    #[test]
    fn drunkdeer_high_precision_is_detected_and_retained_for_shallow_presses() {
        let mut detected = false;
        assert_eq!(
            decode_depths(&[4], &[0.5], DRUNKDEER_A75, &mut detected).unwrap()[4],
            0.5
        );
        assert!(!detected);
        for invalid in [f32::NAN, f32::INFINITY, -0.1, 7.0] {
            assert!(decode_depths(&[4, 5], &[2.5, invalid], DRUNKDEER_A75, &mut detected).is_err());
            assert!(!detected);
        }
        let depths = decode_depths(
            &[4, 5, 6, 7],
            &[20.0 / 40.0, 100.0 / 40.0, 200.0 / 40.0, 255.0 / 40.0],
            DRUNKDEER_A75,
            &mut detected,
        )
        .expect("recognize high-precision samples without a setting");
        assert_eq!(&depths[4..7], &[0.1, 0.5, 1.0]);
        assert_eq!(depths[7], 1.0);
        assert!(detected);
        assert_eq!(
            decode_depths(&[4], &[0.5], DRUNKDEER_A75, &mut detected).unwrap()[4],
            0.1
        );
        assert_eq!(
            decode_depths(&[4], &[0.0], DRUNKDEER_A75, &mut detected).unwrap()[4],
            0.0
        );
        assert_eq!(
            decode_depths(&[4], &[0.5], 1, &mut detected).unwrap()[4],
            0.5
        );
        assert!(decode_depths(&[4], &[2.5], 1, &mut detected).is_err());
    }

    pub struct Sdk {
        _library: Option<Library>,
        init: Init,
        uninit: Init,
        devices: Devices,
        read: Read,
        mode: Mode,
        semver: Semver,
        active: bool,
        a75_high_precision: bool,
        codes: [u16; 256],
        values: [f32; 256],
    }
    impl Sdk {
        pub fn open(location: &SdkLocation) -> Result<Self> {
            match location {
                SdkLocation::Library(path) => Self::load(path),
                #[cfg(target_os = "macos")]
                SdkLocation::BuiltIn => Ok(Self::built_in()),
            }
        }

        pub fn load(path: &Path) -> Result<Self> {
            if !path.is_absolute() {
                return Err("SDK path must be absolute.".into());
            }
            // SAFETY: explicit user/known installation path. Symbols use the v0.9.1 C ABI;
            // functions cannot outlive the resident library and are called on one worker.
            unsafe {
                let library = Library::new(path)
                    .map_err(|e| format!("Cannot load installed SDK (check architecture): {e}"))?;
                macro_rules! symbol {
                    ($name:literal,$ty:ty) => {
                        *library
                            .get::<$ty>(concat!($name, "\0").as_bytes())
                            .map_err(|e| format!("SDK symbol missing: {e}"))?
                    };
                }
                let init = symbol!("wooting_analog_initialise", Init);
                let uninit = symbol!("wooting_analog_uninitialise", Init);
                let devices = symbol!("wooting_analog_get_connected_devices_info", Devices);
                let read = symbol!("wooting_analog_read_full_buffer_device", Read);
                let mode = symbol!("wooting_analog_set_keycode_mode", Mode);
                let version = symbol!("wooting_analog_version", Version);
                let semver = symbol!("wooting_analog_version_semver", Semver);
                if version() != 0 {
                    return Err(
                        "Installed SDK ABI is incompatible. Install a compatible 0.9.1 SDK.".into(),
                    );
                }
                let p = semver();
                if p.is_null() {
                    return Err("SDK version string is unavailable.".into());
                }
                let value = CStr::from_ptr(p).to_string_lossy();
                if !value.starts_with("0.9.") {
                    return Err(format!("SDK {value} is not qualified. Install SDK 0.9.1."));
                }
                Ok(Self {
                    _library: Some(library),
                    init,
                    uninit,
                    devices,
                    read,
                    mode,
                    semver,
                    active: false,
                    a75_high_precision: false,
                    codes: [0; 256],
                    values: [0.0; 256],
                })
            }
        }
        #[cfg(target_os = "macos")]
        fn built_in() -> Self {
            use wooting_analog_sdk::ffi;
            extern "C" fn stop() -> i32 {
                ffi::wooting_analog_uninitialise() as i32
            }
            extern "C" fn mode(mode: u32) -> i32 {
                ffi::wooting_analog_set_keycode_mode(mode) as i32
            }
            extern "C" fn devices(buffer: *mut *const DeviceInfo, count: u32) -> i32 {
                ffi::wooting_analog_get_connected_devices_info(buffer.cast(), count)
            }
            // Linking the SDK keeps code inside the app's hardened signature.
            Self {
                _library: None,
                init: ffi::wooting_analog_initialise,
                uninit: stop,
                devices,
                read: ffi::wooting_analog_read_full_buffer_device,
                mode,
                semver: ffi::wooting_analog_version_semver,
                active: false,
                a75_high_precision: false,
                codes: [0; 256],
                values: [0.0; 256],
            }
        }
        pub fn start(&mut self) -> Result<String> {
            self.a75_high_precision = false;
            // SAFETY: validated resident C ABI, worker-exclusive SDK state.
            unsafe {
                let count = (self.init)();
                if count < 0 {
                    return Err(format!("SDK initialization failed ({count}). Check installed SDK and device permissions."));
                }
                self.active = true;
                if (self.mode)(0) != 1 {
                    self.stop();
                    return Err("SDK HID mode is unavailable.".into());
                }
                Ok(CStr::from_ptr((self.semver)())
                    .to_string_lossy()
                    .into_owned())
            }
        }
        pub fn devices(&self) -> Result<Vec<AnalogDevice>> {
            let mut buffer = [std::ptr::null(); 32];
            // SAFETY: fixed output capacity; copy returned borrowed strings before another SDK call.
            unsafe {
                let count = (self.devices)(buffer.as_mut_ptr(), buffer.len() as u32);
                if count < 0 {
                    return Err(format!("Device enumeration failed ({count})."));
                }
                if count as usize > buffer.len() {
                    return Err("SDK returned an invalid device count.".into());
                }
                buffer[..count as usize]
                    .iter()
                    .filter(|p| !p.is_null())
                    .map(|&p| {
                        let d = &*p;
                        #[cfg(target_os = "macos")]
                        let (name, id) = (d.device_name.cast_const(), d.device_id);
                        #[cfg(not(target_os = "macos"))]
                        let (name, id) = (d.name, d.id);
                        let name = if name.is_null() {
                            "Analog keyboard".into()
                        } else {
                            CStr::from_ptr(name).to_string_lossy().into_owned()
                        };
                        Ok(AnalogDevice {
                            id: id.to_string(),
                            name,
                        })
                    })
                    .collect()
            }
        }
        pub fn read(&mut self, id: u64) -> Result<[f32; 256]> {
            // SAFETY: parallel output arrays share the same capacity, and selected ID came from enumeration.
            let count =
                unsafe { (self.read)(self.codes.as_mut_ptr(), self.values.as_mut_ptr(), 256, id) };
            if count < 0 {
                return Err(format!(
                    "Analog device read failed ({count}); output released."
                ));
            }
            if count > 256 {
                return Err("SDK returned an invalid sample count.".into());
            }
            let count = count as usize;
            decode_depths(
                &self.codes[..count],
                &self.values[..count],
                id,
                &mut self.a75_high_precision,
            )
        }
        pub fn stop(&mut self) {
            if self.active {
                unsafe {
                    (self.uninit)();
                }
                self.active = false;
            }
        }
    }
    impl Drop for Sdk {
        fn drop(&mut self) {
            self.stop();
        }
    }
}
#[cfg(feature = "wooting")]
pub use sdk::Sdk;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(all(target_os = "macos", feature = "wooting"))]
    fn macos_defaults_to_the_statically_linked_sdk() {
        assert_eq!(find_sdk(None), Some(SdkLocation::BuiltIn));
    }

    #[test]
    fn explicitly_configured_sdk_path_does_not_fall_back() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("custom-sdk");
        assert_eq!(find_sdk(Some(&path)), None);
        std::fs::write(&path, []).unwrap();
        assert_eq!(find_sdk(Some(&path)), Some(SdkLocation::Library(path)));
        assert_eq!(find_sdk(Some(Path::new("relative-sdk"))), None);
    }

    #[test]
    fn threshold_and_shift_release_are_latched() {
        let p = crate::config::Profile::default();
        let mut a = AnalogProcessor::default();
        let now = Instant::now();
        let mut depths = [0.0; 256];
        depths[30] = 0.1;
        a.process(&depths, &p.analog, false, now);
        depths[30] = 0.7;
        let notes = a.process(
            &depths,
            &p.analog,
            false,
            now + std::time::Duration::from_millis(10),
        );
        assert_eq!(notes[0].data1, 36);
        assert!(notes[0].data2 >= 1);
        depths[225] = 1.0;
        assert!(a.process(&depths, &p.analog, false, now).is_empty());
        depths[30] = 0.0;
        assert_eq!(
            a.process(&depths, &p.analog, false, now),
            vec![MidiEvent::note_off(0, 36)]
        );
        depths[30] = 1.0;
        assert_eq!(a.process(&depths, &p.analog, false, now)[0].data1, 37);
    }
}
