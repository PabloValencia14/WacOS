# AuthUX sign-in visuals

This patch applies to AuthUX-source-35f6109 (archive SHA-256
`279FC03C17E00F28E8820CFEB46CAC9F8299DD62075A1116A5448631E155B48E`).
It leaves the WacOS installer binary pin and Windows build checks in place.

## Scope

- The clock uses wallpaper tint, edge highlights and a soft shadow. The keyboard and account symbols use Direct2D primitives. Secondary symbols use verified system glyphs.
- The field, compositor backing surface and fallback layer use one pixel geometry with per-window DPI. The layout reserves space for the recovery link. PIN dots are centered and the PIN caret timer stays off.
- Only a protected field explicitly marked numeric by its Windows provider filters non-digits. A translated label can change the hint, but cannot impose numeric entry on a password or alphanumeric PIN. Windows still decides when to submit and how to authenticate. The field value is excluded from accessibility labels and diagnostics.
- The custom image stays sharp outside the glass. The WIC loader caps the longest edge of the decoded bitmap at 4096 pixels and prefers half-size decoding for large JPEGs. The original file is preserved.

## Build and verify

Extract the archive outside any existing Git working tree. Apply from the archive root.
Check out Olive6841/dui70 at `a22d260b61c009dc390a0188f70be3ae26d22f9d` under the empty
`dui70` directory. Use a Visual Studio 2022 x64 Native Tools prompt, set
`TOOLS` to the absolute WacOS tools directory and `PHOTO` to a local JPEG.

    git apply --check --ignore-space-change "%TOOLS%\authux-visuals.patch"
    git apply --ignore-space-change "%TOOLS%\authux-visuals.patch"
    git apply --ignore-space-change "%TOOLS%\authux-glass.patch"
    msbuild AuthUX.sln /t:Restore /p:RestorePackagesConfig=true /p:Configuration=Release.GE /p:Platform=x64
    msbuild AuthUX.sln /p:Configuration=Release.GE /p:Platform=x64
    cl /nologo /EHsc /std:c++20 /utf-8 /O2 /I shell\auth\authux\consolelogon\lib "%TOOLS%\authux-signin-test.cpp" /Fe:signin_check.exe /link user32.lib gdi32.lib ole32.lib shlwapi.lib gdiplus.lib advapi32.lib
    signin_check.exe "%PHOTO%" static.png 2560 1440 120
    signin_check.exe "%PHOTO%" overlay.png 1594 900 144 transparent
    signin_check.exe "%PHOTO%" compact.png 1280 720 192

The offline check exercises 48 display configurations, numeric and unrestricted character filtering,
mask geometry, ten DirectWrite symbols, WIC loading, and the static or transparent clock layer.
The static fixture draws a synthetic account and six marks. It does not open LogonUI, load
credentials or exercise the live composition animations, power menu or credential provider.

For a reproducible large-image test, the [Orion Nebula image from NASA's Roman telescope](https://science.nasa.gov/asset/roman/orion-nebula/)
has an official [cropped JPEG](https://assets.science.nasa.gov/content/dam/science/missions/rst/releases/2026/12/STScI-01M912197P56F57W76FA1F75HH.jpg/jcr:content/renditions/25-Cropped.jpeg)
with SHA-256 `17743D73F976A11C061F839DE5B4194528C57378FB8F610024C5853A0392253E`.
The image is optional and is not included in the repository.

## Deployment and recovery

Keep a verified copy of the running AuthUX build and check the existing watchdog and recovery
tasks before updating an experimental installation. Avoid replacing a loaded DLL during sign-in.
Verify the replacement and backup hashes. Preserve the existing Windows provider registration.
On installations with the AuthUX watchdog, pressing Ctrl+Alt+Shift+W twice within two seconds
at the AuthUX screen requests a return to the Windows sign-in UI. This disables AuthUX.
After a deployment, verify keyboard focus, numeric PIN, alternate sign-in methods, user switching,
power and unlock on the target build before reporting end-to-end success.

## Appearance editor

Build from the patched archive in the same x64 Native Tools prompt.

    cl /nologo /EHsc /std:c++20 /utf-8 /O2 /MT /I shell\auth\authux\consolelogon\lib "%TOOLS%\authux-appearance.cpp" /Fe:AuthUXAppearance.exe /link /SUBSYSTEM:WINDOWS user32.lib gdi32.lib ole32.lib shell32.lib advapi32.lib comctl32.lib
    AuthUXAppearance.exe --test
    AuthUXAppearance.exe --ui-test

Place AuthUXAppearance.exe beside WacOSSettings.exe. The first test requires a configured custom image
and checks 24 combinations of hour and style. The second creates the native controls offscreen and
exercises a clock and time selection without saving. The editor previews the custom still photo and
clock. It omits accounts, input fields, video and the secure desktop.

The glass patch also fixes the DirectUI global IDuiBehavior import for Windows 26340. Verify DLL loading before deployment. The default style samples the sharp wallpaper through a magnifying transform. Frosted glass retains the original blurred clock. The default style uses Liquid Glass and a time-dependent light and crop on the original image.
The preview hour is temporary. Apply writes only the numeric appearance selection to
WacOS-appearance.ini in the protected AuthUX wallpaper folder after elevation.
The next AuthUX process loads that selection. Reduced motion skips compositor transitions.
