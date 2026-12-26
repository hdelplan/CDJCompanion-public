#!/bin/sh
set -eu
if [ "$(/usr/bin/id -u)" != 0 ]; then exec /usr/bin/sudo /bin/sh "$0"; fi
printf '%s\n' 'Removing CDJCompanion local USB networking. Quit CDJCompanion before using this command.'
/bin/launchctl bootout system/org.cdjcompanion.networking 2>/dev/null || true
/bin/rm -f /Library/LaunchDaemons/org.cdjcompanion.networking.plist /Library/PrivilegedHelperTools/org.cdjcompanion.networking '/Library/Application Support/CDJCompanion/Networking/host.cdhash'
/bin/rmdir '/Library/Application Support/CDJCompanion/Networking' 2>/dev/null || true
printf '%s\n' 'Networking component removed. Your application, music and saved sets were retained.'
