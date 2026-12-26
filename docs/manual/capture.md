# The pictures of the manual

The pictures in [en.md](en.md), [ja.md](ja.md), the [README](../../README.md)
and the [website](../../site/) are made from the app itself:

```sh
scripts/pictures.sh
```

The script needs a Mac and ImageMagick, and takes about half a minute. It opens
the real window of the app without showing it
(`crates/aegis-workbench/examples/screenshots.rs`), clicks through the start
screen, the sample and the demo in English and Japanese, and saves what the app
draws. No picture is drawn or changed by hand; the script only cuts and scales.

Run it when a screen in a picture has changed, and before every release. Look at
every picture before you commit it: a new layout can move what a picture should
show.

| File | View |
|---|---|
| `start.png` | The start screen with empty fields |
| `overview.png` | The built-in sample's **Overview** with the Explorer |
| `attack-tree.png` | The built-in sample's attack tree |
| `item.png` | The demo's item definition |
| `asset.png` | The demo's **Assets** with one asset in the Inspector |
| `risks.png` | The demo's **Risk treatment** |

The name on the pictures is the invented author of the demo. The script sets it,
because a report names the user of the computer.

`manual_links_and_screenshot_files` and `manual_screenshot_pngs` in
`crates/aegis-client/tests/manual_samples.rs` check that the pictures exist.
