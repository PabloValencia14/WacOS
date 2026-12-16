$ErrorActionPreference='Stop'
$jdk=Split-Path (Get-Command javac.exe -ErrorAction Stop).Source
$pkg=Get-AppxPackage -Name Simpmusic|Select-Object -First 1
$app=Join-Path $pkg.InstallLocation 'app\desktopApp-jvm-2.8.0.jar'
if(!(Test-Path $app)){throw 'SimpMusic 2.8.0 is required'}
$stage=Join-Path $env:TEMP ('wacos-clock-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage|Out-Null
$asm=Get-ChildItem "$env:USERPROFILE/.gradle/caches/modules-2/files-2.1/org.ow2.asm/asm/9.7.1" -Recurse -Filter 'asm-9.7.1.jar'|Select-Object -First 1
if(!$asm -or (Get-FileHash $asm.FullName -Algorithm SHA1).Hash -ne 'f0ed132a49244b042cd0e15702ab9f2ce3cc8436'){throw 'ASM 9.7.1 required'}
Push-Location $stage
try {
 & "$jdk/jar.exe" xf $asm.FullName org/objectweb/asm
 if($LASTEXITCODE){throw 'ASM extraction failed'}
 & "$jdk/jar.exe" xf $app com/sun/jna
 if($LASTEXITCODE){throw 'JNA API extraction failed'}
 & "$jdk/javac.exe" --release 17 -proc:none -cp "$stage" -d $stage "$PSScriptRoot/Timeline.java"
 if($LASTEXITCODE){throw 'Compilation failed'}
 'Premain-Class: wacos.music.Timeline'|Set-Content manifest.txt -Encoding ascii
 & "$jdk/jar.exe" cfm WacOSClock.jar manifest.txt org wacos
 if($LASTEXITCODE){throw 'Packaging failed'}
 Join-Path $stage WacOSClock.jar
}finally{Pop-Location}
