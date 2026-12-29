# Exercise the shipped installer and real installed GPUI executable on Windows.
# This runs only in the disposable Windows CI runner, with synthetic empty homes.
param(
    [Parameter(Mandatory=$true)][string]$Installer,
    [Parameter(Mandatory=$true)][string]$PayloadSha,
    [Parameter(Mandatory=$true)][string]$Version
)
$ErrorActionPreference = 'Stop'
$Installer = (Resolve-Path $Installer).Path
$PayloadSha = (Resolve-Path $PayloadSha).Path
$root = Join-Path $env:RUNNER_TEMP ('raftmates-startup-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $root | Out-Null
$install = Join-Path $root 'install'

function Stop-TestProcess($process) {
    if ($null -eq $process) { return }
    $process.Refresh()
    if ($process.HasExited) { return }
    if ($process.CloseMainWindow() -and $process.WaitForExit(5000)) { return }
    Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
    [void]$process.WaitForExit(5000)
}

function Assert-ExitZero($process, [int]$timeoutMs, [string]$label) {
    if (!$process.WaitForExit($timeoutMs)) { throw "$label timed out" }
    if ($process.ExitCode -ne 0) { throw "$label exited $($process.ExitCode)" }
}

$p = $null
try {
    # NSIS /D must be the final argument, without quotes. The CI runner is disposable.
    $p = Start-Process -FilePath $Installer -ArgumentList @('/S', "/D=$install") -PassThru
    Assert-ExitZero $p 60000 'Silent Raftmates installation'
    $exe = Join-Path $install 'raftmates.exe'
    if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Installer did not create raftmates.exe' }
    $expected = (Get-Content -LiteralPath $PayloadSha -Raw).Trim().ToLowerInvariant()
    if ($expected -notmatch '^[0-9a-f]{64}$') { throw 'Invalid expected payload checksum' }
    $actual = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) { throw 'Installer payload differs from the validated build' }
    python "$PSScriptRoot/verify_windows_pe.py" $exe
    if ($LASTEXITCODE -ne 0) { throw 'Installed executable failed PE validation' }
    if ((Get-Item -LiteralPath $exe).VersionInfo.FileVersion -notin @($Version, "$Version.0")) {
        throw 'Installed executable has the wrong file version'
    }
    $env:RAFTMATES_HOME = Join-Path $root 'version-home'
    $versionOut = Join-Path $root 'version.out'
    $versionErr = Join-Path $root 'version.err'
    $p = Start-Process -FilePath $exe -ArgumentList '--version' -RedirectStandardOutput $versionOut -RedirectStandardError $versionErr -PassThru
    Assert-ExitZero $p 15000 'Installed raftmates --version'
    if ((Get-Content -LiteralPath $versionOut -Raw).Trim() -ne "Raftmates $Version") {
        throw 'Installed raftmates --version has wrong output'
    }
    $imageBytes = [IO.File]::ReadAllBytes($exe)
    $peOffset = [BitConverter]::ToInt32($imageBytes, 0x3c)
    $preferred = [BitConverter]::ToUInt64($imageBytes, $peOffset + 48)
    Write-Host "Installed $Version, payload SHA256 $actual, preferred image base $preferred"
    $relocatedLaunch = $false

    $env:RAFTMATES_TRACE = '1'
    for ($i = 1; $i -le 3; $i++) {
        # Each launch runs the ordinary executable, not an alternate headless entry point.
        $env:RAFTMATES_HOME = Join-Path $root "home-$i"
        $out = Join-Path $root "start-$i.out"
        $err = Join-Path $root "start-$i.err"
        $p = Start-Process -FilePath $exe -RedirectStandardOutput $out -RedirectStandardError $err -PassThru
        $deadline = (Get-Date).AddSeconds(90)
        $ready = $false
        do {
            $p.Refresh()
            if ($p.HasExited) { throw "GUI launch $i exited before the first frame: $($p.ExitCode)" }
            $trace = Get-Content -LiteralPath $err -Raw -ErrorAction SilentlyContinue
            if ($trace -match 'first picture' -and $p.MainWindowHandle -ne [IntPtr]::Zero) {
                $ready = $true
                break
            }
            Start-Sleep -Milliseconds 250
        } while ((Get-Date) -lt $deadline)
        if (!$ready) { throw "GUI launch $i did not reach first frame with a native window" }
        Start-Sleep -Seconds 3
        $p.Refresh()
        if ($p.HasExited -or $p.MainWindowHandle -eq [IntPtr]::Zero) { throw "GUI launch $i failed immediately after first frame" }
        $loadedBase = [uint64]$p.MainModule.BaseAddress.ToInt64()
        if ($loadedBase -ne $preferred) { $relocatedLaunch = $true }
        Write-Host "PASS GUI launch ${i}: normal app, native window, first picture, alive after frame, loaded image base $loadedBase"
        # Close only the test-owned process; never touch the user's installation/data.
        Stop-TestProcess $p
        $p = $null
    }
    if (!$relocatedLaunch) { throw 'No GUI launch exercised an ASLR-relocated image' }
} finally {
    Stop-TestProcess $p
    # Keep only harmless CI startup logs for actionable diagnostics.
    Get-ChildItem -LiteralPath $root -File -Filter '*.err' | ForEach-Object {
        Write-Host "--- $($_.Name) ---"
        Get-Content -LiteralPath $_.FullName
    }
}
