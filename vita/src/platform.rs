//! What differs between the PS Vita and a PC (where the app runs for development):
//! folders, launching other apps, free space, power and battery.

use std::path::PathBuf;

/// Where Romulus keeps its settings, cache, covers and downloaded games.
pub fn data_dir() -> PathBuf {
    if cfg!(target_os = "vita") {
        PathBuf::from("ux0:data/Romulus")
    } else {
        std::env::var_os("ROMULUS_VITA_DATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("vita-data"))
    }
}

/// Where Adrenaline looks for PSP ISO and CSO files.
pub fn psp_iso_dir() -> PathBuf {
    if cfg!(target_os = "vita") {
        PathBuf::from("ux0:pspemu/ISO")
    } else {
        data_dir().join("pspemu/ISO")
    }
}

#[cfg(target_os = "vita")]
mod imp {
    use std::ffi::CString;
    use vitasdk_sys as sys;

    pub fn launch_uri(uri: &str) -> Result<(), String> {
        let c = CString::new(uri).map_err(|_| "bad launch address".to_string())?;
        // SAFETY: a valid NUL-terminated string; the call copies it.
        let r = unsafe { sys::sceAppMgrLaunchAppByUri(0xFFFFF, c.as_ptr()) };
        if r < 0 {
            Err(format!(
                "the system refused to start it (0x{:08X})",
                r as u32
            ))
        } else {
            Ok(())
        }
    }

    #[repr(C)]
    struct DevInfo {
        max: u64,
        free: u64,
        cluster: u32,
        unk: *mut core::ffi::c_void,
    }

    pub fn free_space(dev: &str) -> Option<u64> {
        let c = CString::new(dev).ok()?;
        let mut info = DevInfo {
            max: 0,
            free: 0,
            cluster: 0,
            unk: core::ptr::null_mut(),
        };
        // SAFETY: 0x3001 fills a struct of exactly this layout.
        let r = unsafe {
            sys::sceIoDevctl(
                c.as_ptr(),
                0x3001,
                core::ptr::null_mut(),
                0,
                (&mut info as *mut DevInfo).cast(),
                core::mem::size_of::<DevInfo>() as i32,
            )
        };
        (r >= 0).then_some(info.free)
    }

    /// Keep the Vita from sleeping (call regularly while downloading).
    pub fn keep_awake() {
        // SAFETY: plain system call without pointers.
        unsafe {
            sys::sceKernelPowerTick(sys::SCE_KERNEL_POWER_TICK_DISABLE_AUTO_SUSPEND);
        }
    }

    pub fn battery() -> Option<(u8, bool)> {
        // SAFETY: plain system calls without pointers.
        let (pct, charging) = unsafe {
            (
                sys::scePowerGetBatteryLifePercent(),
                sys::scePowerIsBatteryCharging(),
            )
        };
        (pct >= 0).then_some((pct.min(100) as u8, charging != 0))
    }
}

#[cfg(not(target_os = "vita"))]
mod imp {
    pub fn launch_uri(uri: &str) -> Result<(), String> {
        tracing::info!("would launch {uri}");
        Err(format!("only on the Vita: {uri}"))
    }
    pub fn free_space(_dev: &str) -> Option<u64> {
        None
    }
    pub fn keep_awake() {}
    pub fn battery() -> Option<(u8, bool)> {
        None
    }
}

pub use imp::{battery, free_space, keep_awake, launch_uri};

/// The device part of a Vita path (`ux0:` of `ux0:data/x`), for free-space checks.
pub fn device_of(path: &std::path::Path) -> Option<String> {
    let s = path.to_str()?;
    let i = s.find(':')?;
    Some(s[..=i].to_string())
}
