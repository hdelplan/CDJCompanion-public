# CDJCompanion 0.6.0

CDJCompanion 0.6.0 puts both decks, your rekordbox library and your set history on one screen. The main changes are smoother scrolling and more precise USB position tracking on the original **CDJ-2000nexus**.

## Choose your download

| Computer | Installer |
| --- | --- |
| Mac with Apple silicon | [ARM64 disk image](https://github.com/hdelplan/CDJCompanion-public/releases/download/v0.6.0/CDJCompanion-0.6.0-macos-arm64.dmg) |
| Mac with Intel processor | [Intel disk image](https://github.com/hdelplan/CDJCompanion-public/releases/download/v0.6.0/CDJCompanion-0.6.0-macos-x86_64.dmg) |
| Raspberry Pi desktop | [Host](https://github.com/hdelplan/CDJCompanion-public/releases/download/v0.6.0/cdjcompanion-host_0.6.0_arm64.deb) and [desktop](https://github.com/hdelplan/CDJCompanion-public/releases/download/v0.6.0/cdjcompanion_0.6.0_arm64.deb) |
| Raspberry Pi without a desktop | [Host only](https://github.com/hdelplan/CDJCompanion-public/releases/download/v0.6.0/cdjcompanion-host_0.6.0_arm64.deb) |

[Installation instructions](distribution.md) · [SHA-256 checksums](https://github.com/hdelplan/CDJCompanion-public/releases/download/v0.6.0/SHA256SUMS.txt)

## Follow the jog wheel on either deck

Connect each player to the computer with a USB cable and keep Pro DJ Link connected. With firmware **1.30 or 1.44**, the waveform follows small jog adjustments and loops even when the other deck is tempo master. If the cable disconnects, CDJCompanion falls back to Pro DJ Link. You can keep your music on the same drive you normally use.

[Set up USB tracking](usb-position.md) · [See the deck layouts](screenshots.md)

## What else is included in 0.6.0?

- **CDJ STATUS** shows both scrolling waveforms, beat grids, hot cues and phrase changes when available in your export. Stack the decks or compare them side by side on a wide screen.
- **BROWSE** lets you filter by BPM, key and My Tags, preview a track through your browser and load it onto a stopped deck.
- **USB library sharing** lets both players use one OneLibrary drive on the Mac or Pi. CDJCompanion can convert supported files for older decks. This works independently of USB position tracking.
- **SET HISTORY** remembers what you played. Trim the tracklist, export it as text, CSV or PDF, or use it as a playlist next time.
- **MENU** lets you tailor the display and save player settings for the CDJ-2000nexus. If a load fails, CDJCompanion saves a report to help you troubleshoot.

## Before updating

CDJCompanion uses a new application name and separate settings. If you use OneLibraryCompanion, quit it and disable its automatic startup before starting CDJCompanion. Both applications use the same network ports.

Stop both decks if they’re playing music from the computer’s USB drive. Restarting CDJCompanion interrupts that connection and you may need to reload the tracks.

- **Mac** — Choose Apple Silicon or Intel for macOS 13 or later. The app is ad-hoc signed and isn’t notarized. Reinstall **Local USB Support** after updating if you play from a drive connected to the Mac.
- **Raspberry Pi** — Use 64-bit Raspberry Pi OS Bookworm or later. Install both packages for the desktop app, or just the host package if you use a browser on another screen.

[Installation guide](distribution.md) · [Supported gear and limitations](compatibility.md)
