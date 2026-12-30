# Only run in an ephemeral hosted Windows VM. Both installers register the same AppId.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'The upgrade smoke test requires a hosted Actions runner.'
}
$old = Join-Path $env:RUNNER_TEMP 'mqtt-monitor-1.1.1-windows-setup.exe'
$dir = Join-Path $env:RUNNER_TEMP 'Upgrade Test\MQTT Monitor'
$exe = Join-Path $dir 'mqtt_monitor.exe'
Invoke-WebRequest "https://github.com/mijelsma/MQTT-Monitor/releases/download/v1.1.1/mqtt-monitor-1.1.1-windows-setup.exe" -OutFile $old
if ((Get-FileHash $old).Hash -ne '0fa737a27b3c31150423acfceb0517797aa987a5b3bb1edc05026df423269aed') {
    throw 'Unexpected v1.1.1 installer digest'
}
function Install-Monitor([string]$installer) {
    $flags = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=""$dir"""
    $process = Start-Process -FilePath $installer -ArgumentList $flags -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "Installer exited with $($process.ExitCode)" }
    if (-not (Test-Path $exe)) { throw "Missing $exe" }
}
Install-Monitor $old
Install-Monitor (Resolve-Path 'windows\installer\MQTT-Monitor-Setup.exe').Path
if ((Get-FileHash $exe).Hash -ne (Get-FileHash 'target\release\mqtt-monitor-desktop.exe').Hash) {
    throw 'The upgrade did not replace the Flutter executable with the Rust build'
}
