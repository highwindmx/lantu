param([string]$TargetDir='target')
$ErrorActionPreference='Stop'
Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
$null=New-Item -ItemType Directory -Force runtime,target/portable
$hash='9F7CB0C52E4E1297AA5AB2E33FE59273B81646A8D93B9361042D8D4C875D3AF5'
if(!(Test-Path runtime/mpv.7z)){
    curl.exe -fsSL --retry 3 https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261210/mpv-dev-x86_64-20261210-git-afd386480c.7z -o runtime/mpv.7z
    if($LASTEXITCODE){throw 'libmpv download failed'}
}
if((Get-FileHash runtime/mpv.7z).Hash -ne $hash){throw 'Invalid libmpv archive'}
tar.exe -xf runtime/mpv.7z -C runtime libmpv-2.dll
if($LASTEXITCODE -or (Get-FileHash runtime/libmpv-2.dll).Hash -ne '0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A'){throw 'libmpv extraction failed'}
cargo build --release --locked --target-dir $TargetDir
if($LASTEXITCODE){throw 'lantu build failed'}
if((Resolve-Path $TargetDir).Path -ne (Resolve-Path 'target').Path){
  $null=New-Item -ItemType Directory -Force target/release
  Copy-Item -LiteralPath "$TargetDir/release/lantu.exe","$TargetDir/release/GlassVFG.dll" -Destination target/release
}
cargo build --release --manifest-path thumb/Cargo.toml --locked
if($LASTEXITCODE){throw 'Thumbnail build failed'}
$archive='runtime/vapoursynth82.whl'
if(!(Test-Path -LiteralPath $archive)){
    curl.exe -fsSL --retry 3 'https://files.pythonhosted.org/packages/09/d7/f67e68a7bf35dc24bdff34b30d14baee5b726790c0bed8cba449790dbc33/vapoursynth-82-cp312-abi3-win_amd64.whl' -o $archive
    if($LASTEXITCODE){throw 'Frame bridge download failed'}
}
if((Get-FileHash $archive).Hash -ne 'dbde9930d4e85de4eb220e05a0314edb7469b9016c5c58a279844b90da4a32b1'){throw 'VapourSynth archive checksum mismatch'}
tar.exe -xf $archive -C runtime vapoursynth/libvapoursynth.dll vapoursynth/libvapoursynthfilters.dll
if($LASTEXITCODE){throw 'VapourSynth extraction failed'}
Copy-Item runtime/libmpv-2.dll,thumb/target/release/GlassThumb.dll,runtime/vapoursynth/libvapoursynth.dll,runtime/vapoursynth/libvapoursynthfilters.dll -Destination target/release
# 便携版：运行所需的文件放在一起，直接压缩 target/portable 即为分发包
$files=@('lantu.exe','GlassThumb.dll','GlassVFG.dll','libmpv-2.dll','libvapoursynth.dll','libvapoursynthfilters.dll')
foreach($name in $files){Copy-Item -LiteralPath "target/release/$name" -Destination target/portable}
Copy-Item THIRD-PARTY.md,LICENSE,README.md -Destination target/portable
$null=New-Item -Type Directory -Force target/portable/licenses
foreach($license in 'mpv-Copyright.txt','mpv-GPL.txt','NVIDIA-VFG.txt','rf-glass-MIT.txt','rf-gpui-Apache.txt','VapourSynth-LGPL.txt'){
    Copy-Item -LiteralPath "licenses/$license" -Destination target/portable/licenses
}
