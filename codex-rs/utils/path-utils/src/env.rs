//! Functions for environment detection that need to be shared across crates.

/// Returns true if the current process is running under Windows Subsystem for Linux.
pub fn is_wsl() -> bool {
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WSL_DISTRO_NAME").is_some()
            || std::env::var_os("WSL_INTEROP").is_some()
        {
            return true;
        }
        match std::fs::read_to_string("/proc/version") {
            Ok(version) => {
                let version = version.to_ascii_lowercase();
                version.contains("microsoft") || version.contains("wsl")
            }
            Err(_) => false,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}
