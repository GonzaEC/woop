#!/bin/sh
# Installs Woop for the current user, from the folder this script is in:
# the program in ~/.local/bin, its icon and its entry for the menu of
# applications. Run it again to update; ./install.sh --remove removes it.
set -eu
if [ "$(id -u)" = 0 ]; then
  echo "Run it as the user who will use Woop, not as root." >&2
  exit 1
fi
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
# The menu starts it by its full path, ~/.local/bin is not always looked in,
# quoted as the menu entries are: \ " ` $ escaped, then each \ doubled, and
# % doubled.
quoted=$(printf '%s' "$program" | sed -e 's/[\\"`$]/\\&/g' -e 's/\\/\\\\/g' -e 's/%/%%/g')
# Written beside it and moved over it: never through a link left there.
temporary=$(mktemp "$entry.XXXXXX")
while IFS= read -r line; do
  case $line in
  Exec=woop) printf 'Exec="%s"\n' "$quoted" ;;
  *) printf '%s\n' "$line" ;;
  esac
done < "$here/woop.desktop" > "$temporary"
chmod 644 "$temporary"
mv -f "$temporary" "$entry"
echo "Woop is installed in $program"
