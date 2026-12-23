use std::ffi::c_void;
use windows::core::{implement, Interface, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, EDataFlow, ERole, IMMDevice,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
    DEVICE_STATE, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// PKEY_Device_FriendlyName {a45c254e-df1c-4efd-8020-67d146a850e0}, 14
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

/// Undocumented Windows PolicyConfig COM CLSID & IID (used by SoundSwitch, EarTrumpet, etc.)
const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

#[repr(C)]
struct IPolicyConfigVtbl {
    // IUnknown
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    // IPolicyConfig (unused methods up to SetDefaultEndpoint)
    get_mix_format: usize,
    get_device_format: usize,
    reset_device_format: usize,
    set_device_format: usize,
    get_processing_period: usize,
    set_processing_period: usize,
    get_share_mode: usize,
    set_share_mode: usize,
    get_property_value: usize,
    set_property_value: usize,
    set_default_endpoint:
        unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT,
    set_endpoint_visibility: usize,
}

#[repr(C)]
struct IPolicyConfigRaw {
    vtbl: *const IPolicyConfigVtbl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Headphones,
    Speakers,
    Display,
    Other,
}

#[derive(Clone, Debug)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
}

impl DeviceKind {
    pub fn from_name(name: &str) -> Self {
        let lower = name.to_lowercase();
        if lower.contains("headphone")
            || lower.contains("headset")
            || lower.contains("airpod")
            || lower.contains("earbud")
            || lower.contains("earphone")
            || lower.contains("buds")
            || lower.contains("arctis")
            || lower.contains("wh-1000")
            || lower.contains("wf-1000")
        {
            Self::Headphones
        } else if lower.contains("hdmi")
            || lower.contains("displayport")
            || lower.contains("display")
            || lower.contains("monitor")
            || lower.contains("nvidia")
            || lower.contains("amd high definition")
            || lower.contains("lg ")
            || lower.contains("dell ")
            || lower.contains("samsung")
            || lower.contains("benq")
            || lower.contains("asus")
            || lower.contains("acer")
        {
            Self::Display
        } else if lower.contains("speaker")
            || lower.contains("realtek")
            || lower.contains("audio")
            || lower.contains("soundbar")
            || lower.contains("dac")
        {
            Self::Speakers
        } else {
            Self::Other
        }
    }
}

pub fn create_enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

unsafe fn get_device_id(device: &IMMDevice) -> windows::core::Result<String> {
    let pwstr = device.GetId()?;
    let s = pwstr.to_string().unwrap_or_default();
    CoTaskMemFree(Some(pwstr.as_ptr() as *const c_void));
    Ok(s)
}

unsafe fn get_device_name(device: &IMMDevice) -> String {
    let Ok(store): windows::core::Result<IPropertyStore> = device.OpenPropertyStore(STGM_READ)
    else {
        return "Unknown Device".to_string();
    };
    let Ok(prop) = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) else {
        return "Unknown Device".to_string();
    };
    match PropVariantToStringAlloc(&prop) {
        Ok(pwstr) => {
            let s = pwstr.to_string().unwrap_or_else(|_| "Unknown Device".to_string());
            CoTaskMemFree(Some(pwstr.as_ptr() as *const c_void));
            s
        }
        Err(_) => "Unknown Device".to_string(),
    }
}

pub fn list_render_devices(enumerator: &IMMDeviceEnumerator) -> Vec<AudioDevice> {
    unsafe {
        let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return Vec::new();
        };
        let Ok(count) = collection.GetCount() else {
            return Vec::new();
        };
        let mut devices = Vec::with_capacity(count as usize);
        for i in 0..count {
            if let Ok(device) = collection.Item(i) {
                if let Ok(id) = get_device_id(&device) {
                    let name = get_device_name(&device);
                    let kind = DeviceKind::from_name(&name);
                    devices.push(AudioDevice { id, name, kind });
                }
            }
        }
        devices
    }
}

pub fn get_default_render_device_id(enumerator: &IMMDeviceEnumerator) -> Option<String> {
    unsafe {
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .ok()?;
        get_device_id(&device).ok()
    }
}

pub fn set_default_render_device(device_id: &str) -> windows::core::Result<()> {
    let wide_id: Vec<u16> = device_id.encode_utf16().chain(std::iter::once(0)).collect();
    let pcwstr = PCWSTR(wide_id.as_ptr());

    unsafe {
        let unknown: windows::core::IUnknown =
            CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)?;
        let mut raw_ptr: *mut c_void = std::ptr::null_mut();
        unknown
            .query(&IID_POLICY_CONFIG, &mut raw_ptr)
            .ok()?;

        if raw_ptr.is_null() {
            return Err(windows::core::Error::from(HRESULT(-1)));
        }

        let policy = raw_ptr as *mut IPolicyConfigRaw;
        let vtbl = &*(*policy).vtbl;

        let hr_console = (vtbl.set_default_endpoint)(raw_ptr, pcwstr, eConsole);
        let hr_multimedia = (vtbl.set_default_endpoint)(raw_ptr, pcwstr, eMultimedia);
        let hr_comms = (vtbl.set_default_endpoint)(raw_ptr, pcwstr, eCommunications);

        (vtbl.release)(raw_ptr);

        hr_console.ok()?;
        hr_multimedia.ok()?;
        hr_comms.ok()?;
    }

    Ok(())
}

/// Event-driven listener that notifies our hidden window whenever audio endpoints change.
#[implement(IMMNotificationClient)]
pub struct AudioNotificationClient {
    hwnd: isize,
    msg: u32,
}

impl AudioNotificationClient {
    pub fn new(hwnd: HWND, msg: u32) -> Self {
        Self {
            hwnd: hwnd.0 as isize,
            msg,
        }
    }

    fn notify(&self) {
        unsafe {
            let _ = PostMessageW(HWND(self.hwnd as *mut c_void), self.msg, WPARAM(0), LPARAM(0));
        }
    }
}

impl IMMNotificationClient_Impl for AudioNotificationClient_Impl {
    fn OnDeviceStateChanged(&self, _pwstrdeviceid: &PCWSTR, _dwnewstate: DEVICE_STATE) -> windows::core::Result<()> {
        self.notify();
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        self.notify();
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        self.notify();
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _pwstrdefaultdeviceid: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender && role == eConsole {
            self.notify();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}
