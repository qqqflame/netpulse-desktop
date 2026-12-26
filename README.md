<div align="center">
  <img src="docs/images/banner.png" alt="NetPulse · IP / Geo / Ping" width="900">
  <p><a href="README.md">English</a> · <a href="README.ru.md">Русский</a></p>
  <a href="https://github.com/qqqflame/netpulse-desktop/releases/download/v0.3.0-beta.1/NetPulse-macos.zip"><img alt="Download macOS Universal ZIP" src="https://img.shields.io/badge/macOS-Universal-115946?style=for-the-badge&amp;logo=apple&amp;logoColor=white"></a>
  <a href="https://github.com/qqqflame/netpulse-desktop/releases/download/v0.3.0-beta.1/NetPulse-windows-x64.zip"><img alt="Download Windows x64 ZIP" src="https://img.shields.io/badge/Windows-x64-175592?style=for-the-badge"></a>
</div>

# NetPulse

Click the menu bar or tray icon to see your public **IPv4 and IPv6**, compare country reports and watch round-trip times. Useful for checking a VPN exit or spotting a slow route. No dashboard to leave open.

<p align="center">
  <img width="320" alt="NetPulse · IPv4, IPv6, ping" src="docs/images/main-en.png">
  <img width="320" alt="NetPulse · Settings" src="docs/images/settings-en.png">
</p>

*Real UI with example addresses, dark and light themes.*

## Install the beta

1. Open [Releases](https://github.com/qqqflame/netpulse-desktop/releases) and select the ZIP for your OS, not the source archive. Compare its SHA-256 with `SHA256SUMS` using `shasum -a 256 NetPulse-macos.zip` or PowerShell `Get-FileHash .\NetPulse-windows-x64.zip`.
2. **macOS (Apple Silicon or Intel):** extract the ZIP, move NetPulse.app to Applications and open it. It is ad-hoc signed, not notarized by Apple. **Windows x64:** extract the ZIP to a permanent directory and run `netpulse.exe`. It has no publisher signature. Both systems may warn or block startup. Only run builds you trust; you can build from source below.
3. Look for the status icon, not a main window. Click to open, press Esc to dismiss. Right-click to refresh or quit. Closing the panel does not stop background checks.

**Network activity starts at launch.** IP detection and up to six additional HTTPS lookups use external services. Disable individual sources in settings. [Destinations, intervals and local storage](PRIVACY.md).

## Reading the panel

- **Country:** expand the result to see where the sources disagree. This is a database estimate, not GPS or a guarantee of how a site will classify you.
- **Ping:** add an IP or hostname, hover for statistics. ICMP falls back to TCP on port 443 when unavailable. Connectivity is a separate TCP probe; firewalls can affect both readings.
- **Settings:** choose English, Russian or automatic language, theme and accent. Login startup, network alerts and IP change alerts are opt-in. Check for updates manually; beta builds include prereleases. Disable startup before moving or uninstalling the app.

## Build from source

Use current stable Rust and Cargo with the native SDK (Xcode command line tools on macOS, Visual Studio C++ Build Tools with the Windows SDK on Windows).

```sh
cargo test --locked
cargo build --release --locked
```

Windows output: `target/release/netpulse.exe`. On macOS run `./scripts/bundle-macos.sh` for a local app bundle, or install both targets with `rustup target add aarch64-apple-darwin x86_64-apple-darwin` and run `./scripts/bundle-macos.sh --universal`.

[Changelog](CHANGELOG.md) · [Report an issue](https://github.com/qqqflame/netpulse-desktop/issues/new/choose) · [MIT](LICENSE) · [Third-party notices](THIRD_PARTY.txt)
