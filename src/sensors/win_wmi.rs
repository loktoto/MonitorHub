//! Lightweight zero-crate Windows WMI COM reader (`ole32.dll` + `oleaut32.dll`).
//!
//! Replaces the heavy `wmi` + `windows 0.62` + `futures` crate graph with direct
//! `IWbemLocator` / `IWbemServices` COM calls (~4 KiB compiled) while preserving
//! full read-only access to `ROOT\WMI` (`MSAcpi_ThermalZoneTemperature`) and
//! optional local WMI sensor namespaces (`ROOT\LibreHardwareMonitor`,
//! `ROOT\OpenHardwareMonitor`).

#![cfg(target_os = "windows")]

use std::ffi::c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const CLSID_WBEM_LOCATOR: Guid = Guid { data1: 0x4590_f811, data2: 0x1d3a, data3: 0x11d0, data4: [0x89, 0x1f, 0x00, 0xaa, 0x00, 0x4b, 0x2e, 0x24] };

const IID_IWBEM_LOCATOR: Guid = Guid { data1: 0xdc12_a687, data2: 0x737f, data3: 0x11cf, data4: [0x88, 0x4d, 0x00, 0xaa, 0x00, 0x4b, 0x2e, 0x24] };

const COINIT_MULTITHREADED: u32 = 0x0;
const CLSCTX_INPROC_SERVER: u32 = 0x1;
const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;
const RPC_C_AUTHN_LEVEL_CALL: u32 = 3;
const RPC_C_IMP_LEVEL_IMPERSONATE: u32 = 3;
const EOAC_NONE: u32 = 0;
const WBEM_FLAG_FORWARD_ONLY: i32 = 0x20;
const WBEM_FLAG_RETURN_IMMEDIATELY: i32 = 0x10;
const WBEM_INFINITE: i32 = -1;

const VT_I2: u16 = 2;
const VT_I4: u16 = 3;
const VT_R4: u16 = 4;
const VT_R8: u16 = 5;
const VT_BSTR: u16 = 8;
const VT_BOOL: u16 = 11;
const VT_I8: u16 = 20;
const VT_UI8: u16 = 21;
const VT_UI2: u16 = 18;
const VT_UI4: u16 = 19;

#[repr(C)]
struct Variant {
    vt: u16,
    reserved1: u16,
    reserved2: u16,
    reserved3: u16,
    data: [usize; 2],
}

impl Variant {
    fn empty() -> Self {
        Self { vt: 0, reserved1: 0, reserved2: 0, reserved3: 0, data: [0; 2] }
    }

    fn as_string(&self) -> Option<String> {
        if self.vt != VT_BSTR {
            return None;
        }
        let bstr = self.data[0] as *const u16;
        if bstr.is_null() {
            return None;
        }
        let len = unsafe { SysStringLen(bstr) } as usize;
        if len == 0 {
            return Some(String::new());
        }
        let slice = unsafe { std::slice::from_raw_parts(bstr, len) };
        Some(String::from_utf16_lossy(slice))
    }

    fn as_u32(&self) -> Option<u32> {
        let bytes = self.data[0].to_ne_bytes();
        match self.vt {
            VT_I4 => i32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]).try_into().ok(),
            VT_UI4 => Some(u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])),
            VT_I2 => i16::from_ne_bytes([bytes[0], bytes[1]]).try_into().ok(),
            VT_UI2 => Some(u32::from(u16::from_ne_bytes([bytes[0], bytes[1]]))),
            VT_BSTR => self.as_string()?.trim().parse().ok(),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match self.vt {
            VT_UI8 => Some(self.data[0] as u64),
            VT_I8 => Some(self.data[0] as u64),
            VT_UI4 => Some(self.data[0] as u32 as u64),
            VT_I4 => i32::from_ne_bytes(self.data[0].to_ne_bytes()[..4].try_into().ok()?).try_into().ok(),
            VT_UI2 => Some(u64::from(self.data[0] as u16)),
            VT_I2 => i16::from_ne_bytes(self.data[0].to_ne_bytes()[..2].try_into().ok()?).try_into().ok(),
            VT_BSTR => self.as_string()?.trim().parse().ok(),
            _ => None,
        }
    }

    fn as_f32(&self) -> Option<f32> {
        let bytes = self.data[0].to_ne_bytes();
        match self.vt {
            VT_R4 => Some(f32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])),
            VT_R8 => {
                #[cfg(target_pointer_width = "64")]
                let val = f64::from_bits(self.data[0] as u64) as f32;
                #[cfg(target_pointer_width = "32")]
                let val = f64::from_bits((self.data[0] as u64) | ((self.data[1] as u64) << 32)) as f32;
                Some(val)
            }
            VT_I4 => Some(i32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32),
            VT_UI4 => Some(u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32),
            VT_BSTR => self.as_string()?.trim().parse().ok(),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self.vt {
            VT_BOOL => Some((self.data[0] as u16) != 0),
            VT_BSTR => self.as_string()?.trim().parse().ok(),
            _ => None,
        }
    }
}

impl Drop for Variant {
    fn drop(&mut self) {
        unsafe {
            let _ = VariantClear(self);
        }
    }
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
    fn CoCreateInstance(rclsid: *const Guid, outer: *mut c_void, clsctx: u32, riid: *const Guid, ppv: *mut *mut c_void) -> i32;
    fn CoSetProxyBlanket(
        proxy: *mut c_void,
        authn_svc: u32,
        authz_svc: u32,
        server_princ_name: *const u16,
        authn_level: u32,
        imp_level: u32,
        auth_info: *mut c_void,
        capabilities: u32,
    ) -> i32;
}

#[link(name = "oleaut32")]
extern "system" {
    fn SysAllocStringLen(str_in: *const u16, len: u32) -> *mut u16;
    fn SysFreeString(bstr: *mut u16);
    fn SysStringLen(bstr: *const u16) -> u32;
    fn VariantClear(arg: *mut Variant) -> i32;
}

struct Bstr(*mut u16);

impl Bstr {
    fn new(s: &str) -> Option<Self> {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let ptr = unsafe { SysAllocStringLen(wide.as_ptr(), wide.len() as u32) };
        (!ptr.is_null()).then_some(Self(ptr))
    }
    fn as_ptr(&self) -> *const u16 {
        self.0
    }
}

impl Drop for Bstr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { SysFreeString(self.0) };
        }
    }
}

struct ComPtr(*mut c_void);

impl ComPtr {
    fn as_ptr(&self) -> *mut c_void {
        self.0
    }
    unsafe fn vtable_fn(&self, index: usize) -> *const c_void {
        let vtbl = *(self.0 as *const *const *const c_void);
        *vtbl.add(index)
    }
}

impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let release: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(self.vtable_fn(2));
                release(self.0);
            }
        }
    }
}

pub struct WmiNamespace {
    services: ComPtr,
}

// Each WmiNamespace lives inside the single dedicated telemetry background thread.
unsafe impl Send for WmiNamespace {}

pub struct WmiRow {
    obj: ComPtr,
}

impl WmiRow {
    fn get_variant(&self, property: &str) -> Option<Variant> {
        let wide: Vec<u16> = property.encode_utf16().chain(std::iter::once(0)).collect();
        let mut val = Variant::empty();
        let hr = unsafe {
            let get_fn: extern "system" fn(*mut c_void, *const u16, i32, *mut Variant, *mut i32, *mut i32) -> i32 = std::mem::transmute(self.obj.vtable_fn(4));
            get_fn(self.obj.as_ptr(), wide.as_ptr(), 0, &mut val, std::ptr::null_mut(), std::ptr::null_mut())
        };
        (hr >= 0).then_some(val)
    }

    pub fn string(&self, property: &str) -> Option<String> {
        self.get_variant(property)?.as_string()
    }

    pub fn u32(&self, property: &str) -> Option<u32> {
        self.get_variant(property)?.as_u32()
    }

    pub fn u64(&self, property: &str) -> Option<u64> {
        self.get_variant(property)?.as_u64()
    }

    pub fn f32(&self, property: &str) -> Option<f32> {
        self.get_variant(property)?.as_f32()
    }

    pub fn bool(&self, property: &str) -> Option<bool> {
        self.get_variant(property)?.as_bool()
    }
}

impl WmiNamespace {
    pub fn connect(namespace: &str) -> Option<Self> {
        unsafe {
            let _ = CoInitializeEx(std::ptr::null_mut(), COINIT_MULTITHREADED);
        }
        let mut locator_ptr: *mut c_void = std::ptr::null_mut();
        let hr = unsafe { CoCreateInstance(&CLSID_WBEM_LOCATOR, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_IWBEM_LOCATOR, &mut locator_ptr) };
        if hr < 0 || locator_ptr.is_null() {
            return None;
        }
        let locator = ComPtr(locator_ptr);
        let ns = Bstr::new(namespace)?;
        let mut services_ptr: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            let connect_fn: extern "system" fn(
                *mut c_void,
                *const u16,
                *const u16,
                *const u16,
                *const u16,
                i32,
                *const u16,
                *mut c_void,
                *mut *mut c_void,
            ) -> i32 = std::mem::transmute(locator.vtable_fn(3));
            connect_fn(
                locator.as_ptr(),
                ns.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut services_ptr,
            )
        };
        if hr < 0 || services_ptr.is_null() {
            return None;
        }
        let services = ComPtr(services_ptr);
        unsafe {
            let _ = CoSetProxyBlanket(
                services.as_ptr(),
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                std::ptr::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                std::ptr::null_mut(),
                EOAC_NONE,
            );
        }
        Some(Self { services })
    }

    pub fn query(&self, wql: &str) -> Option<Vec<WmiRow>> {
        let lang = Bstr::new("WQL")?;
        let query = Bstr::new(wql)?;
        let mut enum_ptr: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            let exec_fn: extern "system" fn(*mut c_void, *const u16, *const u16, i32, *mut c_void, *mut *mut c_void) -> i32 =
                std::mem::transmute(self.services.vtable_fn(20));
            exec_fn(
                self.services.as_ptr(),
                lang.as_ptr(),
                query.as_ptr(),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                std::ptr::null_mut(),
                &mut enum_ptr,
            )
        };
        if hr < 0 || enum_ptr.is_null() {
            return None;
        }
        let enumerator = ComPtr(enum_ptr);
        let next_fn: extern "system" fn(*mut c_void, i32, u32, *mut *mut c_void, *mut u32) -> i32 = unsafe { std::mem::transmute(enumerator.vtable_fn(4)) };
        let mut rows = Vec::new();
        for _ in 0..4096 {
            let mut obj_ptr: *mut c_void = std::ptr::null_mut();
            let mut returned = 0u32;
            let hr = next_fn(enumerator.as_ptr(), WBEM_INFINITE, 1, &mut obj_ptr, &mut returned);
            if hr != 0 || returned == 0 || obj_ptr.is_null() {
                break;
            }
            rows.push(WmiRow { obj: ComPtr(obj_ptr) });
        }
        Some(rows)
    }
}
