# Check your booth setup

Start with two CDJs on the same Pro DJ Link network as your Mac or Raspberry Pi. Use player numbers **1** and **2** for loading. Choose how you want to connect your music and screen.

| What you want to do | What you need |
| --- | --- |
| Mix with two waveforms | A rekordbox export with analysis for the tracks. Phrase labels and hot cues appear when included in the export. |
| Play from one OneLibrary USB | Connect the drive to the computer and leave player number **4** free. On Mac, install **Local USB Support**. |
| Play a FLAC file on a CDJ-2000nexus | Load it from the computer’s OneLibrary drive so the app can prepare a WAV or AIFF copy. |
| Browse a USB plugged into a CDJ | A traditional rekordbox export and tracks the deck can decode directly. |
| Apply saved player profiles | An original CDJ-2000nexus with playback stopped. |
| Follow the jog wheel over USB | An original CDJ-2000nexus on firmware 1.30 or 1.44 and a USB cable per player alongside Pro DJ Link. |

The original **CDJ-2000nexus** and the **CDJ-2000NXS2** are different models. USB position tracking has been tested with physical decks on Raspberry Pi. Physical testing on Mac is pending.

## Cueing on a paused deck

Without USB tracking, the waveform can move in steps or miss a small jog adjustment when the paused deck isn’t tempo master. Use the CDJ display and your headphones to set the cue. Temporarily making that deck tempo master can help. Switch back when you’re ready to mix.

## Platforms

| Platform | Package baseline | Validation status |
| --- | --- | --- |
| Apple Silicon Mac | macOS 13+, ARM64 | Application startup, native window and host smoke checks exercised on a development Mac; minimum-OS coverage incomplete |
| Intel Mac | macOS 13+, x86-64 | Native CI build and host smoke checks; physical Intel/minimum-OS coverage incomplete |
| Raspberry Pi 4 / 5 | Raspberry Pi OS Bookworm 64-bit; Desktop for native UI, Lite for host-only use | ARM64 Bookworm build, headless runtime, local USB loading, browser/kiosk operation and CDJ-2000nexus sessions exercised on one Pi; broader hardware coverage incomplete |
| LAN clients | A current Safari, Chrome, Firefox or Edge browser | Automatic sizing and resolution presets; browser/device coverage incomplete |

A successful build does not certify USB discovery, network operation, touch performance or sustained playback on every device. The release workflow runs application checks and host smoke tests before publishing installers; its logs are available in [GitHub Actions](https://github.com/hdelplan/CDJCompanion-public/actions).

Mac packages are ad-hoc signed and not notarized. Windows, 32-bit Pi OS and operating systems older than these baselines do not have installers in this repository.

## Players and media

### Which files can I play?

CDJCompanion checks **MP3, AAC, WAV, AIFF, FLAC and ALAC** against the destination player. The file’s encoding, sample rate and bit depth matter as well as its extension.

| Where the music lives | What happens when you load a track |
| --- | --- |
| [OneLibrary USB on the Mac or Pi](local-usb.md) | Compatible tracks play in their original format. For supported files the player can’t decode, the computer prepares 16- or 24-bit PCM WAV or AIFF at 44.1 or 48 kHz. |
| Traditional rekordbox USB on a linked CDJ | The player reads the original file. Conversion is unavailable. |

The app includes format checks and conversion rules for **CDJ-2000**, **CDJ-2000nexus**, **CDJ-2000NXS2**, **CDJ-3000** and **XDJ-1000MK2**. These rules cover audio compatibility only. Hardware testing varies by model. Conversion requires a recognized player and a file the computer can decode within the [conversion limits](local-usb.md#things-to-keep-in-mind).

### What happens on the players?

- **Loading** requires a stopped deck and a current connection. A playing, looping, busy or disconnected deck blocks the request. Confirmation means the player reports the selection. Check the cue and start playback on the CDJ. The app never automatically retries a load.
- **Display** depends on the exported analysis. Three-band waveforms need three-band data. Time derived from the beat grid and some loop positions are estimates. Use the player for fine adjustments when scratching.
- **Player profiles** can be sent to the original CDJ-2000nexus. Hardware tests confirmed brightness changes on manual send and reconnect. Check each setting on the player, as other options have limited hardware coverage.

Automatic discovery and Manual IP connections both support OneLibrary sharing. CDJCompanion uses player number **4** for one local library per connection session, retaining the export’s track IDs and compatible audio paths.

## Network, storage and history

Any device that can reach the CDJCompanion HTTP port has access to its controls and history. Local-network access has no accounts, password or pairing. Keep it on a trusted LAN; internet-facing deployment is not supported. Client isolation, a firewall or VPN routing may prevent connections.

The host must stay awake and running while serving local audio or recording a set. One host process owns the CDJ network session and data directory. USBs must be mounted and readable by that host user; CDJCompanion does not mount drives or write changes back to them.

Set history records reported CDJ playback, not mixer audibility. Tracks qualify after more than 45 seconds of continuous normal playback or active looping. Import requires dated, complete exported histories. Local OneLibrary history decoding is not available. PDF exports use rendered text and are printable, but their text is not selectable. Browser file sharing depends on browser support; downloading remains available.
