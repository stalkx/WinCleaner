//! Exact GPU-driver shader-cache folders shared by the scanner and policy.
//!
//! Every path points at a rebuildable cache leaf produced by NVIDIA, AMD, or
//! Intel graphics drivers. Vendor roots themselves, install directories,
//! profiles, and game data are never included. Both the scanner categories and
//! the deny-by-default [`crate::safety::SafetyPolicy`] build their lists from
//! this module so the approved policy can never drift from what is measured.

use std::env;
use std::path::{Path, PathBuf};

/// Graphics-driver vendors whose shader caches ClearWin can measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
}

impl GpuVendor {
    pub(crate) const ALL: [Self; 3] = [Self::Nvidia, Self::Amd, Self::Intel];

    pub(crate) const fn category_id(self) -> &'static str {
        match self {
            Self::Nvidia => "nvidia-shader-cache",
            Self::Amd => "amd-shader-cache",
            Self::Intel => "intel-shader-cache",
        }
    }
}

/// Per-user and machine locations derived from the Windows environment. Kept
/// as a plain value so path discovery can be tested without mutating process
/// environment variables.
#[derive(Debug, Clone, Default)]
struct UserLocations {
    local_app_data: Option<PathBuf>,
    app_data: Option<PathBuf>,
    local_low: Option<PathBuf>,
    program_data: Option<PathBuf>,
}

impl UserLocations {
    fn current() -> Self {
        let local_app_data = env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let app_data = env::var_os("APPDATA").map(PathBuf::from);
        let local_low = env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .map(|profile| profile.join("AppData").join("LocalLow"));
        let program_data = env::var_os("ProgramData").map(PathBuf::from);
        Self {
            local_app_data,
            app_data,
            local_low,
            program_data,
        }
    }
}

/// Candidate cache roots for each supported vendor using the current process
/// environment. Missing environment variables simply omit those roots.
pub(crate) fn vendor_cache_roots() -> Vec<(GpuVendor, Vec<PathBuf>)> {
    let locations = UserLocations::current();
    GpuVendor::ALL
        .into_iter()
        .map(|vendor| (vendor, cache_roots_from(vendor, &locations)))
        .collect()
}

/// Every potential vendor shader-cache root, used to extend the approved set.
pub(crate) fn all_cache_roots() -> Vec<PathBuf> {
    vendor_cache_roots()
        .into_iter()
        .flat_map(|(_, roots)| roots)
        .collect()
}

fn cache_roots_from(vendor: GpuVendor, locations: &UserLocations) -> Vec<PathBuf> {
    let mut roots = Vec::new();

    match vendor {
        GpuVendor::Nvidia => {
            // Current and recent drivers.
            push_under(
                &mut roots,
                locations.local_app_data.as_deref(),
                &["NVIDIA", "DXCache"],
            );
            push_under(
                &mut roots,
                locations.local_app_data.as_deref(),
                &["NVIDIA", "GLCache"],
            );
            push_under(
                &mut roots,
                locations.local_app_data.as_deref(),
                &["NVIDIA", "ComputeCache"],
            );
            push_under(
                &mut roots,
                locations.local_app_data.as_deref(),
                &["NVIDIA", "OptixCache"],
            );
            push_under(
                &mut roots,
                locations.app_data.as_deref(),
                &["NVIDIA", "ComputeCache"],
            );
            push_under(
                &mut roots,
                locations.local_low.as_deref(),
                &["NVIDIA", "PerDriverVersion", "DXCache"],
            );
            push_under(
                &mut roots,
                locations.local_low.as_deref(),
                &["NVIDIA", "PerDriverVersion", "GLCache"],
            );
            // Legacy driver caches (per-user and machine-wide).
            push_under(
                &mut roots,
                locations.local_app_data.as_deref(),
                &["NVIDIA Corporation", "NV_Cache"],
            );
            push_under(
                &mut roots,
                locations.program_data.as_deref(),
                &["NVIDIA Corporation", "NV_Cache"],
            );
        }
        GpuVendor::Amd => {
            // Radeon shader caches historically lived under both Local and
            // LocalLow depending on driver version.
            for folder in [
                "Dx9Cache",
                "DxCache",
                "DxcCache",
                "GLCache",
                "OglpCache",
                "VkCache",
            ] {
                push_under(
                    &mut roots,
                    locations.local_app_data.as_deref(),
                    &["AMD", folder],
                );
                push_under(&mut roots, locations.local_low.as_deref(), &["AMD", folder]);
            }
        }
        GpuVendor::Intel => {
            push_under(
                &mut roots,
                locations.local_app_data.as_deref(),
                &["Intel", "ShaderCache"],
            );
            push_under(
                &mut roots,
                locations.local_low.as_deref(),
                &["Intel", "ShaderCache"],
            );
        }
    }

    roots.sort();
    roots.dedup();
    roots
}

fn push_under(roots: &mut Vec<PathBuf>, base: Option<&Path>, parts: &[&str]) {
    if let Some(base) = base {
        let mut path = base.to_path_buf();
        path.extend(parts);
        roots.push(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locations() -> UserLocations {
        let profile = PathBuf::from(r"C:\Users\Test");
        UserLocations {
            local_app_data: Some(profile.join(r"AppData\Local")),
            app_data: Some(profile.join(r"AppData\Roaming")),
            local_low: Some(profile.join(r"AppData\LocalLow")),
            program_data: Some(PathBuf::from(r"C:\ProgramData")),
        }
    }

    #[test]
    fn nvidia_roots_cover_current_and_legacy_shader_caches_only() {
        let roots = cache_roots_from(GpuVendor::Nvidia, &locations());

        for expected in [
            r"C:\Users\Test\AppData\Local\NVIDIA\DXCache",
            r"C:\Users\Test\AppData\Local\NVIDIA\GLCache",
            r"C:\Users\Test\AppData\Local\NVIDIA\ComputeCache",
            r"C:\Users\Test\AppData\Local\NVIDIA\OptixCache",
            r"C:\Users\Test\AppData\Roaming\NVIDIA\ComputeCache",
            r"C:\Users\Test\AppData\LocalLow\NVIDIA\PerDriverVersion\DXCache",
            r"C:\Users\Test\AppData\LocalLow\NVIDIA\PerDriverVersion\GLCache",
            r"C:\Users\Test\AppData\Local\NVIDIA Corporation\NV_Cache",
            r"C:\ProgramData\NVIDIA Corporation\NV_Cache",
        ] {
            assert!(
                roots.iter().any(|root| root == Path::new(expected)),
                "missing NVIDIA cache root {expected}"
            );
        }
        assert!(
            !roots
                .iter()
                .any(|root| root == Path::new(r"C:\Users\Test\AppData\Local\NVIDIA"))
        );
        assert!(
            !roots
                .iter()
                .any(|root| root == Path::new(r"C:\Users\Test\AppData\LocalLow\NVIDIA"))
        );
        assert!(
            !roots
                .iter()
                .any(|root| root == Path::new(r"C:\ProgramData\NVIDIA Corporation"))
        );
    }

    #[test]
    fn amd_roots_cover_both_cache_locations() {
        let roots = cache_roots_from(GpuVendor::Amd, &locations());

        for base in [
            r"C:\Users\Test\AppData\Local\AMD",
            r"C:\Users\Test\AppData\LocalLow\AMD",
        ] {
            for folder in [
                "Dx9Cache",
                "DxCache",
                "DxcCache",
                "GLCache",
                "OglpCache",
                "VkCache",
            ] {
                let expected = format!(r"{base}\{folder}");
                assert!(
                    roots.iter().any(|root| root == Path::new(&expected)),
                    "missing AMD cache root {expected}"
                );
            }
            assert!(!roots.iter().any(|root| root == Path::new(base)));
        }
    }

    #[test]
    fn intel_roots_cover_both_cache_locations() {
        let roots = cache_roots_from(GpuVendor::Intel, &locations());

        for expected in [
            r"C:\Users\Test\AppData\Local\Intel\ShaderCache",
            r"C:\Users\Test\AppData\LocalLow\Intel\ShaderCache",
        ] {
            assert!(
                roots.iter().any(|root| root == Path::new(expected)),
                "missing Intel cache root {expected}"
            );
        }
        assert!(
            !roots
                .iter()
                .any(|root| root == Path::new(r"C:\Users\Test\AppData\Local\Intel"))
        );
        assert!(
            !roots
                .iter()
                .any(|root| root == Path::new(r"C:\Users\Test\AppData\LocalLow\Intel"))
        );
    }

    #[test]
    fn missing_environment_locations_produce_no_roots() {
        let empty = UserLocations::default();
        for vendor in GpuVendor::ALL {
            assert!(cache_roots_from(vendor, &empty).is_empty());
        }
    }
}
