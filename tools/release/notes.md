## Downloads

| System | File | Start |
|--------|------|-------|
| Linux (x86-64, glibc 2.35+, e.g. Ubuntu 22.04, Debian 12, Fedora 36 and later) | `RWildFire-{version}-x86_64.AppImage` | download, make it executable, double-click it |
| Linux, plain programs | `RWildFire-{version}-linux-x86_64.tar.gz` | unpack, then start `rwf-app` (`rwf-cli` is the command line program) |
| Windows 10/11 (64 bit) | `RWildFire-{version}-windows-x86_64.zip` | unpack, then double-click `rwf-app.exe` |
| macOS 11+ on Apple silicon (M1 and later) | `RWildFire-{version}-macos-arm64.zip` | unpack, move `RWildFire.app` to Applications (see below) |
| macOS 11+ on Intel | `RWildFire-{version}-macos-x86_64.zip` | unpack, move `RWildFire.app` to Applications (see below) |

Nothing needs to be installed. Each archive contains the editor, the command line program,
the AI denoiser (Intel Open Image Denoise), the user manual (`RWildFire-Manual-{version}.pdf`)
and a short `README.txt`.

- **Windows**: the program is not signed, so SmartScreen may warn about an unknown publisher:
  click *More info*, then *Run anyway*.
- **macOS**: the app is not signed by Apple, so macOS refuses to open it ("damaged" or
  "cannot be opened"). Remove the quarantine flag once:
  `xattr -dr com.apple.quarantine /Applications/RWildFire.app`. The manual is inside the app
  (*Help › User manual (PDF)*), the command line program is
  `RWildFire.app/Contents/MacOS/rwf-cli`.
- **Linux**: the AppImage holds the editor, the command line program
  (`RWildFire-{version}-x86_64.AppImage cli …`) and the denoiser in one file. If it does not
  start from the file manager, make it executable (`chmod +x RWildFire-{version}-x86_64.AppImage`);
  without FUSE, start it with `--appimage-extract-and-run`.
- A graphics card with Vulkan (Linux, Windows), DirectX 12 (Windows) or Metal (macOS) makes rendering fast;
  without one RWildFire falls back to its CPU renderer.
- Video export (MP4, MOV, WebM) needs [ffmpeg](https://ffmpeg.org) in the `PATH` (macOS: `brew install ffmpeg`).
