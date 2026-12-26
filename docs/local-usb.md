# Share a OneLibrary USB between two CDJs

Leave a track playing on deck 1 while you browse the same drive for deck 2. With the USB connected to your Mac or Pi, CDJCompanion reads your rekordbox OneLibrary export and supplies each player with the track you choose.

## Set up once

1. Connect both players and the computer to the same Pro DJ Link network. Set the players to **1** and **2**. CDJCompanion needs **4** free to share the drive.
2. On **Mac**, choose **CDJCompanion → Local USB Support… → Open Installer**, approve installation and reopen the app. Repeat after updating. On **Raspberry Pi**, install the host package, add the desktop package for a local screen and check that the Pi can read the mounted drive.
3. In **MENU**, use **Automatic discovery** or choose the network interface connected to the CDJs. You can also use **Manual IP connections**.

[Installation guide](distribution.md) · [See the library browser](screenshots.md#browse)

## Browse and load

1. Attach your exported OneLibrary USB to the computer running CDJCompanion. Keep its exported folders intact.
2. Select the USB in BROWSE. If it is missing, check **MENU → USB / CDJ status** for an explanation.
3. Find a track, stop the destination player and press **CDJ1** or **CDJ2**. On extra-wide screens, use **LOAD1** or **LOAD2**.
4. If the CDJ has not found the source, press **LINK** and look for your USB's name. Follow CDJCompanion's loading message and check the player's selection before trying again.
5. Keep CDJCompanion running, the computer awake and the USB attached throughout playback.

The load action selects a track; playback and cueing remain on the CDJ. Check the cue position before playing.

## Audio transcoding for older CDJs

Say you’ve exported a FLAC track and want to play it on a CDJ-2000nexus. Tap the load button as usual. When **TRANSCODE NEEDED** appears, CDJCompanion can prepare a WAV or AIFF copy on the computer and show progress before loading. The same process works for supported Apple Lossless (ALAC) files.

Choose **Automatic** to preserve supported source quality or select a 16- or 24-bit WAV or AIFF output in [Audio transcoding settings](configuration.md#audio-transcoding). Compatible files play unchanged. Your export keeps its original music, artwork and analysis. **Cancel conversion** stops preparation without affecting a track already loaded on a CDJ.

Conversion depends on the [player and audio format](compatibility.md#players-and-media). It’s available only for the USB connected to the computer.

## Switching libraries

CDJCompanion can detect up to three attached libraries, but serves **one local library per connection session**. To switch libraries, refresh an export or change an already-loaded track's conversion format, stop both players and restart CDJCompanion. In Manual IP mode, disconnecting both players in CDJCompanion and reconnecting also resets the session.

## Things to keep in mind

- Attach the USB to the Mac/Pi running CDJCompanion, not to a device only viewing its web interface.
- Automatic discovery and Manual IP connections both support local USB loading. Discovery, monitoring and local serving share the same DJ Link sockets.
- Use OneLibrary exports with their original music and analysis folders. Missing or unsupported files cannot be loaded.
- A session supports up to 128 different requested selections. Use CDJCompanion to browse the full library; the CDJ's CDJCompanion source lists the tracks prepared in that session.
- Conversions are limited to 512 MiB per track, a 2 GiB session cache and two minutes of preparation. CDJCompanion reports an error if a limit is reached.

See [compatibility and operating limits](compatibility.md) for player and platform coverage.
