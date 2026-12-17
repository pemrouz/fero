//! A server's start. So far its first check: a server runs on Linux only
//! (spec/SHELL.md 0, pick 2), and anywhere else it refuses to start with
//! `no-server-here` (126), naming Linux (SHELL 2.14). The laptop runs its
//! servers in WSL2, which is Linux.

use crate::Refused;

/// The platform this build runs on, as the standard library names it.
pub const OS: &str = std::env::consts::OS;

/// Whether a server may start here.
///
/// # Errors
/// `no-server-here` on any platform but Linux.
pub fn check() -> Result<(), Refused> {
    platform(OS)
}

/// Whether a server may start on the platform `os` names.
///
/// # Errors
/// `no-server-here` when `os` is not `linux`.
pub fn platform(os: &str) -> Result<(), Refused> {
    if os == "linux" {
        Ok(())
    } else {
        Err(Refused::no_server_here(format!(
            "a fero server runs on Linux only, and this is {os}; on Windows, run it inside WSL2"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_starts() {
        assert_eq!(platform("linux"), Ok(()));
    }

    #[test]
    fn any_other_platform_is_refused_naming_linux() {
        for os in ["macos", "windows", "freebsd", "unknown", ""] {
            let r = platform(os).unwrap_err();
            assert_eq!((r.name, r.code), ("no-server-here", 126), "{os}");
            assert!(r.why.contains("Linux"), "{r}");
        }
    }

    #[test]
    fn this_build_names_its_platform() {
        assert_eq!(check().is_ok(), OS == "linux");
    }
}
