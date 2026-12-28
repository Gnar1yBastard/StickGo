# Сборка StickGo для Windows (64-бит). Запуск из папки проекта:
#   powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
# Нужны Rust (https://rustup.rs) и Visual Studio Build Tools с компонентом C++.
# Результат: dist-win\StickGo-<версия>-setup.exe, dist-win\StickGo-<версия>-win64.zip и dist-win\SHA256SUMS.txt
# С ключом -Test после сборки идут тесты всех крейтов; тестовые файлы для них делает отдельный
# полный ffmpeg (GPL-сборка), который в программу не попадает.
param([switch]$Test)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"   # иначе Invoke-WebRequest качает очень медленно
Set-Location (Split-Path $PSScriptRoot -Parent)
$root = (Get-Location).Path

function Step($text) { Write-Host ""; Write-Host "==> $text" -ForegroundColor Cyan }
function Fail($text) { Write-Host ""; Write-Host "ОШИБКА: $text" -ForegroundColor Red; exit 1 }

# Без открытого ключа собранная программа не ищет обновления (см. scripts/make-update.py)
function Warn-NoUpdateKey {
    $code = Get-Content "crates\app\src\update\manifest.rs" -Raw
    if ($code -notmatch '(?m)^pub const PUBLIC_KEY: &str = "[0-9a-fA-F]{64}";') {
        Write-Host ""
        Write-Host "!!! ВНИМАНИЕ: в этой сборке НЕТ КЛЮЧА ОБНОВЛЕНИЙ." -ForegroundColor Red
        Write-Host "!!! Она никогда не будет обновляться сама. Не выпускайте её." -ForegroundColor Red
        Write-Host "!!! Открытый ключ вписывается в crates\app\src\update\manifest.rs" -ForegroundColor Red
    }
}

function Get-Checked($url, $file, $expected) {
    Invoke-WebRequest -Uri $url -OutFile $file -UseBasicParsing
    $got = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
    if ($got -ne $expected.ToLower()) { Fail "контрольная сумма $file не сходится: ждал $expected, получил $got" }
}

function Get-Sum($text, $name) {
    foreach ($row in ($text -split "`n")) {
        $parts = $row.Trim() -split "\s+"
        if ($parts.Count -ge 2 -and $parts[-1].TrimStart("*") -eq $name) { return $parts[0] }
    }
    Fail "нет контрольной суммы для $name"
}

# Скачивает сборку BtbN ($kind = lgpl или gpl), проверяет сумму и распаковывает в $folder
function Get-Ffmpeg($kind, $folder) {
    $base = "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest"
    $zip = "ffmpeg-n9.1-latest-win64-$kind-9.1.zip"
    $sums = (Invoke-WebRequest -Uri "$base/checksums.sha256" -UseBasicParsing).Content
    if ($sums -is [byte[]]) { $sums = [Text.Encoding]::UTF8.GetString($sums) }
    $sum = Get-Sum $sums $zip
    Remove-Item -Recurse -Force $folder -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force -Path $folder | Out-Null
    Get-Checked "$base/$zip" "$folder.zip" $sum
    Expand-Archive "$folder.zip" $folder -Force
    Remove-Item "$folder.zip"
    return "$base/$zip`n  SHA-256 $sum"
}

function Find-In($folder, $name) {
    $found = Get-ChildItem $folder -Recurse -Filter $name | Select-Object -First 1
    if (-not $found) { Fail "в архиве ffmpeg нет $name" }
    return $found.FullName
}

$match = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^\[workspace\.package\][^\[]*?^version = "([^"]+)"')
if (-not $match.Success) { Fail "не нашёл версию в Cargo.toml" }
$version = $match.Groups[1].Value
Write-Host "StickGo $version для Windows" -ForegroundColor Green
Warn-NoUpdateKey

$deps = Join-Path $root "build-deps\win"
$bin = "$deps\bin"
New-Item -ItemType Directory -Force -Path $bin | Out-Null

Step "ffmpeg (LGPL, сборка BtbN, на неё ссылается ffmpeg.org)"
$source = Get-Ffmpeg "lgpl" "$deps\ffmpeg"
foreach ($name in "ffmpeg.exe", "ffprobe.exe") { Copy-Item (Find-In "$deps\ffmpeg" $name) "$bin\$name" -Force }
$buildconf = & "$bin\ffmpeg.exe" -hide_banner -buildconf
$buildconf | Select-String "enable-gpl|enable-nonfree" | ForEach-Object { Fail "это не LGPL-сборка ffmpeg: $_" }
$ffmpegVersion = & "$bin\ffmpeg.exe" -hide_banner -version | Select-Object -First 1
Write-Host $ffmpegVersion

Step "Сборка stickgo.exe"
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
# C-runtime внутри exe (не нужен Visual C++ Redistributable) и никаких путей этой машины в файле
$flags = @(
    "-Ctarget-feature=+crt-static",
    "--remap-path-prefix=$root=stickgo",
    "--remap-path-prefix=$cargoHome=cargo",
    "-Clink-arg=/PDBALTPATH:%_PDB%"
)
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
& cargo build --release --locked -p sticker-app
if ($LASTEXITCODE -ne 0) { Fail "cargo не собрал программу" }
$exe = "$root\target\release\stickgo.exe"

# Подсистема 2 = оконная программа, без консоли
$bytes = [IO.File]::ReadAllBytes($exe)
$pe = [BitConverter]::ToInt32($bytes, 0x3c)
$subsystem = [BitConverter]::ToUInt16($bytes, $pe + 0x5c)
if ($subsystem -ne 2) { Fail "stickgo.exe откроет консоль (подсистема $subsystem)" }
$narrow = [Text.Encoding]::GetEncoding(28591).GetString($bytes)
foreach ($path in $root, $cargoHome, $env:USERPROFILE) {
    $utf16 = [Text.Encoding]::GetEncoding(28591).GetString([Text.Encoding]::Unicode.GetBytes($path))
    foreach ($needle in $path, $path.Replace("\", "/"), $utf16) {
        if ($narrow.IndexOf($needle, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            Fail "в stickgo.exe остался путь этой машины: $path"
        }
    }
}
Write-Host "путей этой машины в stickgo.exe нет"

Step "Папка программы"
$out = Join-Path $root "dist-win"
$app = "$out\StickGo"
Remove-Item -Recurse -Force $app -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path "$app\licenses\ffmpeg", "$app\licenses\libvpx" | Out-Null
Copy-Item $exe, "$bin\ffmpeg.exe", "$bin\ffprobe.exe" $app
foreach ($name in "LICENSE", "THIRD-PARTY-NOTICES.md") {
    if (Test-Path $name) { Copy-Item $name $app } else { Fail "нет $name, без него выпускать нельзя" }
}
Copy-Item vendor\ffmpeg\licenses\ffmpeg\* "$app\licenses\ffmpeg"
Copy-Item vendor\ffmpeg\licenses\libvpx\* "$app\licenses\libvpx"
Copy-Item (Find-In "$deps\ffmpeg" "LICENSE.txt") "$app\licenses\ffmpeg\LICENSE.txt"
# Сборка BtbN идёт с --enable-version3, то есть под LGPL 3: её текст и GPL 3, на который он опирается
$texts = "https://raw.githubusercontent.com/FFmpeg/FFmpeg/n9.1"
Get-Checked "$texts/COPYING.LGPLv3" "$app\licenses\ffmpeg\COPYING.LGPLv3" "da7eabb7bafdf7d3ae5e9f223aa5bdc1eece45ac569dc21b3b037520b4464768"
Get-Checked "$texts/COPYING.GPLv3" "$app\licenses\ffmpeg\COPYING.GPLv3" "8ceb4b9ee5adedde47b31e975c1d90c73ad27b6b165a1dcd80c7c545eb65b903"
$notes = @(
    "ffmpeg.exe and ffprobe.exe are separate programs: an unmodified LGPL build of FFmpeg",
    "from https://github.com/BtbN/FFmpeg-Builds (the build scripts and the versions of the",
    "libraries inside are there). FFmpeg sources: https://github.com/FFmpeg/FFmpeg",
    "",
    $ffmpegVersion,
    $source,
    ""
) + $buildconf
[IO.File]::WriteAllText("$app\licenses\SOURCES.txt", ($notes -join "`r`n") + "`r`n")

Step "Архив"
$zip = "$out\StickGo-$version-win64.zip"
Remove-Item $zip, "$out\StickGo-$version-setup.exe" -Force -ErrorAction SilentlyContinue
# Windows' own tar (bsdtar, Windows 10 1803+) writes zip paths with "/" as the zip standard says;
# Compress-Archive of PowerShell 5 writes "\", which some unpackers outside Windows trip over
$tar = Join-Path $env:SystemRoot "System32\tar.exe"
& $tar -a -c -f $zip -C $out StickGo
if ($LASTEXITCODE -ne 0) { Fail "tar не собрал архив" }

Step "Установщик (Inno Setup)"
function Find-Iscc {
    foreach ($base in @(${env:ProgramFiles(x86)}, $env:ProgramFiles, (Join-Path $env:LOCALAPPDATA "Programs"))) {
        if (-not $base) { continue }
        foreach ($name in "Inno Setup 7", "Inno Setup 6") {
            $candidate = Join-Path $base "$name\ISCC.exe"
            if (Test-Path $candidate) { return $candidate }
        }
    }
    $command = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($command) { return $command.Source }
    return $null
}

$iscc = Find-Iscc
if (-not $iscc) {
    Write-Host "Inno Setup не найден, ставлю через winget (Windows может спросить разрешение, жми «Да»)"
    & winget install -e --id JRSoftware.InnoSetup --accept-source-agreements --accept-package-agreements
    $iscc = Find-Iscc
}
if (-not $iscc) { Fail "не нашёл Inno Setup. Поставь сам: winget install -e --id JRSoftware.InnoSetup  (или с jrsoftware.org)" }
Write-Host $iscc

& $iscc /Qp "/DAppVersion=$version" "/DAppDir=$app" "/DRoot=$root" "/DOutDir=$out" "$root\scripts\stickgo.iss"
if ($LASTEXITCODE -ne 0) { Fail "Inno Setup не собрал установщик" }
$setup = "$out\StickGo-$version-setup.exe"
if (-not (Test-Path $setup)) { Fail "установщика $setup нет после сборки" }

# LF line ends: shasum -c on the Mac does not take CRLF
$rows = Get-Item $setup, $zip | ForEach-Object { "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)`n" }
[IO.File]::WriteAllText("$out\SHA256SUMS.txt", -join $rows)
Get-Content "$out\SHA256SUMS.txt"

if ($Test) {
    Step "Тесты (полный ffmpeg только для того, чтобы сделать тестовые файлы)"
    Get-Ffmpeg "gpl" "$deps\gen" | Out-Null
    $env:STICKER_FFMPEG_DIR = $bin
    $env:STICKER_TEST_FFMPEG = Find-In "$deps\gen" "ffmpeg.exe"
    $env:STICKER_GEN_FFMPEG = $env:STICKER_TEST_FFMPEG
    & cargo test --release --locked --workspace --no-fail-fast
    $failed = $LASTEXITCODE -ne 0
    & cargo build --release --locked -p sticker-engine -p sticker-verify --example convert --example check
    if ($LASTEXITCODE -ne 0) { Fail "примеры convert и check не собрались" }
    & cargo clippy --release --locked --workspace --all-targets
    if ($LASTEXITCODE -ne 0) { Fail "clippy нашёл ошибки" }
    if ($failed) { Fail "тесты не прошли" }
}

Write-Host ""
Write-Host "ГОТОВО:" -ForegroundColor Green
Write-Host "  Установщик: $setup"
Write-Host "  Архив:      $zip"
Write-Host "  Программа:  $app\stickgo.exe"
Warn-NoUpdateKey
