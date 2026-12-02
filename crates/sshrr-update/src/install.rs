//! Putting a downloaded release in place: a small detached script waits for sshrr to exit, then
//! installs the file the way this copy was installed, and (when asked) starts sshrr again. What
//! it does is written to `install.log` beside the download.
//!
//! Nothing is replaced while sshrr still runs (files copied over a running program would leave
//! some new and some old): the script gives up after two minutes and the update waits for the
//! next time sshrr closes. Each step works on a copy first, so a damaged file changes nothing.

use std::path::{Path, PathBuf};

use crate::{Kind, Package};

/// How long the script waits for sshrr to exit, in seconds.
const WAIT_SECS: u32 = 120;

/// Start the script that installs `file` for `kind` once process `pid` has ended; `restart`
/// starts sshrr again afterwards. Its output goes to `log`.
pub fn helper(kind: &Kind, file: &Path, pid: u32, restart: bool, log: &Path) -> Result<(), String> {
    match kind {
        Kind::Msi { exe } => windows_helper(pid, &msi_step(file), restart.then_some(exe.as_path()), log),
        Kind::Portable { dir } => windows_helper(pid, &portable_step(file, dir), restart.then(|| dir.join("sshrr.exe")).as_deref(), log),
        Kind::MacApp { bundle } => unix_helper(pid, &mac_step(file, bundle), restart.then(|| format!("open {}", sh_quote(bundle))).as_deref(), log),
        Kind::AppImage { image } => {
            // A running AppImage keeps its mounted (now unlinked) file: it can be replaced at once.
            replace_file(file, image)?;
            let _ = std::fs::remove_file(file);
            if restart { unix_helper(pid, "", Some(&sh_quote(image)), log) } else { Ok(()) }
        }
        Kind::Package { tool } => unix_helper(pid, &package_step(*tool, file), restart.then_some("/usr/bin/sshrr"), log),
        Kind::Tarball { root } => {
            let exe = root.join("bin").join("sshrr");
            unix_helper(pid, &tarball_step(file, root), restart.then(|| sh_quote(&exe)).as_deref(), log)
        }
        // Flatpak ends the sandbox, helpers and all, once sshrr exits: so the bundle goes to the
        // software installer now (through the desktop portal), which installs it over this copy.
        Kind::Flatpak => {
            let opened = std::process::Command::new("xdg-open").arg(file).status().map_err(|e| format!("Couldn't open the update ({e})."))?;
            if opened.success() { Ok(()) } else { Err(format!("The software installer didn't take the update ({opened}).")) }
        }
    }
}

/// The shell step installing a package with the system's tool after it asks for a password
/// (`pkexec`). Without `pkexec` the package opens in the software installer instead.
pub fn package_step(tool: Package, file: &Path) -> String {
    let f = sh_quote(file);
    let set = match tool {
        Package::Deb => "set -- apt-get -o DPkg::Lock::Timeout=60 install -y --allow-downgrades",
        Package::Rpm => {
            "if command -v dnf >/dev/null 2>&1; then set -- dnf install -y; elif command -v zypper >/dev/null 2>&1; \
             then set -- zypper --non-interactive install --allow-unsigned-rpm; else set -- rpm -U --replacepkgs; fi"
        }
        Package::Arch => "set -- pacman -U --noconfirm",
    };
    format!("{set}; if command -v pkexec >/dev/null 2>&1; then pkexec \"$@\" {f} && rm -f {f}; else xdg-open {f}; fi")
}

/// The shell step unpacking the tarball over `root`: into a folder beside it first, then its one
/// top folder's contents copied over.
pub fn tarball_step(file: &Path, root: &Path) -> String {
    let (f, r) = (sh_quote(file), sh_quote(root));
    let t = sh_quote(root.join(".sshrr-update"));
    format!(
        "rm -rf {t} && mkdir -p {t} && tar -xzf {f} -C {t} && top=$(find {t} -mindepth 1 -maxdepth 1 -type d | head -n 1) && \
         [ -x \"$top/bin/sshrr\" ] && cp -R \"$top\"/. {r}/ && rm -f {f}; rm -rf {t}"
    )
}

/// The shell step copying `sshrr.app` out of the disk image in place of `bundle`. Only a whole
/// copy takes its place, and if it can't be moved in, the old one goes back.
pub fn mac_step(dmg: &Path, bundle: &Path) -> String {
    let (b, d) = (sh_quote(bundle), sh_quote(dmg));
    format!(
        "rm -rf {b}.new; put=0; m=$(mktemp -d) && hdiutil attach -nobrowse -readonly -mountpoint \"$m\" {d} >/dev/null && \
         {{ ditto \"$m/sshrr.app\" {b}.new; ok=$?; hdiutil detach \"$m\" >/dev/null 2>&1; \
         [ $ok -eq 0 ] && rm -rf {b}.old && mv {b} {b}.old && {{ mv {b}.new {b} && put=1 || mv {b}.old {b}; }}; }}; \
         rm -rf {b}.new {b}.old; [ $put -eq 1 ] && rm -f {d}"
    )
}

/// The PowerShell step installing the MSI. It's a per-user install, so no administrator is
/// asked for; `/passive` shows its progress without questions.
pub fn msi_step(file: &Path) -> String {
    format!(
        "$p = Start-Process -FilePath (Join-Path $env:SystemRoot 'System32\\msiexec.exe') -ArgumentList '/i',{},'/passive','/norestart' -Wait -PassThru; \
         Write-Output \"msiexec exit code $($p.ExitCode)\"; if ($p.ExitCode -eq 0) {{ Remove-Item -LiteralPath {} -ErrorAction SilentlyContinue }}",
        ps_quote(&format!("\"{}\"", file.display())),
        ps_quote(&file.display().to_string()),
    )
}

/// The PowerShell step unzipping the portable zip over `dir` (its one top folder's contents). The
/// zip is removed only once copied in.
pub fn portable_step(zip: &Path, dir: &Path) -> String {
    let tmp = dir.join(".sshrr-update");
    format!(
        "$t = {t}; $ok = $false; Remove-Item -LiteralPath $t -Recurse -Force -ErrorAction SilentlyContinue; \
         try {{ Expand-Archive -LiteralPath {z} -DestinationPath $t -Force -ErrorAction Stop; \
         $top = Get-ChildItem -LiteralPath $t -Directory | Select-Object -First 1; \
         if ($top -and (Test-Path -LiteralPath (Join-Path $top.FullName 'sshrr.exe'))) {{ \
         Copy-Item -Path (Join-Path $top.FullName '*') -Destination {d} -Recurse -Force -ErrorAction Stop; $ok = $true }} }} \
         catch {{ Write-Output $_ }}; \
         Remove-Item -LiteralPath $t -Recurse -Force -ErrorAction SilentlyContinue; \
         if ($ok) {{ Remove-Item -LiteralPath {z} -ErrorAction SilentlyContinue }}",
        t = ps_quote(&tmp.display().to_string()),
        z = ps_quote(&zip.display().to_string()),
        d = ps_quote(&dir.display().to_string()),
    )
}

/// A PowerShell single-quoted string. PowerShell also ends one at a typographic quote, so those
/// are doubled as `'` is.
pub fn ps_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// A POSIX shell single-quoted word.
pub fn sh_quote(p: impl AsRef<std::ffi::OsStr>) -> String {
    format!("'{}'", p.as_ref().to_string_lossy().replace('\'', "'\\''"))
}

/// The helper's PowerShell script: wait up to `wait` seconds for `pid`, then run `step` and start
/// `restart`, with a transcript in `log`.
pub fn windows_script(pid: u32, step: &str, restart: Option<&Path>, log: &Path, wait: u32) -> String {
    let start = restart.map(|exe| format!("; Start-Process -FilePath {}", ps_quote(&exe.display().to_string()))).unwrap_or_default();
    format!(
        "Start-Transcript -LiteralPath {} -Force | Out-Null; Wait-Process -Id {pid} -Timeout {wait} -ErrorAction SilentlyContinue; \
         if (Get-Process -Id {pid} -ErrorAction SilentlyContinue) {{ Write-Output 'sshrr is still running: the update waits for next time' }} \
         else {{ {step}{start} }}; Stop-Transcript | Out-Null",
        ps_quote(&log.display().to_string())
    )
}

/// The helper's shell script: wait up to `wait` seconds for `pid`, then run `step` and `then`.
pub fn unix_script(pid: u32, step: &str, then: Option<&str>, log: &Path, wait: u32) -> String {
    let ticks = u64::from(wait) * 10;
    let mut script = format!(
        "exec >{} 2>&1; i=0; while kill -0 {pid} 2>/dev/null && [ $i -lt {ticks} ]; do sleep 0.1; i=$((i+1)); done; \
         if kill -0 {pid} 2>/dev/null; then echo 'sshrr is still running: the update waits for next time'; exit 0; fi; ",
        sh_quote(log)
    );
    if !step.is_empty() {
        script.push_str(step);
        script.push_str("; ");
    }
    if let Some(t) = then {
        script.push_str("exec ");
        script.push_str(t);
    }
    script
}

fn windows_helper(pid: u32, step: &str, restart: Option<&Path>, log: &Path) -> Result<(), String> {
    let script = windows_script(pid, step, restart, log, WAIT_SECS);
    // By its full path: by name it would be looked for in sshrr's own folder first.
    let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut cmd = std::process::Command::new(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: a console of its own, never shown.
        cmd.creation_flags(0x0800_0000);
    }
    spawn(cmd)
}

fn unix_helper(pid: u32, step: &str, then: Option<&str>, log: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", &unix_script(pid, step, then, log, WAIT_SECS)]);
    spawn(cmd)
}

fn spawn(mut cmd: std::process::Command) -> Result<(), String> {
    // The new version reports itself as it is: the trying-out settings were for this run.
    cmd.env_remove(crate::PRETEND_VERSION_ENV).env_remove(crate::feed::FEED_ENV);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    cmd.spawn().map(|_| ()).map_err(|e| format!("Couldn't start the installer ({e})."))
}

/// Put `new` in place of `path`: copied into a file made new beside it, made runnable, renamed
/// over it (never written through a file or link already there).
pub fn replace_file(new: &Path, path: &Path) -> Result<(), String> {
    let dir = path.parent().ok_or("The AppImage isn't in a folder.")?;
    let name: String = path.file_name().map(|n| n.to_string_lossy().chars().take(64).collect()).unwrap_or_default();
    let staged = dir.join(format!(".{name}.{}.new", std::process::id()));
    let _ = std::fs::remove_file(&staged);
    let fail = |e: std::io::Error| format!("Couldn't write beside {} ({e}).", path.display());
    let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(&staged).map_err(fail)?;
    let written = std::fs::File::open(new).and_then(|mut from| std::io::copy(&mut from, &mut out)).and_then(|_| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            out.set_permissions(std::fs::Permissions::from_mode(0o755))?;
        }
        out.sync_all()
    });
    drop(out);
    let put = written.map_err(fail).and_then(|()| std::fs::rename(&staged, path).map_err(|e| format!("Couldn't replace {} ({e}).", path.display())));
    if put.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    put
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_survives_odd_folder_names() {
        assert_eq!(sh_quote("/home/zoe/it's here"), r"'/home/zoe/it'\''s here'");
        assert_eq!(ps_quote("C:\\Users\\Zoë’s\\a'b"), "'C:\\Users\\Zoë’’s\\a''b'");
    }

    #[test]
    fn nothing_is_installed_while_sshrr_still_runs() {
        let s = unix_script(42, "STEP", Some("'/x/sshrr'"), Path::new("/tmp/log"), 5);
        let wait = s.find("kill -0 42").unwrap();
        assert!(s.find("STEP").unwrap() > wait && s.find("exec '/x/sshrr'").unwrap() > s.find("STEP").unwrap());
        assert!(s.contains("exit 0; fi"), "still running: gives up before the step");
        let w = windows_script(42, "STEP", None, Path::new("C:\\log"), 5);
        assert!(w.find("Wait-Process -Id 42").unwrap() < w.find("STEP").unwrap());
        assert!(!w.contains("Start-Process -FilePath 'C"), "no restart asked for");
    }
}
