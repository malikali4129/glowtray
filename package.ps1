[CmdletBinding()]
param([string]$Compiler, [switch]$Offline)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$version = (Get-Content Cargo.toml | Select-String '^version = "([\d.]+)"' | Select-Object -First 1).Matches.Groups[1].Value
if (!$version) { throw 'Missing package version' }

cargo build --release --locked
if ($LASTEXITCODE) { throw 'Cargo release build failed' }
function Get-VoiceDependency($Uri, $Destination, $Digest) {
    if (!(Test-Path $Destination) -or (Get-FileHash $Destination).Hash -ne $Digest) {
        if ($Offline) { throw "Missing or invalid cached file $Destination" }
        curl.exe -fsSL --retry 3 -o $Destination $Uri
        if ($LASTEXITCODE -or (Get-FileHash $Destination).Hash -ne $Digest) {
            throw "Failed to verify $Destination"
        }
    }
}
$stage = Join-Path $PSScriptRoot "target/package-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Force dist,release/voice,"$stage/voice" | Out-Null
Get-VoiceDependency https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip target/whisper-b5907.zip ECCA07B277D943E9B9F4712856A144B857271A6B333104E511E1988E80DB582B
Get-VoiceDependency https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin release/voice/base.bin 422F1AE452ADE6F30A004D7E5C6A43195E4433BC370BF23FAC9CC591F01A8898
Copy-Item release/voice/base.bin "$stage/voice"
Expand-Archive target/whisper-b5907.zip "$stage/runtime"
$cli = @(Get-ChildItem "$stage/runtime" -Filter whisper-cli.exe -Recurse)
if ($cli.Count -ne 1) { throw 'Unexpected speech runtime layout' }
Get-ChildItem $cli[0].Directory.FullName -File | Where-Object Name -match '^(whisper-cli\.exe|whisper\.dll|ggml(-base|-cpu-[a-z0-9]+)?\.dll)$' | Copy-Item -Destination "$stage/voice"
Copy-Item voice-assets/* "$stage/voice" -Force
foreach ($name in 'whisper-cli.exe','whisper.dll','ggml.dll','ggml-base.dll','base.bin','onnxruntime.dll','embedding_model.onnx','hey_jarvis_v0.1.onnx','melspectrogram.onnx') {
    if (!(Test-Path "$stage/voice/$name")) { throw "Missing $name" }
}
$outDir=(cargo metadata --locked --format-version 1 --no-deps | ConvertFrom-Json).target_directory
Copy-Item "$outDir/release/glowtray.exe" "$stage/GlowTray.exe"
Copy-Item README.md "$stage/README.md"
Copy-Item "$stage/GlowTray.exe","$stage/README.md" release -Force
Copy-Item "$stage/voice/*" release/voice -Force
if (!$Compiler) {
    $Compiler = @("$PSScriptRoot/target/inno/ISCC.exe", "${env:ProgramFiles(x86)}/Inno Setup 6/ISCC.exe", "$env:LOCALAPPDATA/Programs/Inno Setup 6/ISCC.exe") |
        Where-Object {Test-Path $_} | Select-Object -First 1
}
if (!$Compiler) { throw 'Install Inno Setup 6 or pass -Compiler with the path to ISCC.exe.' }
& $Compiler /Qp "/DAppVersion=$version" "/DPayload=$stage" installer/GlowTray.iss
if ($LASTEXITCODE) { throw 'Installer compilation failed' }
Copy-Item "$stage/GlowTray.exe" dist/GlowTray.exe -Force
Compress-Archive -Path "$stage/GlowTray.exe","$stage/README.md","$stage/voice" -DestinationPath dist/GlowTray-Portable.zip -Force
$checks = foreach ($file in 'GlowTray.exe','GlowTray-Setup.exe','GlowTray-Portable.zip') {
    "$((Get-FileHash "dist/$file").Hash.ToLowerInvariant())  $file"
}
$checks | Set-Content dist/SHA256SUMS.txt -Encoding ascii
Get-ChildItem dist | Format-Table Name,Length
