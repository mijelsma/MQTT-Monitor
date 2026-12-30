use super::*;
use std::process::Command;

fn run(command: &mut Command) -> Result<()> {
    let output = command.output()?;
    ensure!(
        output.status.success(),
        "{} failed: {}",
        command.get_program().to_string_lossy(),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}
fn bundle() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let app = exe.ancestors().nth(3).context("Not an app bundle")?;
    ensure!(
        exe == app.join("Contents/MacOS/MQTT Monitor")
            && app.extension().is_some_and(|s| s == "app"),
        "Install MQTT Monitor in Applications before updating."
    );
    Ok(app.to_owned())
}
fn verify(app: &Path) -> Result<()> {
    run(Command::new("/usr/bin/codesign").args(["--verify","--strict","--deep",
        "-R=anchor apple generic and identifier \"com.micheljelsma.mqttmonitor\" and certificate leaf[subject.OU] = \"T589Z25JDU\""]).arg(app))?;
    run(Command::new("/usr/sbin/spctl")
        .args(["--assess", "--type", "execute"])
        .arg(app))
}
pub(super) fn prepare(image: &Path, version: &Version) -> Result<Staged> {
    let target = bundle()?;
    let folder=tempfile::Builder::new().prefix(".mqtt-update-").tempdir_in(target.parent().context("Missing application folder")?)
        .context("Cannot write to the application folder. Move MQTT Monitor to a writable Applications folder.")?;
    let file = folder.path().join("MQTT Monitor.app");
    let mount = tempfile::tempdir()?;
    run(Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-readonly",
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(mount.path())
        .arg(image))?;
    let copied = run(Command::new("/usr/bin/ditto")
        .arg(mount.path().join("MQTT Monitor.app"))
        .arg(&file));
    run(Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(mount.path()))?;
    copied?;
    verify(&file)?;
    let info = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(file.join("Contents/Info.plist"))
        .output()?;
    ensure!(
        info.status.success()
            && String::from_utf8(info.stdout)?.trim()
                == format!("{}.{}.{}", version.major, version.minor, version.patch),
        "Wrong application version"
    );
    Ok(Staged { folder, file })
}

// The incoming app lives on the same volume. Swap whole bundles atomically,
// keeping the previous bundle available until Launch Services accepts the new one.
pub(super) fn swap(left: &Path, right: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let left = CString::new(left.as_os_str().as_bytes())?;
    let right = CString::new(right.as_os_str().as_bytes())?;
    // SAFETY: both paths are live, nul-terminated C strings.
    if unsafe { libc::renamex_np(left.as_ptr(), right.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
pub(super) fn install(staged: Staged) -> Result<()> {
    let target = bundle()?;
    verify(&staged.file)?;
    swap(&target, &staged.file)?;
    if let Err(error) = run(Command::new("/usr/bin/open").arg("-n").arg(&target)) {
        if swap(&target, &staged.file).is_err() {
            let backup = staged.folder.keep();
            anyhow::bail!("Previous app retained at {}", backup.display());
        }
        return Err(error);
    }
    Ok(())
}
