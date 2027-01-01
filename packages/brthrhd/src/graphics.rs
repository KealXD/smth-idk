//! Whether the graphics card gets used at all. A game drawn on the CPU is the usual reason for "my game is very slow",
//! and in a Flatpak it takes no more than a driver update to get there.

/// What the launcher's own window is drawn with, as the driver calls it
#[must_use]
pub fn is_software(driver: &str, renderer: &str) -> bool {
    const NAMES: [&str; 7] = [
        "llvmpipe",
        "softpipe",
        "swrast",
        "software rasterizer",
        "gdi generic",
        "microsoft basic render",
        "lavapipe",
    ];
    let renderer = renderer.to_lowercase();
    driver.eq_ignore_ascii_case("software") || NAMES.iter().any(|name| renderer.contains(name))
}

/// What gets the card going again
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fix {
    /// Windows has nothing but its basic driver
    WindowsDriver,
    /// The Flatpak runtime lacks the NVIDIA driver in the version the system has
    FlatpakNvidia { driver: String },
    FlatpakUpdate,
    /// The driver runs, but not for OpenGL
    NvidiaReinstall { driver: String },
    NoDriver,
}

impl Fix {
    #[must_use]
    pub fn of(windows: bool, flatpak: bool, nvidia: Option<String>) -> Self {
        match nvidia {
            _ if windows => Self::WindowsDriver,
            Some(driver) if flatpak => Self::FlatpakNvidia { driver },
            None if flatpak => Self::FlatpakUpdate,
            Some(driver) => Self::NvidiaReinstall { driver },
            None => Self::NoDriver,
        }
    }

    #[must_use]
    pub fn here() -> Self {
        Self::of(cfg!(windows), in_flatpak(), nvidia_driver())
    }

    /// What to type in a terminal
    #[must_use]
    pub fn command(&self) -> Option<String> {
        match self {
            Self::WindowsDriver => None,
            Self::FlatpakNvidia { driver } => Some(format!("flatpak install flathub {}", flatpak_nvidia(driver))),
            Self::FlatpakUpdate => Some("flatpak update".to_owned()),
            Self::NvidiaReinstall { .. } | Self::NoDriver => Some("sudo ubuntu-drivers install".to_owned()),
        }
    }
}

/// The package with the NVIDIA driver of that version for Flatpak's programs
#[must_use]
pub fn flatpak_nvidia(driver: &str) -> String {
    format!("org.freedesktop.Platform.GL.nvidia-{}", driver.replace('.', "-"))
}

#[must_use]
pub fn in_flatpak() -> bool {
    cfg!(target_os = "linux") && std::path::Path::new("/.flatpak-info").exists()
}

/// The version of the NVIDIA driver that runs, if one does
#[must_use]
pub fn nvidia_driver() -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    // visible inside a Flatpak too, which the other may not be
    let told = std::fs::read_to_string("/proc/driver/nvidia/version").ok();
    told.as_deref().and_then(nvidia_version).or_else(|| {
        let version = std::fs::read_to_string("/sys/module/nvidia/version").ok()?;
        Some(version.trim().to_owned()).filter(|v| !v.is_empty())
    })
}

/// `NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  570.133.07  Release Build` → `570.133.07`
fn nvidia_version(told: &str) -> Option<String> {
    let (_, after) = told.split_once("Kernel Module")?;
    let number = |word: &&str| word.contains('.') && word.split('.').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    after.lines().next()?.split_whitespace().find(number).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_drawing_is_recognised() {
        for name in [
            "llvmpipe (LLVM 20.1.2, 256 bits)",
            "GDI Generic",
            "Microsoft Basic Render Driver",
            "softpipe",
            "Software Rasterizer",
        ] {
            assert!(is_software("OpenGL", name), "{name}");
        }
        for name in ["NVIDIA GeForce RTX 3050", "Mesa Intel(R) UHD Graphics 620 (KBL GT2)", "AMD Radeon RX 7600", ""] {
            assert!(!is_software("Vulkan", name), "{name}");
        }
        assert!(is_software("Software", ""));
    }

    #[test]
    fn versions_of_both_nvidia_modules() {
        let closed = "NVRM version: NVIDIA UNIX x86_64 Kernel Module  550.120  Fri Sep 13 10:10:01 UTC 2024\nGCC version: gcc 13.2";
        let open = "NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  570.133.07  Release Build  (dvs@x)";
        assert_eq!(nvidia_version(closed).as_deref(), Some("550.120"));
        assert_eq!(nvidia_version(open).as_deref(), Some("570.133.07"));
        assert_eq!(nvidia_version("GCC version: 13.2"), None);
    }

    #[test]
    fn the_fix_fits_the_system() {
        let nvidia = || Some("570.133.07".to_owned());
        assert_eq!(Fix::of(true, false, None), Fix::WindowsDriver);
        assert_eq!(Fix::of(true, false, None).command(), None);
        assert_eq!(
            Fix::of(false, true, nvidia()).command().unwrap(),
            "flatpak install flathub org.freedesktop.Platform.GL.nvidia-570-133-07"
        );
        assert_eq!(Fix::of(false, true, None), Fix::FlatpakUpdate);
        assert!(matches!(Fix::of(false, false, nvidia()), Fix::NvidiaReinstall { .. }));
        assert_eq!(Fix::of(false, false, None), Fix::NoDriver);
    }
}
