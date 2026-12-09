//! Minimal Windows HID transport for the pedal's configuration interface (MI_01).
//!
//! Uses SetupAPI to find the device path and overlapped `ReadFile`/`WriteFile`
//! so reads can time out instead of blocking forever.

use std::io;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{HidD_FlushQueue, HidD_GetHidGuid};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
    WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_sys::core::GUID;

use crate::proto::Report;

/// Device-interface paths of every present HID interface matching `vid`/`pid`/`interface`.
pub fn find_paths(vid: u16, pid: u16, interface: u8) -> io::Result<Vec<String>> {
    let needle = format!("vid_{vid:04x}&pid_{pid:04x}&mi_{interface:02x}");
    let mut out = Vec::new();
    unsafe {
        let mut guid: GUID = std::mem::zeroed();
        HidD_GetHidGuid(&mut guid);
        let set = SetupDiGetClassDevsW(
            &guid,
            null(),
            null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if set as isize == -1 {
            return Err(io::Error::last_os_error());
        }
        let mut index = 0;
        loop {
            let mut data: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            data.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(set, null(), &guid, index, &mut data) == 0 {
                break;
            }
            index += 1;

            let mut required = 0u32;
            SetupDiGetDeviceInterfaceDetailW(set, &data, null_mut(), 0, &mut required, null_mut());
            if required == 0 {
                continue;
            }
            // u32 buffer keeps the struct's 4-byte alignment.
            let mut buf = vec![0u32; (required as usize).div_ceil(4)];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(
                set,
                &data,
                detail,
                required,
                null_mut(),
                null_mut(),
            ) == 0
            {
                continue;
            }
            let path_ptr = (*detail).DevicePath.as_ptr();
            let mut len = 0;
            while *path_ptr.add(len) != 0 {
                len += 1;
            }
            let path = String::from_utf16_lossy(std::slice::from_raw_parts(path_ptr, len));
            if path.to_ascii_lowercase().contains(&needle) {
                out.push(path);
            }
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    Ok(out)
}

pub struct HidDevice {
    handle: HANDLE,
    event: HANDLE,
}

impl HidDevice {
    pub fn open(path: &str) -> io::Result<Self> {
        let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let handle = CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            let event = CreateEventW(null(), 1, 0, null());
            if event.is_null() {
                let err = io::Error::last_os_error();
                CloseHandle(handle);
                return Err(err);
            }
            Ok(Self { handle, event })
        }
    }

    /// Drop any input reports Windows has already buffered.
    pub fn flush(&self) {
        unsafe {
            HidD_FlushQueue(self.handle);
        }
    }

    /// Send one 8-byte report (prefixed with report ID 0).
    pub fn write(&self, report: &Report) -> io::Result<()> {
        let mut buf = [0u8; 9];
        buf[1..].copy_from_slice(report);
        let n = self.overlapped(1000, |ov| unsafe {
            WriteFile(self.handle, buf.as_ptr(), buf.len() as u32, null_mut(), ov)
        })?;
        match n {
            Some(9) => Ok(()),
            Some(n) => Err(io::Error::other(format!("short write: {n} of 9 bytes"))),
            None => Err(io::Error::new(io::ErrorKind::TimedOut, "write timed out")),
        }
    }

    /// Read one 8-byte report, or `None` if nothing arrives within `timeout_ms`.
    pub fn read(&self, timeout_ms: u32) -> io::Result<Option<Report>> {
        let mut buf = [0u8; 9];
        let ptr = buf.as_mut_ptr();
        let n = self.overlapped(timeout_ms, |ov| unsafe {
            ReadFile(self.handle, ptr, 9, null_mut(), ov)
        })?;
        Ok(match n {
            Some(n) if n >= 9 => Some(buf[1..9].try_into().unwrap()),
            Some(n) => return Err(io::Error::other(format!("short read: {n} bytes"))),
            None => None,
        })
    }

    /// Run one overlapped I/O call; returns bytes transferred, or `None` on timeout
    /// (after cancelling the request).
    fn overlapped(
        &self,
        timeout_ms: u32,
        start: impl FnOnce(*mut OVERLAPPED) -> i32,
    ) -> io::Result<Option<u32>> {
        unsafe {
            let mut ov: OVERLAPPED = std::mem::zeroed();
            ov.hEvent = self.event;
            if start(&mut ov) == 0 && GetLastError() != ERROR_IO_PENDING {
                return Err(io::Error::last_os_error());
            }
            let timed_out = WaitForSingleObject(self.event, timeout_ms) != WAIT_OBJECT_0;
            if timed_out {
                CancelIoEx(self.handle, &ov);
            }
            let mut transferred = 0u32;
            // Wait for completion (or cancellation) so the buffer is no longer in use.
            let ok = GetOverlappedResult(self.handle, &ov, &mut transferred, 1);
            if timed_out {
                return Ok(None);
            }
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Some(transferred))
        }
    }
}

impl Drop for HidDevice {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.event);
            CloseHandle(self.handle);
        }
    }
}
