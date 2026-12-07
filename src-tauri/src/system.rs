//! Battery and network state for the top bar, read from `/sys` (Linux only).

use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct SystemStatus {
    /// Battery charge in percent, when there is a battery.
    battery: Option<u8>,
    /// Plugged in and charging (or full on the charger).
    charging: bool,
    /// "wifi", "ethernet" or none when offline (or unknown).
    network: Option<&'static str>,
}

#[tauri::command]
pub fn system_status() -> SystemStatus {
    if cfg!(target_os = "linux") {
        read(Path::new("/sys/class"))
    } else {
        SystemStatus::default()
    }
}

fn read_trim(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim().to_owned())
}

fn read(class: &Path) -> SystemStatus {
    let mut s = SystemStatus::default();
    if let Ok(rd) = std::fs::read_dir(class.join("power_supply")) {
        let mut dirs: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        dirs.sort();
        for d in dirs {
            if read_trim(&d.join("type")).as_deref() != Some("Battery") {
                continue;
            }
            // Controllers and mice report batteries too; only the system's counts.
            if read_trim(&d.join("scope")).as_deref() == Some("Device") {
                continue;
            }
            let Some(cap) = read_trim(&d.join("capacity")).and_then(|c| c.parse::<u8>().ok())
            else {
                continue;
            };
            s.battery = Some(cap.min(100));
            s.charging = matches!(
                read_trim(&d.join("status")).as_deref(),
                Some("Charging" | "Full")
            );
            break;
        }
    }
    if let Ok(rd) = std::fs::read_dir(class.join("net")) {
        let mut dirs: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        dirs.sort();
        for d in dirs {
            let name = d.file_name().map(|n| n.to_string_lossy().into_owned());
            if name.as_deref() == Some("lo")
                || read_trim(&d.join("operstate")).as_deref() != Some("up")
            {
                continue;
            }
            // Virtual links (bridges, VPNs, docker) have no device.
            if !d.join("device").exists() {
                continue;
            }
            if d.join("wireless").exists() || d.join("phy80211").exists() {
                s.network = Some("wifi");
                break;
            }
            s.network.get_or_insert("ethernet");
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(p: &Path, v: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, v).unwrap();
    }

    #[test]
    fn reads_battery_and_wifi() {
        let dir = tempfile::tempdir().unwrap();
        let c = dir.path();
        write(&c.join("power_supply/ACAD/type"), "Mains\n");
        write(&c.join("power_supply/hid-pad/type"), "Battery\n");
        write(&c.join("power_supply/hid-pad/scope"), "Device\n");
        write(&c.join("power_supply/hid-pad/capacity"), "10\n");
        write(&c.join("power_supply/BAT1/type"), "Battery\n");
        write(&c.join("power_supply/BAT1/capacity"), "68\n");
        write(&c.join("power_supply/BAT1/status"), "Charging\n");
        write(&c.join("net/lo/operstate"), "unknown\n");
        write(&c.join("net/docker0/operstate"), "up\n");
        write(&c.join("net/enp1/operstate"), "down\n");
        fs::create_dir_all(c.join("net/enp1/device")).unwrap();
        write(&c.join("net/wlan0/operstate"), "up\n");
        fs::create_dir_all(c.join("net/wlan0/device")).unwrap();
        fs::create_dir_all(c.join("net/wlan0/wireless")).unwrap();
        assert_eq!(
            read(c),
            SystemStatus {
                battery: Some(68),
                charging: true,
                network: Some("wifi")
            }
        );
    }

    #[test]
    fn nothing_found() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), SystemStatus::default());
    }
}
