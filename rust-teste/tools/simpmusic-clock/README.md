# SimpMusic clock for WacOS

This optional, local-only player image uses the installed SimpMusic 2.8.0 x64
JAR and libmpv. It uses a private Java 21 runtime and a startup-only Java
agent. It does not patch the Store package or change system Java options.
Do not publish the generated image as part of WacOS.

Build with a full JDK 21 on PATH and ASM 9.7.1 in the local Gradle cache.
Run package.ps1 with PowerShell 7. Point the SimpMusic Dock entry at the
resulting executable. The original Store shortcut and protocol handler
still start the unmodified player. Close that player before launching this one.
The local image stays at 2.8.0 until rebuilt. Verify the adapter methods
and update the class hash before supporting another player version.

The clock uses a session-local page-file-backed Windows mapping. No audio,
lyrics or track titles are written there. Each seek includes the current
item identity so a request for the previous song can be discarded. Samples
older than 750 ms are rejected. The Windows session supplies playback status,
metadata and the fallback clock.

To test with a paused track in this image, run
`cargo test -p wacos-shell live_simp_clock_seek_roundtrip -- --ignored --nocapture`.
This seeks once and then restores the original position.
