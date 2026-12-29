# The engine of Coeur

Coeur uses [CEF](https://github.com/chromiumembedded/cef), which contains Chromium. The public CEF builds do not play H.264 and AAC, the formats of most live streams. This folder builds the same CEF with the decoders that Windows and the graphics card already have. [0023](../docs/adr/0023-windows-decoders.md) explains the choice.

You do not need this to work on Coeur: `build.ps1` at the root downloads the finished engine and checks its SHA-256.

| File | Content |
| --- | --- |
| `args.txt` | Build options. They turn the formats on, and keep the H.264, HEVC and AAC decoders of FFmpeg and OpenH264 out |
| `windows-decoders.patch` | Changes to Chromium: accept that combination of options, give every kind of AAC to Windows, and read raw `.aac` files, which the public builds leave out |
| `build.ps1` | Downloads the sources, applies both, builds, checks and packs |
| `check.py` | Fails when an engine contains an H.264 or AAC decoder of its own |

## Build

You need Windows 11, 32 GB of memory, 200 GB free on an SSD, Git, Python 3.11 or later, Visual Studio 2026 with **Desktop development with C++**, the MFC and ATL components, and the Windows 11 SDK 10.0.28000 with its **Debugging Tools**.

```powershell
.\engine\build.ps1 -Folder D:\cef
```

It takes several hours. The build runs at the lowest priority, so the PC stays usable. The last lines name the archive and its SHA-256.

## Change the version

1. Set `$branch` and `$commit` in `build.ps1`. The commit is in the name of the public build: `160.1.0+g2ac1e63` is commit `2ac1e63`.
2. Run the script. If the patch no longer applies, make the same changes by hand in `chromium\src\media` and `chromium\src\third_party\ffmpeg`, and save them with `git diff` in both. FFmpeg has its own repository: add `--src-prefix=a/third_party/ffmpeg/ --dst-prefix=b/third_party/ffmpeg/` there.
3. Follow [Update the engine](../docs/security-updates.md#update-the-engine).
