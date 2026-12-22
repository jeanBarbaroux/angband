//! Interface COM non documentée `IPolicyConfig`, pour changer le périphérique audio par défaut.
#![allow(non_snake_case)]

use std::ffi::c_void;

use windows::core::{interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT, PCWSTR};
use windows::Win32::Media::Audio::ERole;

pub const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
pub unsafe trait IPolicyConfig: IUnknown {
    pub fn GetMixFormat(&self, a: PCWSTR, b: *mut c_void) -> HRESULT;
    pub fn GetDeviceFormat(&self, a: PCWSTR, b: i32, c: *mut c_void) -> HRESULT;
    pub fn ResetDeviceFormat(&self, a: PCWSTR) -> HRESULT;
    pub fn SetDeviceFormat(&self, a: PCWSTR, b: *mut c_void, c: *mut c_void) -> HRESULT;
    pub fn GetProcessingPeriod(&self, a: PCWSTR, b: i32, c: *mut i64, d: *mut i64) -> HRESULT;
    pub fn SetProcessingPeriod(&self, a: PCWSTR, b: *mut i64) -> HRESULT;
    pub fn GetShareMode(&self, a: PCWSTR, b: *mut c_void) -> HRESULT;
    pub fn SetShareMode(&self, a: PCWSTR, b: *mut c_void) -> HRESULT;
    pub fn GetPropertyValue(&self, a: PCWSTR, b: *const c_void, c: *mut c_void) -> HRESULT;
    pub fn SetPropertyValue(&self, a: PCWSTR, b: *const c_void, c: *mut c_void) -> HRESULT;
    pub fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    pub fn SetEndpointVisibility(&self, a: PCWSTR, b: i32) -> HRESULT;
}
