use super::*;
use std::process::Command;

pub(super) fn install(staged: Staged) -> Result<()> {
    let exe = std::env::current_exe()?;
    ensure!(
        exe.file_name()
            .is_some_and(|name| name == "mqtt_monitor.exe"),
        "This installation is not managed by the MQTT Monitor installer."
    );
    let dir = exe.parent().context("Missing application folder")?;
    // Recheck the staged file and deny writes until CreateProcess has opened it.
    use std::os::windows::fs::OpenOptionsExt;
    let input = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&staged.file)?;
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut buffer = vec![0; 64 * 1024];
    let mut reader = &input;
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    ensure!(
        hex::encode(hash.finish()) == staged.hash,
        "Installer changed after verification"
    );
    Command::new(&staged.file)
        .args([
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/MQTTRESTART=1",
        ])
        .arg(format!("/DIR={}", dir.display()))
        .spawn()?;
    // Inno continues after this process releases the executable.
    let _ = staged.folder.keep();
    Ok(())
}
