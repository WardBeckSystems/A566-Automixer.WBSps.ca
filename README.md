# A566: the automatic microphone mixer

A566.WBSps.ca holds the A566 bucket of the Ward-Beck XTM: an automatic microphone mixer with eight modules, **HOST**,
**SIDEKICK**, **GUEST 1 … 4** and **REMOTE 1 · 2**. Each module takes one MXL flow.

- The XTM shows the bucket under the footer's **MIX** drop-up (MIXERS → A566).
- The Ward-Beck Audio Tap runs the mixer (`/api/a566`, crate `wbs-a566`). It transmits the four buses
  `wbs-a566-bus1 … 4`.
- The user asked for it (user, 2026-12-07: "a new rack called A566, an automatic multi-mic audio input for mixing
  automatically").

## Gain sharing

The mixer uses the Dugan topology:

- The program path is clean: input → VCA → bus.
- A side chain weights each input (WEIGHT), filters it to the voice band (FOCUS) and finds its level Lᵢ.
- Each VCA gets gᵢ = wᵢLᵢ / ΣwL in its group. The gains always add up to one: the same as one open microphone,
  for all numbers of talkers.
- In digital silence (below −80 dBFS), LAST MIC HOLD keeps the gains of the last talker. With HOLD off, the gains
  share out evenly.

GATED is the other way to mix, set for a whole group with the key GATE. Each microphone then opens and closes clearly, as
for a panel or a press conference. Every gain goes down by 1/√NOM, so two open microphones are no louder than one.

## Controls

| Control | What it does |
|---|---|
| Input selector | The MXL flow of the module (the first channel). The buses of the bucket are not in the list. |
| DIALOG | A green lamp: a person talks into the input (the voice band is 9 dB above the noise floor of the input). |
| GATE | An amber key for the whole group. Lit: GATED, each microphone opens and closes on its own gate (9 dB over its noise floor), a closed one sits at −15 dB, and the last one stays open. Out: gain sharing. A ducker (group X) has no GATE. |
| Input bar and REDUCTION | The level of the input (green), and how much the automixer has it down (amber, from the top, 0 … 30 dB). |
| WEIGHT | −20 … +10 dB: how much the input pulls the mix to itself. Double-click: 0 dB. |
| DUCK | In the place of WEIGHT on a ducker (group X): −40 … 0 dB, how much the bed goes down while a person talks. Double-click: −15 dB. |
| FOCUS | 0 … 100 %: what the automixer hears, the whole band (0) … only the voice band (100). Double-click: 50 %. |
| 1 2 3 4 | WINK keys: the mix assigns to BUS 1 … 4. |
| CH ON | Lit: the channel is on. Out: the channel is off the mix (MUTE). |
| AUTO | In: the input is in the automix. Out: removed from the automix, straight through at unity. |
| Name | Masking tape: click it to type a name (max. 16 characters). |

The GROUP (A · B · C automixers, X a ducker) is not on the face. The TAP keeps it, and the API and the parameters
set it.

Without the Tap, the bucket is dim and the controls do nothing.

## API

```
GET  /api/a566   {channels: [{ch, name, flow, label, sens_db, weight_db, focus, mute, auto, group, duck_db,
                  buses: [bool ×4], dialog, dbfs, gain_db}] ×8, hold, nom: {A, B, C}, gated: {A, B, C}, gate_off_db,
                  buses: [{flow, out_db, dbfs}] ×4, error}
POST /api/a566   {"ch": 1…8, "flow"?, "sens_db"?, "weight_db"?, "focus"?, "mute"?, "auto"?, "group"?, "duck_db"?, "buses"?}
POST /api/a566   {"bus": 1…4, "out_db": -80…10}
POST /api/a566   {"hold": true|false}
POST /api/a566   {"gated": {"A": true|false, …}}
POST /api/a566   {"gate_off_db": -80…0}
```

| Field | Values |
|---|---|
| `sens_db` | SENSITIVITY, −20 … +20 dB |
| `weight_db` | WEIGHT, −20 … +10 dB |
| `focus` | FOCUS, 0 … 1 |
| `group` | `A`, `B`, `C` or `X` |
| `duck_db` | DUCK, −40 … 0 dB |
| `buses` | `[bool ×4]`, or `{"n": bool}` for BUS n only |
| `gated` | For each group A, B, C: GATED (true) or gain sharing (false) |
| `gate_off_db` | How far down a closed microphone is when GATED, −80 … 0 dB (default −15) |
| `out_db` | The OUTPUT of a bus, −80 (OFF) … +10 dB |
| `nom` | The number of open microphones that the mix of each group is equal to: 1 / Σ share² |

The Tap keeps the settings in `a566.json` beside its log. The parameters `a566/<n>/…`, `a566/<n>/bus/<k>`,
`a566/bus/<k>/level` and `a566/hold` give the same settings to IS-07, IS-12, the API card and LOGIC.

## Reuse it

- **In another program:** use the crate `wbs-a566`. `AutoMix` is the mixer alone, with no flows, files or threads. The
  top of [rust/src/lib.rs](rust/src/lib.rs) has an example that runs as a test. The crate builds in the workspace of the
  [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap).
- **From a control system:** use the API above, or the same settings as parameters.
- **On the next bucket:** pick `wbs-a566-bus1 … 4` on any input selector.

## Files

| File | Job |
|---|---|
| `rust/src/lib.rs` | The state of the rack, `GET`/`POST /api/a566`, the devices list and the start |
| `rust/src/automix.rs` | The mixer: gain sharing, DIALOG, FOCUS, the ducker and the bus assigns |
| `rust/src/worker.rs` | The worker thread: it reads the inputs and writes the four bus flows |
| `rust/src/store.rs` | The settings in `a566.json` |
| `rust/src/plugin.rs` | The plugin for the Tap host: the route, the signal path and the parameters |
| `rust/build.rs` | Writes the endpoint catalogue of the plugin |
| `web/index.ts` | The face: the rack of eight modules, its clicks, its knobs and the paint of the lamps and bars |
| `web/a566-module.ts` | The HTML of one A566 module |
| `web/a566.ts` | The state of the face: the poll of `GET /api/a566` and the `POST`s |
| `web/a566.css` | The styles of the face |
| `web/auto-dark.svg`, `web/auto-lit.svg` | The art of the AUTO button |
| `module.json` | The card of each face: what it does, its engine and its steps. The board behind the model number and the checks read it |
| `test/module-test.json` | The checks for `tools/module-test.mjs` (see [TEST.md](TEST.md)) |
| `test/golden/` | The snapshots of the face for `tools/module-test.mjs --golden` (one file per view) |
| `rust/tests/golden.rs` | The golden-file test of the sound (see [TEST.md](TEST.md)) |
| `rust/tests/golden/` | The stored responses of `golden.rs` (one file per case) |

The XTM mounts `web/` as `A566.WBSps.ca/`, and the Tap mounts the repo as `modules/A566.WBSps.ca/`. The face imports
the Elma knob through the XTM shell (`src/modules/elma-knob.ts`), not from WebRouter.

## Licence

Licensed under the Apache License 2.0 (see LICENSE and NOTICE). © 2016 Tony Kuzub, contributor and maintainer.
Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
