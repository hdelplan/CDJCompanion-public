# <img src="packaging/cdjcompanion-128.png" width="48" alt="" align="absmiddle"> CDJCompanion

**A modern touchscreen for your older CDJs.** See both decks in one view, play FLAC and ALAC from a single OneLibrary USB and get an automatic setlist at the end of the night. CDJCompanion runs on a Mac or Raspberry Pi alongside your Pioneer CDJs. You cue, jog and play on the decks.

[**Download for Mac or Raspberry Pi**](https://github.com/hdelplan/CDJCompanion-public/releases/tag/v0.6.0) · [Take the screen tour](docs/screenshots.md) · [Check your gear](docs/compatibility.md) · [Installation](docs/distribution.md)

![Two decks side by side, each with a scrolling waveform, a reference from the opposite deck and a full track overview](docs/screenshots/reference.png)

*Two bars to hot cue C on deck 1. Deck 2 is waiting at A. Both tracks are at 120 BPM.*

## See where the mix is going

Stack the three-band waveforms to line up the beats. The full track overviews help you spot the next breakdown or the start of the outro. Pinch to zoom in, tap the timer to check how much time you have left, or pull up your rekordbox comments while you mix.

On a wide screen above the mixer, put each waveform over its own deck. Tap the strip above it to switch between the other deck’s waveform and a beat phase meter. [Compare the layouts](docs/screenshots.md#follow-the-mix).

## Play both decks from a single OneLibrary USB

Plug your rekordbox OneLibrary drive into the Mac or Pi. Both CDJs can load different tracks from that drive over Pro DJ Link, even on players that can’t read a OneLibrary export themselves.

**Playing a FLAC or Apple Lossless (ALAC) track on a CDJ-2000nexus?** Choose it as usual. When the deck needs a different format, CDJCompanion prepares a compatible WAV or AIFF copy on the computer as you load it. Your originals stay untouched. [See supported formats and players](docs/compatibility.md#players-and-media).

![OneLibrary collection showing artwork, keys, BPM, ratings, played tracks and a load button for each deck](docs/screenshots/browse.png)

## Find the next track by ear

Filter a playlist by BPM, key, genre or My Tags. Green titles tell you what’s playing and what you’ve already played. Hold a title to preview it on the device you’re browsing with, then tap the waveform to audition the outro. Load your choice onto the free deck and set the cue on the CDJ.

You can also browse a traditional rekordbox USB plugged into a linked CDJ. For [automatic format conversion](docs/local-usb.md), use the drive connected to the Mac or Pi.

## Bring your settings to the booth

Save profiles for different gigs or DJs. On the original **CDJ-2000nexus**, apply your preferred jog mode, Auto Cue, tempo range and display settings to each stopped deck. Check the settings on the player before you start. [Manage player profiles](docs/cdj-configurations.md).

## Leave with a setlist

CDJCompanion automatically logs tracks as you play. Split the set at a handover, trim the soundcheck and add the venue. Export the running order as **text, CSV or PDF**, or open a favourite set as a playlist for your next gig.

![Terrace sunset, a saved 14-track set with artwork, venue, notes and export controls](docs/screenshots/set-history.png)

A track counts after more than 45 seconds of continuous playback or looping. [Set History](docs/set-history.md) follows deck playback and has no view of the mixer faders. It saves track details without recording audio.

## Connect your decks

1. [Install CDJCompanion](docs/distribution.md) on a **Mac** running macOS 13 or later, or a **Raspberry Pi 4 or 5** running 64-bit Raspberry Pi OS Bookworm or later.
2. Connect the computer and both players to the same trusted Pro DJ Link network. Set the decks to **1** and **2**. For [OneLibrary sharing](docs/local-usb.md), leave **4** free and install **Local USB Support** if you’re on Mac.
3. Open **BROWSE**, choose your drive and tap **CDJ1** or **CDJ2** for a stopped deck. On extra-wide screens, use **LOAD1** or **LOAD2**. Check the cue and press PLAY on the CDJ. Keep the computer awake and the drive connected.

For a second screen, open the address in **MENU** on a tablet or laptop on the same network. A [Pi can run without a monitor](docs/distribution.md#raspberry-pi-headless).

[Customize your screen](docs/configuration.md) · [Connect USB position cables](docs/usb-position.md) · [Explore nine screenshots](docs/screenshots.md)

*Screenshots show the app with a fictional library and simulated deck activity.*

## Project

[Build from source](docs/development.md) · [Architecture](docs/architecture.md) · [Hardware tests](docs/hardware-testing.md) · [License](LICENSE) · [Acknowledgments](THIRD_PARTY_NOTICES.md) · [Source credits](third-party-licenses/SOURCE-CREDITS.md)

CDJCompanion is an independent GPL-3.0-only project and is unaffiliated with Pioneer DJ, AlphaTheta and rekordbox.
