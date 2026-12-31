# GlowTray

A Windows tray app for controlling a Bluetooth LED strip and Wi-Fi room lights from one console. Written in Rust for Windows x64.

![GlowTray console with a Bluetooth color wheel, brightness and effects, and nine Wi-Fi room modes](docs/screenshots/console.png)

[Download the latest Windows release](https://github.com/malikkamran/GlowTray/releases/latest) · [Browse all builds](https://github.com/malikkamran/GlowTray/actions)

## Install

Open **Releases** on GitHub and choose a download.

| Download | Use it for |
| --- | --- |
| **GlowTray-Setup.exe** | Install under Program Files with a Start menu shortcut, optional desktop shortcut and optional sign-in startup. |
| **GlowTray-Portable.zip** | Extract the whole folder, then run `GlowTray.exe`. Keep the `voice` folder beside it. |
| **GlowTray.exe** | Use the lighting controls on their own, or update the executable in an existing compatible installation. Voice requires the companion files. |
| **SHA256SUMS.txt** | Compare a file with the output of `Get-FileHash .\GlowTray-Setup.exe` in PowerShell. |

Exit GlowTray from the tray before upgrading. If you already have a scheduled task that launches it, keep a single sign-in entry. The installer offers optional startup and requires administrator access to write to Program Files. You can uninstall it through Windows **Installed apps**.

Left-click the tray icon to show the console. Right-click for quick controls and **Exit**. Closing the window hides it. Launch with `--tray` to start hidden.

## Connect your lights

### Bluetooth strip

The supported controller advertises as **BJ_LED** and uses the **EEA0** service and **EE01** write characteristic. Other strips can use different protocols. Power the strip and disconnect any phone app holding its Bluetooth connection.

1. Find the strip's Bluetooth address in a BLE scanner. Check the device name and service UUID.
2. Right-click the GlowTray icon and choose **Edit strip address…**.
3. Enter one address such as `12:34:56:78:90:AB`, save the file and select **Relink**. Pick a color to test it.

GlowTray reads `%LOCALAPPDATA%\GlowTray\strip.txt`. It retries pending commands and releases an idle connection after 20 seconds. If the strip stays busy, close other controllers and power-cycle the strip.

Drag the color wheel, click its center for a custom color or pick a preset. Screen sync samples the primary monitor. Music pulse follows the default playback volume. Solid color ends an effect.

### Room lights

GlowTray supports a local eWeLink switch with a lamp that cycles modes when power is briefly interrupted. The switch must support encrypted LAN control and use a private IPv4 address. **Only use mode cycling on a lighting circuit designed for repeated power switching.**

If you already use eWeLink Light Controller, GlowTray reads its existing settings. For a new setup, copy [the example](config/room.example.json) to `%APPDATA%\eWeLinkLightController\config.json`. Set your switch IP, device ID, device key, outlet and actual mode order. Keep credentials on your PC. Exit other switch controllers to avoid conflicting commands.

Click the room dial center to toggle power. Hover over a segment to preview its name, then click to select it. GlowTray estimates the current mode from past commands. Use **Reset white** to resynchronize after using the physical switch.

## Keyboard shortcuts

![GlowTray keyboard shortcut editor](docs/screenshots/keys.png)

| Default shortcut | Action |
| --- | --- |
| Ctrl + Alt + T | Show or hide the console |
| Ctrl + Alt + B | Toggle the strip |
| Ctrl + Alt + U / D | Raise or lower brightness |
| Ctrl + Alt + E | Next strip effect |
| Ctrl + Alt + L | Toggle room lights |
| Ctrl + Alt + N | Next room mode |
| Ctrl + Alt + W | Reset room lights to white |
| Ctrl + Alt + J | Hold to talk |

Use **Keyboard shortcuts** to reassign a letter or digit. Delete clears the binding. Select the voice shortcut separately in **Jarvis voice**. Existing room settings can override these defaults.

## Offline voice control

Say **“Hey Jarvis”**, wait for the tone, then speak. The console supports English, Urdu and mixed commands. Recognition depends on the microphone, speech and background noise.

| Say | Action |
| --- | --- |
| “LED strip ko blue kar do” | Set the strip to blue |
| “Kamre ki batti band kar do” | Turn the room lights off |
| “Strip brightness fifty percent” | Set strip brightness to 50% |
| “Both lights off” | Switch off both devices |

If a command fits either light, answer **room**, **strip** or **both** after the clarification tone. Acknowledgements report commands sent. Verify the physical light if a device has lost its connection.

![Blue listening animation on a secondary monitor](docs/screenshots/orb.png)

The reactor appears on a second extended monitor during an interaction. The primary display keeps keyboard focus. A single display works with audio alone.

**Microphone and privacy.** The full package starts listening locally for the wake phrase at each launch. Select **Push to talk only** or **Voice off** from the Jarvis menu for the current session. GlowTray processes commands locally using whisper.cpp. It keeps command audio in memory during normal recognition. Windows desktop microphone access is required. The app skips Steam's streaming microphone and prefers a USB microphone.

For diagnostics, open **Jarvis voice → Open live microphone test**. Watch the peak and wake score. Press Space to transcribe directly. The test window displays the transcript and leaves lighting actions disabled for voice commands. Esc closes the test.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Strip stays on Connecting | Check the address file and controller name. Disconnect your phone and select Relink. |
| Missing room controls | Check the JSON path, private IP, switch key and list of modes. |
| Wake score stays at zero | Check the input device in Jarvis voice, allow microphone access and test with Space. |
| No reactor | Use Extend in Windows display settings and activate voice control. |

## Build on Windows

Install [Rust with the MSVC toolchain](https://rustup.rs/), Visual Studio C++ Build Tools, the Windows SDK and PowerShell 7. Use [Inno Setup 6](https://jrsoftware.org/isinfo.php) for the installer.

```powershell
cargo test --locked --release
cargo build --locked --release
pwsh -File ./package.ps1
```

Cargo produces `target/release/glowtray.exe`. The package script checks the downloaded Whisper runtime and model against pinned SHA-256 hashes and writes the executable, portable archive, installer and checksums to `dist/`. Use `-Compiler 'C:\path\to\ISCC.exe'` for a custom compiler path. Use `-Offline` with populated caches.

## Releases

The [Windows workflow](.github/workflows/release.yml) tests pushes and pull requests on Windows x64. Pushing a tag matching the Cargo version, such as `v1.2.0`, builds and publishes a GitHub Release. See [publishing instructions](docs/RELEASING.md).

## Bundled components

Read the [voice notices](voice-assets/NOTICES.txt) and [ONNX Runtime license](voice-assets/ONNX-LICENSE.txt). The pretrained openWakeWord models use [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/), which limits commercial use. Check each component’s terms before redistributing a build.
