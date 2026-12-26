# Test: A566 automatic mixer

## Automated test

From a clone of this repository alone: `node test/run.mjs` (it fetches the shell that
[module-interface.json](module-interface.json) names and writes `test/results/`; the guide is "Test a module" in the XTM's
[docs/SDK.md](https://github.com/WardBeckSystems/XTM.WBSps.ca/blob/main/docs/SDK.md#test-a-module)).

Run this command in the XTM ([XTM.WBSps.ca](https://github.com/WardBeckSystems/XTM.WBSps.ca), where this repo is a
submodule):

```sh
node tools/module-test.mjs A566.WBSps.ca
```

The command uses [test/module-test.json](test/module-test.json). It checks these items:

| Check | What it checks |
|---|---|
| Links | Each link in the Markdown and HTML files of this repo goes to a file that git tracks, and each `#anchor` goes to a heading |
| `cargo test -p wbs-a566` | The mixer: one talker gets the mix (NOM 1), two equal talkers get −6 dB each (NOM 2), WEIGHT, LAST MIC HOLD and even shares in silence, MAN and OFF, DIALOG and FOCUS against a steady hum, the groups, the bus assigns and the ducker. GATED mode. The pilot tones. The modes of MUTE and AUTO. The devices list (8 inputs, 4 buses). Each parameter reads a value and its write body is valid. |
| Golden files (part of `cargo test -p wbs-a566`) | The automixer of five fixed setups: two talkers, four talkers, the ducker, LAST MIC HOLD on and off (a fresh mixer each run, in 256-frame blocks). An impulse and a 1 kHz staircase (−60 … 0 dBFS) go in; the first samples, the third-octave bands, the energy, the tail and the level of each step are compared with `rust/tests/golden/` (samples ±1e-4, levels ±0.1 dB). After a meant change of the sound: `WBS_GOLDEN_BLESS=1 cargo test -p wbs-a566 --test golden`, then commit the files. |
| The XTM, headless, on the A566 view | Min. 9 modules with the models D4N and D4N-F. No part goes out of its module. No script error. |
| The XTM, headless, with `--golden` | Each view above, with the Tap blocked in the page: the model, the number of keys, the lit keys and the dot-matrix text of each module, compared with `test/golden/<view>.json`. After a meant change of the face: `node tools/module-test.mjs A566.WBSps.ca --no-rust --no-api --bless`, then commit the files. |
| `GET /api/a566` (only when the Tap answers on :8467) | A 200 JSON reply with the keys `channels`, `buses`, `hold`, `nom` |

Exit 0: each check passed or was skipped. A failure shows the reason below the summary table. The screenshot is in
the scratch folder.

## Test by hand

Start the Audio Tap (`http://localhost:8467`) and open the XTM.

1. Open MIX → AUTOMIXER. Select a source on the input selector of each module.
2. Talk into one input. Make sure that its DIALOG lamp comes on and its REDUCTION is near 0, and that the other inputs
   go down. The gains add up to one open microphone.
3. Turn WEIGHT up on one input. Make sure that it gets more of the gain. FOCUS filters its side chain to the voice band.
4. Put an input in GROUP X (`POST /api/a566 {"ch": n, "group": "X"}`). Make sure that it goes down while a person
   talks. Groups A, B and C mix apart.
5. Push CH ON (off): make sure that the input is silent. Push AUTO (out): make sure that the input goes straight
   through, out of the automix. BUS 1 … 4 assign it to `wbs-a566-bus1 … 4`.

Last test by hand: not recorded.

## Links

[.github/workflows/links.yml](.github/workflows/links.yml) checks each Markdown link on each push, each pull request
and each week (two at a time; a 429 counts as a pass). To check the links to other sites, add `--external` to the
command above.

## Test this repository alone

A clone of this repository is enough: the shared crates come from git. On Linux, first install `libasound2-dev libudev-dev pkg-config`.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```
