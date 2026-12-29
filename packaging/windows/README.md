# Windows installer

`snapforge.iss` makes a per-user installer. It needs no administrator. It adds a Start menu entry, and starting Snapforge at sign-in is a checkbox that is off by default. Uninstalling keeps the settings and history (`%APPDATA%\snapforge`) and the pictures.

It has not been built or run on Windows yet.

## Build it

Install:

- Rust and the Visual Studio C++ build tools
- [Inno Setup](https://jrsoftware.org/isinfo.php) 6.3 or later
- [MSYS2](https://www.msys2.org/) with `base-devel`, `mingw-w64-x86_64-gcc` and `mingw-w64-x86_64-nasm`, reachable as an `msys2` command that opens a MINGW64 shell. The release workflow gets this from `msys2/setup-msys2`.

Then, in Git Bash:

```bash
packaging/windows/build.sh
```

The result is `dist/Snapforge-<version>-windows-x64-setup.exe`. The bundled `ffmpeg.exe` comes from [`../build_ffmpeg.sh`](../build_ffmpeg.sh), the same script as on macOS.

The installer is not signed, so Windows SmartScreen warns about it until it is signed with a code signing certificate.

Quit Snapforge before you uninstall it, because Windows cannot delete a program that is running.
