#!/bin/sh
# Make the pictures of the manual, the README and the website from the app
# itself, in English and Japanese. macOS only; needs ImageMagick (`magick`).
#
# Usage: scripts/pictures.sh
#
# The example `screenshots` opens the real window of the app without showing it
# and saves what it draws. This script cuts the published pictures out of that:
# docs/manual/screenshots/<language>/ and site/img/<language>/. Look at them
# before you commit: a change of the layout can move what a picture should show.
set -eu
cd "$(dirname "$0")/.."
work=$(mktemp -d "${TMPDIR:-/tmp}/pictures.XXXXXX")
trap 'rm -rf "$work"' EXIT
cargo build --locked -p aegis-workbench --example screenshots

for language in en ja; do
    from=$work/$language
    site=site/img/$language
    manual=docs/manual/screenshots/$language
    mkdir -p "$site" "$manual"
    # The report names the user of the computer; the demo's author stands in.
    USER="Aster Vale" target/debug/examples/screenshots "$from" "$language" light >/dev/null
    # cut <picture> <width>x<height>+<left>+<top> <width of the result> <file>
    cut() {
        magick "$from"/??-"$1".png -crop "$2" +repage -resize "$3x>" -strip \
            +dither -colors 255 -define png:compression-level=9 "PNG8:$4"
    }
    cut inspector-threat 2800x1800+0+0 1800 "$site/tree.png"
    cut inspector-threat 1540x1134+588+420 1000 "$site/tree-small.png"
    cut tree 1680x1036+1120+448 1600 "$site/explain.png"
    cut what-if 1600x763+560+217 1600 "$site/what-if.png"
    cut findings-report 1600x1050+560+217 1600 "$site/findings.png"
    cut report 1600x1050+560+217 1600 "$site/report.png"
    cut start 2800x3000+0+0 1400 "$manual/start.png"
    cut sample-overview 2800x1800+0+0 1400 "$manual/overview.png"
    cut sample-tree 2800x1800+0+0 1400 "$manual/attack-tree.png"
    cut guide-item 1600x770+560+217 1400 "$manual/item.png"
    cut guide-asset 2240x1411+560+146 1400 "$manual/asset.png"
    cut guide-risks 2216x905+560+217 1400 "$manual/risks.png"
done
echo "ok: pictures in docs/manual/screenshots and site/img"
