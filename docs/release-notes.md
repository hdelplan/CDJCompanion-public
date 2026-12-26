# CDJCompanion 0.6.0

Give your older CDJs a modern two-deck display. Plug a OneLibrary USB into a Mac or Raspberry Pi, browse your collection on a touchscreen and load either player. Keep your hands on the decks for cueing, beatmatching and playback.

## Choose your download

| Computer | Installer |
| --- | --- |
| Mac with Apple silicon | [ARM64 disk image](https://github.com/hdelplan/CDJCompanion-public/releases/download/v0.6.0/CDJCompanion-0.6.0-macos-arm64.dmg) |
| Mac with Intel processor | [Intel disk image](https://github.com/hdelplan/CDJCompanion-public/releases/download/v0.6.0/CDJCompanion-0.6.0-macos-x86_64.dmg) |
| Raspberry Pi desktop | [Host](https://github.com/hdelplan/CDJCompanion-public/releases/download/v0.6.0/cdjcompanion-host_0.6.0_arm64.deb) and [desktop](https://github.com/hdelplan/CDJCompanion-public/releases/download/v0.6.0/cdjcompanion_0.6.0_arm64.deb) |
| Raspberry Pi without a desktop | [Host only](https://github.com/hdelplan/CDJCompanion-public/releases/download/v0.6.0/cdjcompanion-host_0.6.0_arm64.deb) |

[Installation instructions](distribution.md) · [SHA-256 checksums](https://github.com/hdelplan/CDJCompanion-public/releases/download/v0.6.0/SHA256SUMS.txt)

## See the next phrase coming

Follow both tracks on stacked three-band waveforms. Use your beat grids and hot cues to line up the mix, then glance at the phrase strips to see how long you have before the breakdown. On a wide display, put the decks side by side with a reference waveform or beat phase meter above each track.

![Two decks with stacked waveforms, cue points, beat grids and colour-coded track arrangements](screenshots/cdj-status.png)

## Bring one USB for the whole set

Both players can share the same [OneLibrary drive](local-usb.md). Play supported FLAC and Apple Lossless (ALAC) tracks on a CDJ-2000nexus without converting your collection in advance. CDJCompanion prepares a WAV or AIFF copy on the computer when the deck needs it. The original files stay on your USB.

Search by title or comment, filter by key, tempo and My Tags, then hold a title to listen on the device you’re browsing with before loading a deck.

![Previewing Burnt Sienna from the collection with a waveform, comments and hot cues](screenshots/preview.png)

## Before and after the gig

- **Player profiles** let you save settings such as Auto Cue, jog mode and tempo range. Send a profile to a stopped original CDJ-2000nexus and check it on the player.
- **Automatic setlists** keep the running order as you play. Split at a changeover, remove the soundcheck and export text, CSV or PDF. Open a saved set as a playlist whenever you want to revisit it.

[Take the screen tour](screenshots.md) · [Check player and format support](compatibility.md) · [Manage profiles](cdj-configurations.md) · [Explore Set History](set-history.md)

*Screenshots use a fictional library and simulated decks.*

## Set up your booth

Connect the computer and decks to the same trusted Pro DJ Link network. Use player numbers **1** and **2**. Leave **4** free when sharing a USB from the computer.

- **Mac** requires macOS 13 or later. The app is ad-hoc signed and isn’t notarized by Apple. Install **Local USB Support** from the app menu for OneLibrary sharing.
- **Raspberry Pi 4 or 5** requires 64-bit Raspberry Pi OS Bookworm or later. Install the host and desktop packages for a dedicated screen, or just the host to use a browser on another device.

Keep the computer awake and CDJCompanion running while it supplies music. Stop both players before disconnecting the drive or restarting the app.
