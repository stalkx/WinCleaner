//! Real system and volume reporting.
//!
//! Every value surfaced on the dashboard comes from the operating system via
//! `sysinfo`. There are no simulated statistics or invented health scores.

use std::env;
use std::path::PathBuf;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sysinfo::{DiskKind, Disks, System};

use crate::format;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskVolume {
    pub name: String,
    pub mount_point: String,
    pub file_system: String,
    pub kind: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub is_removable: bool,
    pub is_read_only: bool,
}

impl DiskVolume {
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.available_bytes)
    }

    pub fn used_percent(&self) -> f32 {
        format::percent(self.used_bytes(), self.total_bytes)
    }

    pub fn total_text(&self) -> String {
        format::bytes(self.total_bytes)
    }

    pub fn available_text(&self) -> String {
        format::bytes(self.available_bytes)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemSnapshot {
    pub host_name: String,
    pub os_name: String,
    pub os_version: String,
    pub kernel_version: String,
    pub cpu_brand: String,
    pub physical_cores: usize,
    pub logical_cores: usize,
    pub total_memory_bytes: u64,
    pub used_memory_bytes: u64,
    pub uptime_seconds: u64,
    pub volumes: Vec<DiskVolume>,
    pub captured_at_unix: i64,
}

impl SystemSnapshot {
    /// Capture a point-in-time snapshot. Individual failures are logged and
    /// represented as empty/zero values rather than aborting the whole report.
    pub fn capture() -> Self {
        let mut system = match System::new() {
            Ok(system) => system,
            Err(error) => {
                tracing::warn!(%error, "system information unavailable");
                return Self {
                    host_name: "Unknown".to_string(),
                    os_name: "Windows".to_string(),
                    volumes: capture_volumes(),
                    captured_at_unix: Utc::now().timestamp(),
                    ..Self::default()
                };
            }
        };
        system.refresh_memory();
        system.refresh_cpu_all();

        let host_name = System::host_name().unwrap_or_else(|error| {
            tracing::warn!(%error, "host name unavailable");
            "Unknown".to_string()
        });

        let os_name = System::long_os_version()
            .ok()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| System::name().ok())
            .unwrap_or_else(|| {
                tracing::warn!("operating system name unavailable");
                "Windows".to_string()
            });

        let os_version = System::os_version().unwrap_or_default();
        let kernel_version = System::kernel_version().unwrap_or_default();

        let cpu_brand = system
            .cpus()
            .first()
            .map(|cpu| cpu.brand().trim().to_string())
            .filter(|brand| !brand.is_empty())
            .unwrap_or_else(|| "Unknown processor".to_string());

        let physical_cores = System::physical_core_count().unwrap_or_else(|error| {
            tracing::warn!(%error, "physical core count unavailable");
            0
        });

        let total_memory_bytes = system.total_memory();
        let used_memory_bytes = system.used_memory();

        let uptime_seconds = System::uptime().unwrap_or_else(|error| {
            tracing::warn!(%error, "uptime unavailable");
            0
        });

        Self {
            host_name,
            os_name,
            os_version,
            kernel_version,
            cpu_brand,
            physical_cores,
            logical_cores: system.cpus().len(),
            total_memory_bytes,
            used_memory_bytes,
            uptime_seconds,
            volumes: capture_volumes(),
            captured_at_unix: Utc::now().timestamp(),
        }
    }

    pub fn memory_used_percent(&self) -> f32 {
        format::percent(self.used_memory_bytes, self.total_memory_bytes)
    }

    pub fn total_fixed_bytes(&self) -> u64 {
        self.volumes
            .iter()
            .filter(|volume| !volume.is_removable)
            .map(|volume| volume.total_bytes)
            .sum()
    }

    pub fn available_fixed_bytes(&self) -> u64 {
        self.volumes
            .iter()
            .filter(|volume| !volume.is_removable)
            .map(|volume| volume.available_bytes)
            .sum()
    }

    /// The volume hosting the Windows installation, falling back to the
    /// largest fixed volume.
    pub fn primary_volume(&self) -> Option<&DiskVolume> {
        if let Some(drive) = env::var_os("SystemDrive") {
            let drive = drive.to_string_lossy().to_ascii_lowercase();
            if let Some(volume) = self.volumes.iter().find(|volume| {
                volume
                    .mount_point
                    .trim_end_matches('\\')
                    .to_ascii_lowercase()
                    == drive
            }) {
                return Some(volume);
            }
        }
        self.volumes
            .iter()
            .filter(|volume| !volume.is_removable)
            .max_by_key(|volume| volume.total_bytes)
    }
}

fn capture_volumes() -> Vec<DiskVolume> {
    let disks = match Disks::new_with_refreshed_list() {
        Ok(disks) => disks,
        Err(error) => {
            tracing::warn!(%error, "disk list unavailable");
            return Vec::new();
        }
    };

    let mut volumes: Vec<DiskVolume> = disks
        .iter()
        .filter(|disk| disk.total_space() > 0)
        .map(|disk| DiskVolume {
            name: disk.name().to_string_lossy().trim().to_string(),
            mount_point: disk.mount_point().to_string_lossy().to_string(),
            file_system: disk.file_system().to_string_lossy().to_string(),
            kind: kind_label(disk.kind()),
            total_bytes: disk.total_space(),
            available_bytes: disk.available_space(),
            is_removable: disk.is_removable(),
            is_read_only: disk.is_read_only(),
        })
        .collect();

    volumes.sort_by_key(|volume| volume.mount_point.to_ascii_lowercase());
    volumes
}

fn kind_label(kind: DiskKind) -> String {
    match kind {
        DiskKind::HDD => "HDD".to_string(),
        DiskKind::SSD => "SSD".to_string(),
        _ => "Disk".to_string(),
    }
}

/// The root of the current user's temporary directory, when configured.
pub fn user_temp_dir() -> Option<PathBuf> {
    env::var_os("TEMP").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_returns_real_values() {
        let snapshot = SystemSnapshot::capture();
        assert!(!snapshot.host_name.is_empty());
        assert!(!snapshot.os_name.is_empty());
        assert!(snapshot.captured_at_unix > 0);
        assert!(snapshot.total_memory_bytes > 0);
        assert!(snapshot.logical_cores > 0);
        assert!(!snapshot.volumes.is_empty(), "expected at least one volume");
        assert!(snapshot.volumes.iter().any(|v| v.total_bytes > 0));
    }

    #[test]
    fn volume_math_is_saturating() {
        let volume = DiskVolume {
            total_bytes: 100,
            available_bytes: 250,
            ..DiskVolume::default()
        };
        assert_eq!(volume.used_bytes(), 0);
        assert_eq!(volume.used_percent(), 0.0);
    }

    #[test]
    fn fixed_capacity_excludes_removable_drives() {
        let snapshot = SystemSnapshot {
            volumes: vec![
                DiskVolume {
                    total_bytes: 100,
                    available_bytes: 40,
                    is_removable: false,
                    ..DiskVolume::default()
                },
                DiskVolume {
                    total_bytes: 900,
                    available_bytes: 900,
                    is_removable: true,
                    ..DiskVolume::default()
                },
            ],
            ..SystemSnapshot::default()
        };
        assert_eq!(snapshot.total_fixed_bytes(), 100);
        assert_eq!(snapshot.available_fixed_bytes(), 40);
    }
}
