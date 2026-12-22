use autoeq_core::{AudioDeviceInfo, AutoEqError, Result};
use std::collections::HashSet;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};

/// Enumerates active Windows WASAPI audio render devices and checks Equalizer APO Child APO hooks.
pub fn enumerate_render_devices() -> Result<Vec<AudioDeviceInfo>> {
    let apo_hooked_guids = read_equalizer_apo_device_guids();

    // SAFETY: COM is initialized on the current thread and balanced with CoUninitialize
    // only if CoInitializeEx succeeded with S_OK or S_FALSE.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let need_uninit = hr.is_ok();

        let result = (|| -> Result<Vec<AudioDeviceInfo>> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;

            let default_id = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()
                .and_then(|dev| read_device_id(&dev));

            let collection = enumerator
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                .map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;
            let count = collection
                .GetCount()
                .map_err(|e| AutoEqError::AudioBackend(e.to_string()))?;

            let mut out = Vec::with_capacity(count as usize);
            for idx in 0..count {
                let Ok(device) = collection.Item(idx) else {
                    continue;
                };
                let id = read_device_id(&device).unwrap_or_else(|| format!("device-{idx}"));
                let name = read_device_friendly_name(&device)
                    .unwrap_or_else(|| format!("Audio Endpoint #{idx}"));
                let (sample_rate_hz, channels) =
                    read_device_mix_format(&device).unwrap_or((48_000, 2));
                let is_default = default_id.as_deref() == Some(id.as_str());
                let apo_hooked = apo_hooked_guids
                    .iter()
                    .any(|guid| id.to_lowercase().contains(guid));

                out.push(AudioDeviceInfo {
                    id,
                    name,
                    sample_rate_hz,
                    channels,
                    is_default,
                    apo_hooked,
                });
            }

            Ok(out)
        })();

        if need_uninit {
            CoUninitialize();
        }
        result
    }
}

/// SAFETY: Caller must hold a valid `IMMDevice` COM pointer on an initialized COM thread.
pub(crate) unsafe fn read_device_id(device: &IMMDevice) -> Option<String> {
    let pwstr = unsafe { device.GetId().ok()? };
    let text = unsafe { pwstr.to_string().ok() };
    unsafe { CoTaskMemFree(Some(pwstr.0 as *const _)) };
    text
}

/// SAFETY: Caller must hold a valid `IMMDevice` COM pointer on an initialized COM thread.
unsafe fn read_device_friendly_name(device: &IMMDevice) -> Option<String> {
    let store = unsafe { device.OpenPropertyStore(STGM_READ).ok()? };
    let prop = unsafe { store.GetValue(&PKEY_Device_FriendlyName).ok()? };
    let pwsz = unsafe { prop.Anonymous.Anonymous.Anonymous.pwszVal };
    if pwsz.is_null() {
        return None;
    }
    unsafe { pwsz.to_string().ok() }
}

/// SAFETY: Caller must hold a valid `IMMDevice` COM pointer on an initialized COM thread.
unsafe fn read_device_mix_format(device: &IMMDevice) -> Option<(u32, u16)> {
    let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None).ok()? };
    let fmt_ptr = unsafe { client.GetMixFormat().ok()? };
    if fmt_ptr.is_null() {
        return None;
    }
    let (sr, ch) = unsafe { ((*fmt_ptr).nSamplesPerSec, (*fmt_ptr).nChannels) };
    unsafe { CoTaskMemFree(Some(fmt_ptr as *const _)) };
    Some((sr, ch))
}

fn read_equalizer_apo_device_guids() -> HashSet<String> {
    let mut guids = HashSet::new();
    if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags("SOFTWARE\\EqualizerAPO\\Child APO's", KEY_READ)
    {
        for sub in key.enum_keys().flatten() {
            guids.insert(sub.to_lowercase());
        }
    }
    guids
}
