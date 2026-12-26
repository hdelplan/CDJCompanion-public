# Follow the jog wheel over USB

On an original CDJ-2000nexus, a USB cable lets CDJCompanion follow the playhead as you nudge a paused track or move through a loop. It works on either deck, including the one that isn’t tempo master.

You can [play from a OneLibrary USB](local-usb.md) over Pro DJ Link with no position cables attached.

## Connect the players

1. Check that each player is an original **CDJ-2000nexus** running firmware **1.30 or 1.44**. USB tracking has been tested on Raspberry Pi. Mac testing with physical players is still pending.
2. Keep **Pro DJ Link** connected. CDJCompanion uses it to identify the tracks and read the tempo, beat grids and library details.
3. Run a USB cable from each player to the Mac or Pi running CDJCompanion. If you use a tablet as a second screen, the cables still go to the computer.
4. Open CDJCompanion. Tracking starts automatically for supported players. Check the indicator next to **i** on each waveform to see whether that deck is using USB or Pro DJ Link.

The USB cables carry position information. Your music can stay on the player’s drive. **Local USB Support** on Mac is for a separate job, [sharing music from a drive connected to the computer](local-usb.md).

## If a deck stays on Pro DJ Link

Open **MENU → Host, local USB & Network**. If tracking is paused, select **Resume USB tracking**. If CDJCompanion needs help matching cables to decks, open **Cable setup and diagnostics** and follow the prompts. You can also choose **Pause USB tracking** to return to network tracking.

When USB position data drops out, Pro DJ Link keeps the display running. Use the CDJ display and headphones for fine cue adjustments. If you need to restart CDJCompanion, first stop any deck playing music from the computer’s drive.

[Check the network connection](distribution.md#network-access) · [Release notes](release-notes.md)
