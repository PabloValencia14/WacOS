# WacOS Quick Share adapter

Standalone GPL-3.0-only program using [RQuickShare](https://github.com/asulwer/rquickshare). The shell communicates over private standard input and output using newline-delimited JSON. No Google account or external Quick Share window is used. This adapter supports files and plain text up to 64 KiB per text transfer with discoverable devices on the local network. It does not implement Google contact visibility or Bluetooth-only discovery.

Build from this directory with Rust and protoc on PATH using `cargo build --release --locked`. Copy `target/release/WacOSQuickShare.exe` next to WacOSShell.exe and include LICENSE. For the two-process test run `cargo build --locked` followed by `python tests/loopback.py`. Only debug builds recognize the optional loopback test port. The test uses synthetic data and requires consent from the test receiver.

Receiving is hidden initially. Enabling visibility advertises this computer for five minutes. Verify the pairing code before accepting. Accepted text stays in the panel until copied or dismissed. Links never open automatically. Received files go to WacOS inside the Windows Downloads known folder.
