#!/bin/sh
# Installs Woop for the current user, from the folder this script is in:
# the program in ~/.local/bin, its icon and its entry for the menu of
# applications. Run it again to update; ./install.sh --remove removes it.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
case $data in
/*) ;;
*) data=$HOME/.local/share ;;
esac
bin=$HOME/.local/bin
program=$bin/woop
icon=$data/icons/hicolor/512x512/apps/woop.png
entry=$data/applications/woop.desktop

if [ "${1:-}" = "--remove" ]; then
  rm -f "$program" "$icon" "$entry"
  echo "Woop was removed. Settings and remembered sessions stay."
  exit 0
fi

mkdir -p "$bin" "$(dirname "$icon")" "$(dirname "$entry")"
install -m 755 "$here/woop" "$program"
install -m 644 "$here/woop.png" "$icon"
# The menu starts it by its full path: ~/.local/bin is not always looked in.
sed "s|^Exec=woop$|Exec=$program|" "$here/woop.desktop" > "$entry"
chmod 644 "$entry"
echo "Woop is installed in $program"
