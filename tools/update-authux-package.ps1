# Adapt the known AuthUX 35f6109 installer after it has been copied to staging.
param([Parameter(Mandatory = $true)][string]$PackageDirectory)
$ErrorActionPreference = 'Stop'

$package = Get-Item -LiteralPath $PackageDirectory
if (-not $package.PSIsContainer -or ($package.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'The AuthUX staging directory must be a regular directory.'
}
$installer = Join-Path $package.FullName 'instalar.ps1'
$readme = Join-Path $package.FullName 'README.txt'
$knownInstaller = '60FCDB5279939492586C3E94A24F70AA3A8CF7AA67B14AE226468991DAAD22A6'
$knownReadme = 'C323C5CBE1788E4EB03CE7187D7C2DA7C7A9B3F93F10C27C027F6AC809DF4224'
# Pin both generated files too so a repeated run accepts only this exact adaptation.
$generatedInstaller = '82A93696B1C93F121D13A83FDE2421805E58EDAFB4FD1713CB17652FC2DE26A9'
$generatedReadme = '8B5855E7030F326E1778D4F46ED2B669272E8A06C68300FDF876C7006EC3BD6D'

foreach ($file in $installer, $readme) {
    $item = Get-Item -LiteralPath $file
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Expected a regular staging file: $file"
    }
}
$installerHash = (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash
$readmeHash = (Get-FileHash -LiteralPath $readme -Algorithm SHA256).Hash
if ($installerHash -notin $knownInstaller, $generatedInstaller -or $readmeHash -notin $knownReadme, $generatedReadme) {
    throw 'The staged installer or README does not match the pinned AuthUX 35f6109 files.'
}
if ($installerHash -eq $generatedInstaller -and $readmeHash -eq $generatedReadme) {
    return
}

$compatibility = @'
param([switch]$Quiet, [switch]$SemPontoDeRestauracao, [switch]$CheckCompatibility)
$ErrorActionPreference = 'Stop'
$aqui = $PSScriptRoot

function Get-AuthUXCompatibility {
    try {
        $v = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
        $build = [int]$v.CurrentBuild
    } catch {
        return @{ Code = 2; Message = "Could not read the Windows build: $($_.Exception.Message)" }
    }
    $experimental = $build -eq 26340
    if ($experimental) {
        if ($v.UBR -ne 10147 -or $v.EditionID -ne 'Enterprise' -or
            $v.DisplayVersion -ne '26H2' -or $v.InstallationType -ne 'Client' -or
            -not [Environment]::Is64BitProcess -or
            [Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString() -ne 'X64') {
            return @{ Code = 2; Message = 'Experimental AuthUX requires Windows 11 Enterprise 26H2 build 26340.10147 on AMD64 and native 64-bit PowerShell.' }
        }
    } elseif ($build -notin 26100, 26120, 26200, 26300 -or -not [Environment]::Is64BitOperatingSystem) {
        return @{ Code = 2; Message = "Unsupported Windows (build $build). AuthUX supports Windows 11 24H2/25H2 x64 (builds 26100, 26120, 26200, 26300)." }
    }

    foreach ($f in 'AuthUX.dll', 'authux-logon.exe', 'vigia.ps1', 'rede-de-seguranca.ps1', 'restaurar.cmd', 'desinstalar.ps1', 'README.txt', 'CREDITS.txt', 'LICENSE.txt') {
        if (-not (Test-Path -LiteralPath (Join-Path $aqui $f) -PathType Leaf)) {
            return @{ Code = 5; Message = "Missing $f in the package." }
        }
    }
    if ($experimental) {
        $pinnedFiles = @(
            @{ Path = (Join-Path $aqui 'AuthUX.dll'); Sha256 = 'A238D938FCB5AC33979F1AE43D09FCC33BF874A6600926959B1CFE75B1CAA6F0' }
            @{ Path = (Join-Path ([Environment]::SystemDirectory) 'LogonController.dll'); Sha256 = '818674CE972ED86F385F38A9E2825BCC1B306BAD2CC81AF8A5F2A1109EA513F4' }
            @{ Path = (Join-Path ([Environment]::SystemDirectory) 'Windows.UI.Logon.dll'); Sha256 = '9337599D281B09C537887C98FDED3D24BAFDE20D865C2589852D40BE6D8EB460' }
            @{ Path = (Join-Path ([Environment]::SystemDirectory) 'dui70.dll'); Sha256 = 'E3498982D2D11D7407DDEFF76FEDE9F86A4A28C16B83AF18C0E62CACBAF99D68' }
        )
        foreach ($file in $pinnedFiles) {
            try {
                $actualHash = (Get-FileHash -LiteralPath $file.Path -Algorithm SHA256 -ErrorAction Stop).Hash
            } catch {
                return @{ Code = 2; Message = "Could not verify required SHA-256 for $($file.Path)." }
            }
            if ($actualHash -ne $file.Sha256) {
                return @{ Code = 2; Message = "Required SHA-256 does not match for $($file.Path)." }
            }
        }
    }
    return @{ Code = 0; Message = "Windows build $build.$($v.UBR): compatibility checks passed."; Experimental = $experimental }
}

$compatibility = Get-AuthUXCompatibility
if ($compatibility.Code -ne 0) {
    Write-Host $compatibility.Message -ForegroundColor Red
    exit $compatibility.Code
}
if ($compatibility.Experimental) {
    Write-Warning 'Experimental compatibility only. Sign-in, lock-screen transitions and recovery on Windows 11 build 26340.10147 have not been validated.'
}
if ($CheckCompatibility) {
    Write-Host $compatibility.Message
    exit 0
}
'@

$readmeOld = @'
  - Windows 11 24H2 or 25H2, 64-bit (builds 26100, 26120, 26200, or Insider build 26300).
    Other builds are refused by the installer.
'@
$readmeNew = @'
  - Windows 11 24H2 or 25H2, 64-bit (builds 26100, 26120, 26200, or Insider build 26300).
  - Experimental exception: Windows 11 Enterprise 26H2 AMD64, build 26340.10147, in native
    64-bit PowerShell only. The installer checks the exact SHA-256 hashes of the packaged
    AuthUX.dll and System32 LogonController.dll, Windows.UI.Logon.dll and dui70.dll.
    Sign-in, lock-screen transitions and recovery on this build have not been validated.
    Other configurations are refused by the installer.
  - Read-only compatibility check (no administrator prompt or installation):
      powershell.exe -NoProfile -File instalar.ps1 -CheckCompatibility
    Exit codes: 0 compatible, 2 unsupported or hash verification failed, 5 missing package file.
'@

# The source bundle uses LF and a UTF-8 BOM only for the PowerShell script.
if ($installerHash -eq $knownInstaller) {
    $text = [IO.File]::ReadAllText($installer)
    $headerPattern = '(?ms)^param\(\[switch\]\$Quiet, \[switch\]\$SemPontoDeRestauracao\)\n.*?(?=^# administrador:)'
    $guardPattern = '(?ms)^# 1\. Windows suportado:.*?(?=^# 2\.)'
    foreach ($pattern in $headerPattern, $guardPattern) {
        if ([regex]::Matches($text, $pattern).Count -ne 1) {
            throw 'The expected AuthUX compatibility block was not found exactly once.'
        }
    }
    $compatibilityLf = $compatibility.Replace("`r`n", "`n")
    $text = [regex]::Replace($text, $headerPattern, { param($match) $compatibilityLf + "`n`n" })
    $text = [regex]::Replace($text, $guardPattern, { param($match) 'L $compatibility.Message' + "`n`n" })
    $text = $text.Replace('[-Quiet] [-SemPontoDeRestauracao]', '[-Quiet] [-SemPontoDeRestauracao] [-CheckCompatibility]')
    $tokens = $null
    $parseErrors = $null
    [void][Management.Automation.Language.Parser]::ParseInput($text, [ref]$tokens, [ref]$parseErrors)
    if ($parseErrors.Count) {
        throw "The generated AuthUX installer did not parse: $($parseErrors -join ' ')"
    }
    [IO.File]::WriteAllText($installer, $text, [Text.UTF8Encoding]::new($true))
}
if ($readmeHash -eq $knownReadme) {
    $text = [IO.File]::ReadAllText($readme)
    $from = $readmeOld.Replace("`r`n", "`n")
    if (-not $text.Contains($from)) {
        throw 'The expected AuthUX README requirements were not found.'
    }
    $text = $text.Replace($from, $readmeNew.Replace("`r`n", "`n"))
    [IO.File]::WriteAllText($readme, $text, [Text.UTF8Encoding]::new($false))
}
