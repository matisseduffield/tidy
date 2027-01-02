#!/bin/bash
# try.sh <.deb>: installs it, starts it on a screen that nobody sees, and looks whether it stays and its window comes.
# It installs things, so only on a machine for tests.
set -euo pipefail
sudo=$(command -v sudo || true)
$sudo apt-get update -q
$sudo env DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends "$(realpath "$1")" dbus libgl1-mesa-dri x11-utils xauth xvfb
test "$(/usr/lib/taskbar-apps/tidy --version)" = "Tidy $(dpkg-query -f '${Version}' -W taskbar-tidy)"
# The part that puts new versions in place turns away what nobody signed.
test "$(printf '5\nnever' | $sudo /usr/lib/taskbar-apps/renew-tidy)" = "no It isn’t signed by us"
export HOME="$(mktemp -d)" XDG_RUNTIME_DIR="$(mktemp -d)" LIBGL_ALWAYS_SOFTWARE=1
unset XDG_CONFIG_HOME XDG_DATA_HOME
dbus-run-session -- xvfb-run -a -s "-screen 0 1600x900x24" bash -euc '
  /usr/lib/taskbar-apps/tidy & app=$!
  shown() {
    for _ in $(seq 8); do
      sleep 1
      for window in $(xwininfo -root -tree | grep "\"Tidy\"" | grep -o "0x[0-9a-f]*" || true); do
        # One that is closed waits far off the screen.
        if about=$(xwininfo -id "$window") && grep -q IsViewable <<< "$about" && ! grep -q -- "-10000" <<< "$about"; then echo "Tidy is there: $(grep -- -geometry <<< "$about")"; return 0; fi
      done
    done
    return 1
  }
  # Without a bar it may open by itself. Started once more, the one that runs opens its popup, or closes it.
  for _ in 1 2 3; do
    if shown; then kill -0 $app; kill $app; exit 0; fi
    kill -0 $app
    timeout 20 /usr/lib/taskbar-apps/tidy
  done
  echo "No window came"; xwininfo -root -tree; exit 1
'
