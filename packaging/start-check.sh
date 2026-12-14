#!/usr/bin/env bash
# Opens a comic with the packed program and checks that it still runs after 20 seconds.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
cp docs/media/panels.gif "$work/page1.gif"
cp docs/media/cover.gif "$work/page2.gif"
(cd "$work" && zip -q comic.cbz page1.gif page2.gif)
program=$(find target/publish -type f -name paneltrail | head -1)

"$program" "$work/comic.cbz" &
pid=$!
sleep 20
if ! kill -0 $pid; then echo "Paneltrail ended by itself" >&2; exit 1; fi
if command -v import > /dev/null; then
    import -window root target/start.png
    colors=$(identify -format %k target/start.png)
    echo "The picture of the screen has $colors colors"
    if [ "$colors" -lt 50 ]; then echo "Nothing was drawn" >&2; exit 1; fi
fi
kill $pid
