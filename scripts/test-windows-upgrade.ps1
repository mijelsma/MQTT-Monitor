# Only run in an ephemeral hosted Windows VM. Both installers register the same AppId.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'The upgrade smoke test requires a hosted Actions runner.'
}
$old = Join-Path $env:RUNNER_TEMP 'mqtt-monitor-1.1.1-windows-setup.exe'
Invoke-WebRequest -UseBasicParsing "https://github.com/mijelsma/MQTT-Monitor/releases/download/v1.1.1/mqtt-monitor-1.1.1-windows-setup.exe" -OutFile $old
if ((Get-FileHash $old).Hash -ne '0fa737a27b3c31150423acfceb0517797aa987a5b3bb1edc05026df423269aed') {
    throw 'Unexpected v1.1.1 installer digest'
}
$setup = (Resolve-Path 'windows\installer\MQTT-Monitor-Setup.exe').Path
$expected = (Get-FileHash 'target\release\mqtt-monitor-desktop.exe').Hash
$release = Get-Content 'dist\github-release\release-windows.json' -Raw | ConvertFrom-Json
$inno = $release.install.inno

function Install-Monitor([string]$installer, [string]$directory) {
    $flags = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=""$directory"""
    $process = Start-Process -FilePath $installer -ArgumentList $flags -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "Installer exited with $($process.ExitCode)" }
    if (-not (Test-Path (Join-Path $directory 'mqtt_monitor.exe'))) { throw 'Missing executable' }
}

function Invoke-FlutterUpdate([string]$directory) {
    # Mirror desktop_updater 2.7.0. Do not quote /DIR here: the shipped helper
    # passes a string array to Windows PowerShell, which joins it with spaces.
    $flags = [System.Collections.Generic.List[string]]::new()
    foreach ($arg in $inno.silentArgs) { $flags.Add($arg) }
    if ($inno.inheritInstallDirectory) { $flags.Add('/DIR=' + $directory) }
    $flags.Add('/LOG=' + (Join-Path $env:TEMP $inno.logFileName))
    $process = Start-Process -FilePath $setup -ArgumentList $flags.ToArray() -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "Flutter update exited with $($process.ExitCode)" }
    # The helper starts this exact path after a successful exit.
    if ((Get-FileHash (Join-Path $directory 'mqtt_monitor.exe')).Hash -ne $expected) {
        throw 'The Flutter helper would relaunch the old executable'
    }
}

$clean = Join-Path $env:RUNNER_TEMP 'Upgrade Test\MQTT Monitor'
Install-Monitor $old $clean
Invoke-FlutterUpdate $clean
if (Test-Path (Join-Path $env:RUNNER_TEMP 'Upgrade\mqtt_monitor.exe')) {
    throw 'The update wrote to a truncated directory'
}

# Reproduce the stale Inno AppId registration left by a previous split path.
$original = Join-Path $env:RUNNER_TEMP 'Retry\MQTT Monitor'
$truncated = Join-Path $env:RUNNER_TEMP 'Retry\MQTT'
Install-Monitor $old $original
Install-Monitor $setup $truncated
Invoke-FlutterUpdate $original
if ((Get-FileHash (Join-Path $truncated 'mqtt_monitor.exe')).Hash -ne $expected) {
    throw 'The update removed or changed a separate installation'
}
