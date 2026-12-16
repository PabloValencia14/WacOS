$ErrorActionPreference='Stop'
$root=(Get-AppxPackage -Name Simpmusic).InstallLocation
if((Split-Path $root -Leaf) -ne 'Simpmusic_2.8.0.0_x64__ejp2bhxmz1qq6'){throw 'Unsupported SimpMusic version'}
$dest="$env:LOCALAPPDATA/Programs/WacOS/SimpMusicClock"
if (Test-Path "$dest/SimpMusic") {throw 'The local player already exists. Back it up before rebuilding.'}
New-Item -ItemType Directory -Force $dest | Out-Null
$clock = & "$PSScriptRoot/build.ps1"
$bin=Split-Path (Get-Command java.exe).Source
$inputDir=Join-Path $env:TEMP ('simp-input-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $inputDir|Out-Null
Copy-Item "$root/app/desktopApp-jvm-2.8.0.jar",$clock,"$root/app/mpv/libmpv-2.dll" $inputDir
$opts=@('-XX:+DisableAttachMechanism','--add-opens=java.base/java.nio=ALL-UNNAMED','-Xmx512m','-Dapp.windows.userModelID=Simpmusic_ejp2bhxmz1qq6!Simpmusic','-Dapp.version=2.8.0','-Djava.net.useSystemProxies=true','-Dapp.vendor=maxrave-dev','-Dapp.displayName=SimpMusic','-Dcompose.application.resources.dir=$APPDIR','-Dapp.dir=$APPDIR','-Dapp.fsname=simpmusic','-Dapp.revision=0','-Djna.library.path=$APPDIR','-Djava.library.path=$APPDIR','-Dfile.encoding=UTF-8','-javaagent:$APPDIR\WacOSClock.jar')
$extra=foreach($o in $opts){'--java-options';$o}
& "$bin/jpackage.exe" --type app-image --dest $dest --name SimpMusic --app-version 2.8.0 --icon "$root/app/app.ico" --input $inputDir --main-jar desktopApp-jvm-2.8.0.jar --main-class com.maxrave.simpmusic.MainKt --add-modules 'java.se,jdk.unsupported,jdk.crypto.ec,jdk.charsets,jdk.localedata,jdk.zipfs,jdk.management,jdk.security.auth,jdk.net,jdk.naming.dns,jdk.accessibility,jdk.httpserver' @extra
if($LASTEXITCODE){throw 'Packaging failed'}
Get-ChildItem $inputDir -File|Where-Object Name -in 'desktopApp-jvm-2.8.0.jar','WacOSClock.jar','libmpv-2.dll'|Remove-Item
Remove-Item -LiteralPath $inputDir
Get-Item "$dest/SimpMusic/SimpMusic.exe"|ForEach-Object FullName

