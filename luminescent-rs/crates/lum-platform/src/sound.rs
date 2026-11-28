//! Sound devices: which speakers and microphone are the default, and switching them. pactl on Linux (it talks
//! to PipeWire too); on Windows the audio endpoints, the undocumented IPolicyConfig every sound switcher uses
//! (Windows 7 to 11) and the speakers' own volume control. Slow enough to belong on a worker thread.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// Speakers, headphones.
    Output,
    /// Microphones.
    Input,
}

/// ([(id, name)], the default's id).
pub fn devices(flow: Flow) -> (Vec<(String, String)>, String) {
    imp::devices(flow)
}

pub fn set_default(flow: Flow, id: &str) -> Result<(), String> {
    imp::set_default(flow, id)
}

/// The devices in `pactl -f json list sinks|sources`, leaving out the monitors of outputs.
pub fn parse_pactl(json: &str, flow: Flow) -> Vec<(String, String)> {
    let list: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let name = d["name"].as_str()?.to_owned();
            let monitor = match &d["monitor_of_sink"] {
                serde_json::Value::String(s) => s != "n/a",
                serde_json::Value::Null => false,
                _ => true,
            };
            if flow == Flow::Input && (name.ends_with(".monitor") || monitor) {
                return None;
            }
            let description = d["description"].as_str().filter(|s| !s.is_empty()).unwrap_or(&name).to_owned();
            Some((name, description))
        })
        .collect()
}

#[cfg(not(windows))]
mod imp {
    use std::process::{Command, Stdio};

    use super::*;

    fn output(args: &[&str]) -> Option<String> {
        let out = Command::new("pactl").args(args).stdin(Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn word(flow: Flow) -> &'static str {
        if flow == Flow::Output { "sink" } else { "source" }
    }

    pub fn devices(flow: Flow) -> (Vec<(String, String)>, String) {
        if crate::terminal::which("pactl").is_none() {
            return (Vec::new(), String::new());
        }
        let list = format!("{}s", word(flow));
        let devs = match output(&["-f", "json", "list", &list]) {
            Some(json) if json.trim_start().starts_with('[') => parse_pactl(&json, flow),
            // an old pactl without JSON: the short list's names
            _ => output(&["list", "short", &list])
                .unwrap_or_default()
                .lines()
                .filter_map(|l| l.split('\t').nth(1))
                .filter(|n| !n.ends_with(".monitor"))
                .map(|n| (n.to_owned(), n.to_owned()))
                .collect(),
        };
        let default = output(&[&format!("get-default-{}", word(flow))]).unwrap_or_default().trim().to_owned();
        (devs, default)
    }

    pub fn set_default(flow: Flow, id: &str) -> Result<(), String> {
        let out = Command::new("pactl")
            .args([&format!("set-default-{}", word(flow)), id])
            .stdin(Stdio::null())
            .output()
            .map_err(|_| "pactl is not installed".to_owned())?;
        if out.status.success() {
            return Ok(());
        }
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err.trim().lines().last().unwrap_or("pactl failed").to_owned())
    }
}

#[cfg(windows)]
pub(crate) mod imp {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture,
        eConsole, eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
    };
    use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, PCWSTR, interface};

    use super::*;

    /// The policy object behind the Sound control panel. Only `SetDefaultEndpoint` is called; the slots before
    /// it are there so it lands at the right place in the table.
    #[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    unsafe trait IPolicyConfig: IUnknown {
        fn get_mix_format(&self) -> HRESULT;
        fn get_device_format(&self) -> HRESULT;
        fn reset_device_format(&self) -> HRESULT;
        fn set_device_format(&self) -> HRESULT;
        fn get_processing_period(&self) -> HRESULT;
        fn set_processing_period(&self) -> HRESULT;
        fn get_share_mode(&self) -> HRESULT;
        fn set_share_mode(&self) -> HRESULT;
        fn get_property_value(&self) -> HRESULT;
        fn set_property_value(&self) -> HRESULT;
        fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    }

    const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

    fn enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
        // SAFETY: COM is started for this thread (a second call only says it already is) before any object.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        }
    }

    fn flow_of(flow: Flow) -> EDataFlow {
        if flow == Flow::Output { eRender } else { eCapture }
    }

    fn id_of(device: &IMMDevice) -> Option<String> {
        // SAFETY: GetId hands back a string we own and free with CoTaskMemFree.
        unsafe {
            let id = device.GetId().ok()?;
            let text = id.to_string().ok();
            CoTaskMemFree(Some(id.0 as _));
            text
        }
    }

    fn name_of(device: &IMMDevice) -> Option<String> {
        // SAFETY: a read-only property store of a live device.
        unsafe {
            let store = device.OpenPropertyStore(STGM_READ).ok()?;
            let value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
            Some(value.to_string()).filter(|s| !s.is_empty())
        }
    }

    pub fn devices(flow: Flow) -> (Vec<(String, String)>, String) {
        let found = || -> windows::core::Result<(Vec<(String, String)>, String)> {
            let all = enumerator()?;
            // SAFETY: plain COM calls on objects that live to the end of this closure.
            unsafe {
                let list = all.EnumAudioEndpoints(flow_of(flow), DEVICE_STATE_ACTIVE)?;
                let mut out = Vec::new();
                for i in 0..list.GetCount()? {
                    let device = list.Item(i)?;
                    if let Some(id) = id_of(&device) {
                        let name = name_of(&device).unwrap_or_else(|| id.clone());
                        out.push((id, name));
                    }
                }
                let default = all
                    .GetDefaultAudioEndpoint(flow_of(flow), eConsole)
                    .ok()
                    .and_then(|d| id_of(&d))
                    .unwrap_or_default();
                Ok((out, default))
            }
        };
        found().unwrap_or_else(|e| {
            tracing::debug!("sound devices: {e}");
            (Vec::new(), String::new())
        })
    }

    pub fn set_default(_flow: Flow, id: &str) -> Result<(), String> {
        let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = enumerator();
        // SAFETY: the id lives until the calls return; the policy object is released when dropped.
        unsafe {
            let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)
                .map_err(|e| format!("Windows refused it ({e})"))?;
            // console, multimedia and communications
            for role in 0..3 {
                policy
                    .set_default_endpoint(PCWSTR(wide.as_ptr()), ERole(role))
                    .ok()
                    .map_err(|e| format!("Windows refused it ({e})"))?;
            }
        }
        Ok(())
    }

    fn speakers() -> Option<IAudioEndpointVolume> {
        // SAFETY: plain COM calls; the default endpoint and its volume control are owned here.
        unsafe {
            enumerator()
                .ok()?
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()?
                .Activate(CLSCTX_ALL, None)
                .ok()
        }
    }

    /// The default speakers' volume in percent, and whether they are muted.
    pub fn volume() -> Option<(f64, bool)> {
        let v = speakers()?;
        // SAFETY: reading two values of a live volume control.
        unsafe {
            let level = v.GetMasterVolumeLevelScalar().ok()?;
            let muted = v.GetMute().ok()?.as_bool();
            Some((f64::from(level) * 100.0, muted))
        }
    }

    pub fn set_volume(mode: &str, amount: f64) -> Result<(), String> {
        let v = speakers().ok_or("no speakers found")?;
        let fail = |e: windows::core::Error| format!("Windows refused it ({e})");
        // SAFETY: calls on a live volume control; no event context is passed.
        unsafe {
            let now = f64::from(v.GetMasterVolumeLevelScalar().map_err(fail)?) * 100.0;
            match mode {
                "mute" => return v.SetMute(true, std::ptr::null()).map_err(fail),
                "unmute" => return v.SetMute(false, std::ptr::null()).map_err(fail),
                "toggle_mute" => {
                    let muted = v.GetMute().map_err(fail)?.as_bool();
                    return v.SetMute(!muted, std::ptr::null()).map_err(fail);
                }
                _ => {}
            }
            // Windows' own volume stops at 100 %
            let level = match mode {
                "up" => now + amount,
                "down" => now - amount,
                _ => amount,
            }
            .clamp(0.0, 100.0);
            v.SetMasterVolumeLevelScalar((level / 100.0) as f32, std::ptr::null()).map_err(fail)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pactl_devices() {
        let json = r#"[
            {"name": "alsa_output.usb", "description": "USB Headset", "monitor_of_sink": null},
            {"name": "alsa_output.usb.monitor", "description": "Monitor of USB Headset", "monitor_of_sink": "alsa_output.usb"},
            {"name": "alsa_input.mic", "description": "", "monitor_of_sink": "n/a"}
        ]"#;
        let inputs = parse_pactl(json, Flow::Input);
        assert_eq!(
            inputs,
            [
                ("alsa_output.usb".to_owned(), "USB Headset".to_owned()),
                ("alsa_input.mic".into(), "alsa_input.mic".into())
            ]
        );
        assert_eq!(parse_pactl(json, Flow::Output).len(), 3);
        assert!(parse_pactl("not json", Flow::Output).is_empty());
    }
}
