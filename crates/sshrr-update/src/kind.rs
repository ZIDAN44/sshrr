//! How the running copy was installed, which decides the release file that updates it and how
//! it's put in place (`install.rs`).
//!
//! | Installed from | Told apart by | Updated with |
//! |---|---|---|
//! | Windows MSI | the folder the MSI recorded (`HKCU\Software\sshrr`, `InstallDir`) | the `.msi` (per user, no administrator) |
//! | Windows zip | `portable.txt` beside `sshrr.exe` | the `.zip`, unpacked over the folder |
//! | macOS `.dmg` | running inside `sshrr.app` in a folder this user can write | the `.dmg`'s `sshrr.app` |
//! | AppImage | `APPIMAGE`, and running from inside that image | the `.AppImage`, renamed over it |
//! | deb / rpm / Arch | `/usr/bin/sshrr` that `dpkg`, `rpm` or `pacman` owns | the package, after the system asks for a password |
//! | Linux tarball | `bin/sshrr` beside `share/applications/sshrr.desktop`, writable | the `.tar.gz`, unpacked over it |
//! | Flatpak | the sandbox (`FLATPAK_ID`) | the `.flatpak`, opened in the software installer |
//!
//! Anything else (built from source, Nix, FreeBSD's `/usr/local` tree, a folder this user can't
//! write) isn't replaced: the user gets the release page and the reason.

use std::path::{Path, PathBuf};

/// sshrr's Flatpak id (packaging/linux/flatpak).
pub const APP_ID: &str = "dev.sshrr.sshrr";

/// The file beside `sshrr.exe` that marks the portable zip (packaging/windows/package.ps1).
pub const PORTABLE_MARKER: &str = "portable.txt";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Package {
    Deb,
    Rpm,
    Arch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The Windows installer; `exe` is the installed `sshrr.exe`.
    Msi { exe: PathBuf },
    /// The Windows zip, unpacked into `dir`.
    Portable { dir: PathBuf },
    /// `sshrr.app` at `bundle`.
    MacApp { bundle: PathBuf },
    /// The AppImage file at `image`.
    AppImage { image: PathBuf },
    /// A system package.
    Package { tool: Package },
    /// The Linux tarball, unpacked at `root` (`root/bin/sshrr`).
    Tarball { root: PathBuf },
    /// The Flatpak bundle.
    Flatpak,
}

impl Kind {
    /// The end of the release file's name that updates this copy (`-windows-x64.msi`).
    pub fn suffix(&self) -> Option<String> {
        suffix_for(self, std::env::consts::ARCH)
    }

    /// The file this kind updates from, in words.
    pub fn describe(&self) -> &'static str {
        match self {
            Kind::Msi { .. } => "Windows installer",
            Kind::Portable { .. } => "Windows zip",
            Kind::MacApp { .. } => "macOS disk image",
            Kind::AppImage { .. } => "AppImage",
            Kind::Package { tool: Package::Deb } => "Debian package",
            Kind::Package { tool: Package::Rpm } => "RPM package",
            Kind::Package { tool: Package::Arch } => "Arch Linux package",
            Kind::Tarball { .. } => "Linux tarball",
            Kind::Flatpak => "Flatpak bundle",
        }
    }

    /// How the update is put in place, for the user (shown before they choose to update).
    pub fn how(&self) -> &'static str {
        match self {
            Kind::Msi { .. } => "The Windows installer runs when sshrr closes.",
            Kind::Portable { .. } => "The new files are unpacked over this folder when sshrr closes.",
            Kind::MacApp { .. } => "sshrr.app is replaced when sshrr closes.",
            Kind::AppImage { .. } => "The AppImage is replaced when sshrr closes.",
            Kind::Package { .. } => "The package is installed when sshrr closes; the system asks for your password.",
            Kind::Tarball { .. } => "The new files are unpacked over this folder when sshrr closes.",
            Kind::Flatpak => "The bundle opens in your software installer when sshrr closes.",
        }
    }

    /// Whether sshrr can be started again once the update is in place.
    pub fn can_restart(&self) -> bool {
        !matches!(self, Kind::Flatpak)
    }
}

/// [`Kind::suffix`] for the processor `arch` (`std::env::consts::ARCH`).
pub fn suffix_for(kind: &Kind, arch: &str) -> Option<String> {
    let win = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => "",
    };
    let linux = matches!(arch, "x86_64" | "aarch64" | "riscv64");
    Some(match kind {
        Kind::Msi { .. } if !win.is_empty() => format!("-windows-{win}.msi"),
        Kind::Portable { .. } if !win.is_empty() => format!("-windows-{win}.zip"),
        Kind::MacApp { .. } => "-macos-universal.dmg".into(),
        Kind::AppImage { .. } if matches!(arch, "x86_64" | "aarch64") => format!("-linux-{arch}.AppImage"),
        Kind::Package { tool: Package::Deb } if linux => format!("-linux-{arch}.deb"),
        Kind::Package { tool: Package::Rpm } if linux => format!("-linux-{arch}.rpm"),
        Kind::Package { tool: Package::Arch } if linux => format!("-linux-{arch}.pkg.tar.zst"),
        Kind::Tarball { .. } if linux => format!("-linux-{arch}.tar.gz"),
        Kind::Flatpak if matches!(arch, "x86_64" | "aarch64") => format!("-linux-{arch}.flatpak"),
        _ => return None,
    })
}

/// The operating system detection is done for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum System {
    Windows,
    Mac,
    Linux,
    Other,
}

/// What detection asks of the system, so tests can answer for it.
pub(crate) struct Probe<'a> {
    pub os: System,
    /// An environment variable, if set.
    pub env: &'a dyn Fn(&str) -> Option<PathBuf>,
    /// Whether a file is there.
    pub file: &'a dyn Fn(&Path) -> bool,
    /// A folder's own path, links and `..` resolved.
    pub canonical: &'a dyn Fn(&Path) -> Option<PathBuf>,
    /// Whether this user may make files in a folder.
    pub writable: &'a dyn Fn(&Path) -> bool,
    /// Whether a package tool has sshrr installed.
    pub package: &'a dyn Fn(Package) -> bool,
    /// The folder the Windows installer recorded.
    pub msi_dir: &'a dyn Fn() -> Option<PathBuf>,
}

fn cant_write(d: &Path) -> String {
    format!("sshrr is in {}, which this user can't change, so it can't update itself.", d.display())
}

const FROM_SOURCE: &str = "This copy wasn't installed from a release package (built from source, or copied by hand?), so it can't update itself.";

/// How the running copy was installed; the reason it can't update itself when it can't.
pub fn detect() -> Result<Kind, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Can't tell where sshrr is running from ({e})."))?;
    let exe = plain(exe.canonicalize().unwrap_or(exe));
    let os = if cfg!(windows) {
        System::Windows
    } else if cfg!(target_os = "macos") {
        System::Mac
    } else if cfg!(target_os = "linux") {
        System::Linux
    } else {
        System::Other
    };
    let probe = Probe {
        os,
        env: &|k| std::env::var_os(k).map(PathBuf::from),
        file: &|p| p.is_file(),
        canonical: &|p| p.canonicalize().ok(),
        writable: &writable,
        package: &installed_package,
        msi_dir: &msi_install_dir,
    };
    detect_at(&exe, &probe)
}

/// [`detect`] for the program at `exe`.
pub(crate) fn detect_at(exe: &Path, p: &Probe) -> Result<Kind, String> {
    let dir = exe.parent().ok_or(FROM_SOURCE)?;
    match p.os {
        System::Windows => {
            if (p.file)(&dir.join(PORTABLE_MARKER)) {
                return if (p.writable)(dir) { Ok(Kind::Portable { dir: dir.to_path_buf() }) } else { Err(cant_write(dir)) };
            }
            let same = |a: &Path, b: &Path| {
                let norm = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
                norm(a) == norm(b)
            };
            match (p.msi_dir)() {
                Some(installed) if same(dir, &installed) => Ok(Kind::Msi { exe: exe.to_path_buf() }),
                _ => Err(FROM_SOURCE.into()),
            }
        }
        System::Mac => {
            let bundle = exe.ancestors().find(|a| a.extension().is_some_and(|e| e == "app")).ok_or(FROM_SOURCE)?;
            // Opened straight from Downloads, macOS runs a read-only copy elsewhere.
            if bundle.to_string_lossy().contains("/AppTranslocation/") {
                return Err("macOS runs this copy from a read-only place; move sshrr to Applications and it updates itself.".into());
            }
            let parent = bundle.parent().ok_or(FROM_SOURCE)?;
            if (p.writable)(parent) { Ok(Kind::MacApp { bundle: bundle.to_path_buf() }) } else { Err(cant_write(parent)) }
        }
        System::Linux => linux_kind(exe, dir, p),
        System::Other => Err("sshrr can't update itself on this system; install the new release the way you installed this one.".into()),
    }
}

fn linux_kind(exe: &Path, dir: &Path, p: &Probe) -> Result<Kind, String> {
    if (p.env)("FLATPAK_ID").is_some_and(|id| id.as_os_str() == APP_ID) || (p.file)(Path::new("/.flatpak-info")) {
        return Ok(Kind::Flatpak);
    }
    if exe.starts_with("/nix/store") {
        return Err("This copy was installed with Nix; update it with Nix.".into());
    }
    // An AppImage passes `APPIMAGE` on to programs it starts, so only a copy running from inside
    // its own mounted image (`APPDIR`) counts: never replace another program's AppImage.
    if let Some(image) = (p.env)("APPIMAGE").filter(|i| (p.file)(i)) {
        let appdir = (p.env)("APPDIR").filter(|d| d.has_root()).and_then(|d| (p.canonical)(&d));
        if appdir.as_deref().is_some_and(|d| d.parent().is_some() && exe.starts_with(d)) {
            let folder = image.parent().ok_or(FROM_SOURCE)?;
            return if (p.writable)(folder) { Ok(Kind::AppImage { image }) } else { Err(cant_write(folder)) };
        }
    }
    // The packages put both programs in /usr/bin.
    if exe == Path::new("/usr/bin/sshrr") || exe == Path::new("/usr/bin/sshrr-cli") {
        return [Package::Deb, Package::Rpm, Package::Arch]
            .into_iter()
            .find(|k| (p.package)(*k))
            .map(|tool| Kind::Package { tool })
            .ok_or_else(|| "sshrr was put in /usr/bin by something other than its packages; update it the same way.".into());
    }
    // The tarball's tree: bin/sshrr beside share/applications/sshrr.desktop.
    let root = dir.parent().filter(|_| dir.file_name().is_some_and(|n| n == "bin")).ok_or(FROM_SOURCE)?;
    let system = [Path::new("/usr"), Path::new("/usr/local"), Path::new("/")].contains(&root);
    if system || !(p.file)(&root.join("share/applications/sshrr.desktop")) {
        return Err(FROM_SOURCE.into());
    }
    if (p.writable)(root) { Ok(Kind::Tarball { root: root.to_path_buf() }) } else { Err(cant_write(root)) }
}

/// A path without Windows' `\\?\` prefix, which `canonicalize` adds and many programs don't take.
fn plain(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    match s.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => p,
    }
}

/// Whether a file can be made in `dir` (made new and removed again).
pub(crate) fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".sshrr-update-probe-{}", std::process::id()));
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Whether a package tool has sshrr installed (`dpkg-query`, `rpm -q`, `pacman -Q`).
fn installed_package(kind: Package) -> bool {
    let out = match kind {
        Package::Deb => std::process::Command::new("dpkg-query").args(["-W", "-f", "${db:Status-Status}", "sshrr"]).output(),
        Package::Rpm => std::process::Command::new("rpm").args(["-q", "sshrr"]).output(),
        Package::Arch => std::process::Command::new("pacman").args(["-Q", "sshrr"]).output(),
    };
    out.is_ok_and(|o| o.status.success() && (kind != Package::Deb || String::from_utf8_lossy(&o.stdout).trim() == "installed"))
}

/// The folder the Windows installer put sshrr in (`HKCU\Software\sshrr`, `InstallDir`).
#[cfg(windows)]
fn msi_install_dir() -> Option<PathBuf> {
    let key = windows_registry::CURRENT_USER.open(r"Software\sshrr").ok()?;
    key.get_string("InstallDir").ok().filter(|s| !s.is_empty()).map(PathBuf::from)
}

#[cfg(not(windows))]
fn msi_install_dir() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sys {
        os: System,
        env: Vec<(&'static str, &'static str)>,
        files: Vec<PathBuf>,
        writable: bool,
        package: Option<Package>,
        msi: Option<&'static str>,
    }

    impl Sys {
        fn new(os: System) -> Sys {
            Sys { os, env: vec![], files: vec![], writable: true, package: None, msi: None }
        }

        fn kind(&self, exe: &str) -> Result<Kind, String> {
            self.kind_at(Path::new(exe))
        }

        fn kind_at(&self, exe: &Path) -> Result<Kind, String> {
            let env = |k: &str| self.env.iter().find(|(n, _)| *n == k).map(|(_, v)| PathBuf::from(v));
            let file = |f: &Path| self.files.iter().any(|x| x == f);
            let writable = |_: &Path| self.writable;
            let package = |k: Package| self.package == Some(k);
            let canonical = |p: &Path| Some(p.to_path_buf());
            let msi = || self.msi.map(PathBuf::from);
            let probe = Probe { os: self.os, env: &env, file: &file, canonical: &canonical, writable: &writable, package: &package, msi_dir: &msi };
            detect_at(exe, &probe)
        }
    }

    #[test]
    fn windows_msi_and_zip_are_told_apart() {
        // Folders are joined rather than written with `\`, so the test runs on any system.
        let mut sys = Sys::new(System::Windows);
        let installed = r"C:\Users\zoe\AppData\Local\Programs\sshrr";
        sys.msi = Some(r"C:\Users\zoe\AppData\Local\Programs\sshrr\");
        let exe = Path::new(installed).join("sshrr.exe");
        assert!(matches!(sys.kind_at(&exe), Ok(Kind::Msi { .. })));
        let upper = Path::new(&installed.to_uppercase()).join("SSHRR.EXE");
        assert!(matches!(sys.kind_at(&upper), Ok(Kind::Msi { .. })), "paths compare without case");
        let dev = Path::new(r"C:\src\sshrr\target\release").join("sshrr.exe");
        assert!(sys.kind_at(&dev).is_err(), "a developer's build");
        let portable = Path::new(r"D:\Tools\sshrr");
        sys.files = vec![portable.join(PORTABLE_MARKER)];
        assert_eq!(sys.kind_at(&portable.join("sshrr.exe")), Ok(Kind::Portable { dir: portable.to_path_buf() }));
        sys.writable = false;
        assert!(sys.kind_at(&portable.join("sshrr.exe")).is_err(), "a folder this user can't write");
    }

    #[test]
    fn the_macos_app_is_replaced_only_where_it_can_be() {
        let mut sys = Sys::new(System::Mac);
        assert_eq!(sys.kind("/Applications/sshrr.app/Contents/MacOS/sshrr"), Ok(Kind::MacApp { bundle: "/Applications/sshrr.app".into() }));
        assert!(sys.kind("/private/var/folders/x/AppTranslocation/y/d/sshrr.app/Contents/MacOS/sshrr").is_err());
        assert!(sys.kind("/Users/zoe/src/sshrr/target/release/sshrr").is_err());
        sys.writable = false;
        assert!(sys.kind("/Applications/sshrr.app/Contents/MacOS/sshrr").is_err());
    }

    /// Each way sshrr ships on Linux is told apart; one this user can't update, or that isn't
    /// sshrr's own, isn't taken.
    #[test]
    fn the_install_kind_on_linux() {
        let mut sys = Sys::new(System::Linux);
        sys.env = vec![("FLATPAK_ID", APP_ID)];
        assert_eq!(sys.kind("/app/bin/sshrr"), Ok(Kind::Flatpak));
        sys.env = vec![("APPIMAGE", "/home/zoe/sshrr.AppImage"), ("APPDIR", "/tmp/.mount_s")];
        sys.files = vec!["/home/zoe/sshrr.AppImage".into()];
        assert_eq!(sys.kind("/tmp/.mount_s/usr/bin/sshrr"), Ok(Kind::AppImage { image: "/home/zoe/sshrr.AppImage".into() }));
        // Another program's AppImage, passed on to an sshrr it started, is never replaced.
        sys.env = vec![("APPIMAGE", "/home/zoe/sshrr.AppImage"), ("APPDIR", "/tmp/.mount_other")];
        assert!(sys.kind("/tmp/.mount_s/usr/bin/sshrr").is_err());
        sys.env = vec![];
        sys.files = vec![];
        for tool in [Package::Deb, Package::Rpm, Package::Arch] {
            sys.package = Some(tool);
            assert_eq!(sys.kind("/usr/bin/sshrr"), Ok(Kind::Package { tool }));
            assert_eq!(sys.kind("/usr/bin/sshrr-cli"), Ok(Kind::Package { tool }), "the command-line client updates the same package");
        }
        sys.package = None;
        assert!(sys.kind("/usr/bin/sshrr").is_err(), "put there some other way");
        assert!(sys.kind("/nix/store/abc-sshrr/bin/sshrr").is_err());
        sys.files = vec!["/home/zoe/apps/sshrr-0.1.0-linux-x86_64/share/applications/sshrr.desktop".into()];
        assert_eq!(
            sys.kind("/home/zoe/apps/sshrr-0.1.0-linux-x86_64/bin/sshrr"),
            Ok(Kind::Tarball { root: "/home/zoe/apps/sshrr-0.1.0-linux-x86_64".into() })
        );
        assert!(sys.kind("/home/zoe/src/sshrr/target/release/sshrr").is_err());
        sys.writable = false;
        assert!(sys.kind("/home/zoe/apps/sshrr-0.1.0-linux-x86_64/bin/sshrr").is_err());
        sys.files = vec!["/usr/local/share/applications/sshrr.desktop".into()];
        sys.writable = true;
        assert!(sys.kind("/usr/local/bin/sshrr").is_err(), "a system tree (FreeBSD's package) isn't unpacked over");
    }

    /// Each kind updates from the file the release workflow names for it.
    #[test]
    fn each_kind_picks_its_release_file() {
        let msi = Kind::Msi { exe: PathBuf::new() };
        assert_eq!(suffix_for(&msi, "x86_64").as_deref(), Some("-windows-x64.msi"));
        assert_eq!(suffix_for(&msi, "aarch64").as_deref(), Some("-windows-arm64.msi"));
        assert_eq!(suffix_for(&Kind::Portable { dir: PathBuf::new() }, "x86_64").as_deref(), Some("-windows-x64.zip"));
        assert_eq!(suffix_for(&Kind::Package { tool: Package::Arch }, "riscv64").as_deref(), Some("-linux-riscv64.pkg.tar.zst"));
        assert_eq!(suffix_for(&Kind::AppImage { image: PathBuf::new() }, "riscv64"), None, "no riscv64 AppImage is built");
        assert_eq!(suffix_for(&Kind::Tarball { root: PathBuf::new() }, "x86_64").as_deref(), Some("-linux-x86_64.tar.gz"));
    }
}
