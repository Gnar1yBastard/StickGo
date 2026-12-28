# Tries the in-app update for real, on a disposable Windows machine (GitHub Actions) only:
# it changes the installed StickGo and its data folder. Run by .github/workflows/windows.yml
# after scripts\build-windows.ps1 and a silent install.
#
# A debug build of this version stands in for the installed program, because only debug builds
# take the address and the key of a test server. It meets a broken installer first (the old
# version must come back), then a real one of the next version. The key is thrown away.
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
if (-not $env:GITHUB_ACTIONS) { throw "only for GitHub Actions: this replaces the installed StickGo" }
Set-Location (Split-Path $PSScriptRoot -Parent)
$root = (Get-Location).Path
$dir = "$env:LOCALAPPDATA\Programs\StickGo"
$exe = "$dir\stickgo.exe"
$data = "$env:LOCALAPPDATA\StickGo"
$work = "$env:RUNNER_TEMP\update test"
$web = "$work\web"
$base = "http://127.0.0.1:8765/"
New-Item -ItemType Directory -Force $web, "$work\out" | Out-Null

function Run { param($what, [scriptblock]$block) & $block; if ($LASTEXITCODE -ne 0) { throw "$what failed: $LASTEXITCODE" } }
function Shown { (Get-Item $exe).VersionInfo.FileVersion }
function Apps { @(Get-Process stickgo -ErrorAction SilentlyContinue | Where-Object Path -eq $exe) }
function Helpers { @(Get-Process stickgo-helper -ErrorAction SilentlyContinue) }
function Stop-All { Apps | Stop-Process -Force; Helpers | Stop-Process -Force; Start-Sleep -Seconds 2 }
function Show-Log { if (Test-Path "$data\update.log") { Get-Content "$data\update.log" -Encoding utf8 | ForEach-Object { "  log: $_" } | Out-Host } }
function Wait-For($what, $seconds, [scriptblock]$ready) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        # Whatever shows a window meanwhile, apart from the app and the installer, is a flash.
        Get-Process curl, stickgo-helper, cmd, powershell -ErrorAction SilentlyContinue |
            Where-Object MainWindowHandle -ne 0 | ForEach-Object { $script:flashes += "$($_.Name): $($_.MainWindowTitle)" }
        # a file can be locked or missing for a moment while it is replaced
        $now = try { & $ready } catch { $false }
        if ($now) { Write-Host "ok: $what"; return }
        Start-Sleep -Milliseconds 300
    }
    Show-Log
    Get-Process | Where-Object Name -match "stickgo|setup" | Format-Table Id, Name, MainWindowTitle, Path | Out-Host
    throw "timed out: $what"
}
$flashes = @()

$text = Get-Content Cargo.toml -Raw
$old = [regex]::Match($text, '(?m)^\[workspace\.package\]\r?\nversion = "([^"]+)"').Groups[1].Value
if (-not $old) { throw "no version in Cargo.toml" }
$part = $old.Split("."); $new = "$($part[0]).$($part[1]).$([int]$part[2] + 1)"
Write-Host "==> update from $old to $new"

Write-Host "==> debug build of $old"
Run "debug build" { cargo build --locked -p sticker-app }

Write-Host "==> installer of $new"
try {
    [IO.File]::WriteAllText("$root\Cargo.toml", $text.Replace("version = `"$old`"", "version = `"$new`""))
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
    # the same flags as in build-windows.ps1, so the libraries are not built again
    $env:CARGO_ENCODED_RUSTFLAGS = @("-Ctarget-feature=+crt-static", "--remap-path-prefix=$root=stickgo",
        "--remap-path-prefix=$cargoHome=cargo", "-Clink-arg=/PDBALTPATH:%_PDB%") -join [char]0x1f
    Run "release build" { cargo build --release -p sticker-app }
} finally {
    Remove-Item Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
    git checkout -q -- Cargo.toml Cargo.lock
}
Copy-Item -Recurse dist-win\StickGo "$work\app"
Copy-Item target\release\stickgo.exe "$work\app\stickgo.exe" -Force
$iscc = foreach ($base2 in ${env:ProgramFiles(x86)}, $env:ProgramFiles, "$env:LOCALAPPDATA\Programs") {
    Get-ChildItem "$base2\Inno Setup *\ISCC.exe" -ErrorAction SilentlyContinue
}
$iscc = @($iscc)[0].FullName
Run "Inno Setup" { & $iscc /Qp "/DAppVersion=$new" "/DAppDir=$work\app" "/DRoot=$root" "/DOutDir=$work\out" "/DPack=lzma2/fast" scripts\stickgo.iss }

$openssl = @("$env:ProgramFiles\Git\usr\bin\openssl.exe", "$env:ProgramFiles\OpenSSL\bin\openssl.exe",
    (Get-Command openssl -ErrorAction SilentlyContinue).Source) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
Run "openssl version" { & $openssl version }
Run "key" { & $openssl genpkey -algorithm ed25519 -out "$work\key.pem" }
Run "public key" { & $openssl pkey -in "$work\key.pem" -pubout -outform DER -out "$work\public.der" }
$public = [Convert]::ToHexString([byte[]]([IO.File]::ReadAllBytes("$work\public.der")[-32..-1])).ToLower()

function Publish($file) {
    $name = "StickGo-$new-setup.exe"
    Copy-Item $file "$web\$name" -Force
    $entry = @{ url = "$base$name"; sha256 = (Get-FileHash "$web\$name" -Algorithm SHA256).Hash.ToLower(); size = (Get-Item "$web\$name").Length }
    $json = @{ app = "StickGo"; version = $new; notes = "Проверка"; platforms = @{ "windows-x64" = $entry } } | ConvertTo-Json -Depth 5
    [IO.File]::WriteAllText("$web\update.json", $json)
    Run "signature" { & $openssl pkeyutl -sign -rawin -inkey "$work\key.pem" -in "$web\update.json" -out "$work\sig" }
    [IO.File]::WriteAllText("$web\update.json.sig", [Convert]::ToHexString([IO.File]::ReadAllBytes("$work\sig")).ToLower())
}

$server = Start-Process python -ArgumentList "-m", "http.server", "8765", "--bind", "127.0.0.1", "--directory", "`"$web`"" -PassThru -WindowStyle Hidden
try {
    $env:STICKGO_UPDATE_URL = $base
    $env:STICKGO_UPDATE_KEY = $public
    $env:STICKGO_UPDATE_AUTO = "1"
    Stop-All
    Copy-Item target\debug\stickgo.exe $exe -Force
    if ((Shown) -notlike "$old*") { throw "the stand-in is $(Shown), not $old" }

    Write-Host "==> an installer that fails: the old version comes back"
    if (Test-Path $data) { Remove-Item -Recurse -Force $data }
    Publish "$env:SystemRoot\System32\where.exe"
    $first = Start-Process $exe -PassThru
    Wait-For "the helper reports the failure" 90 { (Test-Path "$data\update.log") -and (Select-String -Path "$data\update.log" -Pattern "установщик закончил" -Encoding utf8 -Quiet) }
    Wait-For "the old version runs again" 30 { @(Apps | Where-Object Id -ne $first.Id).Count -gt 0 }
    Show-Log
    if ((Shown) -notlike "$old*") { throw "version after the failure: $(Shown)" }
    Stop-All

    Write-Host "==> a good installer: the new version takes over"
    if (Test-Path $data) { Remove-Item -Recurse -Force $data }
    Publish "$work\out\StickGo-$new-setup.exe"
    $first = Start-Process $exe -PassThru
    Wait-For "version $new is installed" 240 { (Test-Path $exe) -and (Shown) -like "$new*" }
    Wait-For "the new version shows its window" 60 { @(Apps | Where-Object { $_.Id -ne $first.Id -and $_.MainWindowTitle -eq "StickGo" }).Count -eq 1 }
    Wait-For "the helper is gone" 30 { (Helpers).Count -eq 0 }
    Show-Log
    if ((Apps).Count -ne 1) { throw "running copies: $((Apps).Count)" }
    $line = (Get-CimInstance Win32_Process -Filter "ProcessId = $((Apps)[0].Id)").CommandLine
    if ($line -notlike "*--updated*") { throw "started without --updated: $line" }
    $entry = Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$($env:APP_GUID)_is1"
    if ($entry.DisplayVersion -ne $new) { throw "Windows lists version $($entry.DisplayVersion)" }
    foreach ($name in "ffmpeg.exe", "ffprobe.exe", "LICENSE", "unins000.exe") { if (-not (Test-Path "$dir\$name")) { throw "missing after the update: $name" } }

    # The helper may still have been closing when the new version cleaned up: the next start does it.
    (Apps)[0].CloseMainWindow() | Out-Null
    Wait-For "it closes" 20 { (Apps).Count -eq 0 }
    Start-Process $exe
    Wait-For "the download is cleaned up" 30 { (Apps).Count -eq 1 -and -not (Test-Path "$data\download") }
    if ($flashes) { throw "windows flashed: $(($flashes | Select-Object -Unique) -join '; ')" }
    Write-Host "ok: no console window was seen"
} finally {
    Stop-All
    Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
    if (Test-Path "$data\setup.log") { Copy-Item "$data\setup.log" dist-win\report\update-setup.log }
    if (Test-Path "$data\update.log") { Copy-Item "$data\update.log" dist-win\report\update.log }
}
