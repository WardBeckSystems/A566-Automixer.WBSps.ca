# D4N (repository A566): the automatic microphone mixer

<!-- made:blocks -->
## Block diagrams

Solid lines: audio or data. Dotted lines: side chain or control. What each block does: [BLOCKS.md](BLOCKS.md).

### D4N Automatic Microphone Mixer

```mermaid
flowchart LR
    D4N__input(["INPUTS 1-8"])
    D4N__sense[/"SENSITIVITY"\]
    D4N__input_meter>"INPUT METER"]
    D4N__band["VOICE BAND"]
    D4N__focus["FOCUS"]
    D4N__level>"LEVEL DETECTOR"]
    D4N__voice>"DIALOG DETECTOR"]
    D4N__weight[["WEIGHT"]]
    D4N__share["GAIN SHARING"]
    D4N__gate["GATED MODE"]
    D4N__ducker["DUCKER"]
    D4N__mode{{"AUTO / MUTE"}}
    D4N__gain[/"AUTOMIX GAIN"\]
    D4N__assign(("BUS ASSIGN"))
    D4N__master[/"BUS LEVEL"\]
    D4N__bus_meter>"BUS METERS"]
    D4N__output(["BUS 1-4 OUT"])
    D4N__pilot(["PILOT TONES"])
    D4N__pilot_out(["PILOTS 1-8 OUT"])
    D4N__input --> D4N__sense
    D4N__sense --> D4N__gain
    D4N__gain --> D4N__assign
    D4N__assign --> D4N__master
    D4N__master --> D4N__output
    D4N__sense --> D4N__input_meter
    D4N__sense --> D4N__band
    D4N__sense --> D4N__focus
    D4N__band --> D4N__focus
    D4N__focus --> D4N__level
    D4N__band --> D4N__voice
    D4N__master --> D4N__bus_meter
    D4N__level -.-> D4N__share
    D4N__weight -.-> D4N__share
    D4N__voice -.-> D4N__gate
    D4N__voice -.-> D4N__ducker
    D4N__share -.-> D4N__mode
    D4N__gate -.-> D4N__mode
    D4N__ducker -.-> D4N__mode
    D4N__mode -.-> D4N__gain
    D4N__gain -.-> D4N__pilot
    D4N__pilot --> D4N__pilot_out
```

### D4N-F Automatic Mixer Focus Meter

```mermaid
flowchart LR
    D4N_F__shares>"AUTOMIX GAINS"]
    D4N__gain -.-> D4N_F__shares
    D4N__gain["D4N · AUTOMIX GAIN"]:::outside
    classDef outside stroke-dasharray: 4 4
```

<!-- /made:blocks -->

<!-- made:top -->
| Module | What it does | Live module | Archive document | Core code |
|---|---|---|---|---|
| **D4N Automatic Microphone Mixer** | OPENS THE MIC OF WHO TALKS | [#a566](https://xtm.wbsps.ca/#a566) | new module | [wbs-a566](https://github.com/WardBeckSystems/A566-Automixer.WBSps.ca/tree/main/rust/src) |
| **D4N-F Automatic Mixer Focus Meter** | SHOWS WHO HAS THE MIX NOW | [#a566](https://xtm.wbsps.ca/#a566) | new module | [wbs-a566](https://github.com/WardBeckSystems/A566-Automixer.WBSps.ca/tree/main/rust/src) |
<!-- /made:top -->

A566.WBSps.ca holds the D4N bucket of the Ward-Beck XTM: an automatic microphone mixer with eight modules, **HOST**,
**SIDEKICK**, **GUEST 1 … 4** and **REMOTE 1 · 2**. Each module takes one MXL (Media eXchange Layer) flow. The D4N-F
focus meter beside them shows who has the mix. The crate, the flows, the API path and the settings keep the name `a566`.

- The XTM shows the bucket under the footer's **MIX** drop-up (MIX → AUTOMIXER).
- The Ward-Beck Audio Tap runs the mixer (`/api/a566`, crate `wbs-a566`). It transmits the four buses
  `wbs-a566-bus1 … 4`.
- It also transmits eight pilot tones, `wbs-a566-pilot1 … 8`: a 1 kHz sine for each input. Its level follows the
  gain of that input (gain 1 = −18 dBFS; no input or channel off = silence).
- The user asked for it (user, 2026-12-07: "a new rack called A566, an automatic multi-mic audio input for mixing
  automatically").

## Manual

<!-- made:manual -->
The same manual is in the console: put the pointer on the module and press **?**.

### D4N Automatic Microphone Mixer

#### What it is for

The D4N mixes up to eight open microphones by itself. Use it for a talk show or a panel: it opens the microphone of the person who talks and holds the others down.

#### How it works

Each module is one input. The eight inputs share the gain of one microphone: one talker gets it all, and two equal talkers get 6 dB less each. In a silence, the last talker keeps it. The Audio Tap mixes the first channel of each flow at 48 kHz to four buses. The buses are the flows D4N BUS 1 to D4N BUS 4, one channel each.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **Source screen** | Selects the flow of the microphone. The Tap uses its first channel. |
| 2 | **DIALOG** | Lights green while somebody talks into this microphone. |
| 3 | **GATE** | Changes the whole group between two ways to mix. Out: the inputs share the gain. Lit: a microphone opens fully or stays 15 dB down, and the last one stays open. |
| 4 | **Bars** | The green bar shows the input from −60 to 0 dBFS. The amber bar, REDUCTION, comes from the top and shows how far the mixer turns the input down, 30 dB at most. |
| 5 | **WEIGHT** | Gives the microphone more or less priority, −20 to +10 dB. It starts at 0 dB, and a double-click sets it back. |
| 6 | **FOCUS** | Sets what the mixer listens to, from the whole band (0 %) to the voice (100 %). It starts at 50 % and does not change the sound. |
| 7 | **BUS 1 to BUS 4** | Send the input to that bus. BUS 1 starts on. |
| 8 | **CH ON** | Turns the input on or off. It starts on. |
| 9 | **AUTO** | Puts the input in the automatic mix. Out: the input goes straight through at full level and does not affect the others. It starts on. |
| 10 | **Tape** | Holds the name of the person. The focus meter shows the same name. |

#### How to set up a panel of four guests

1. Pick a microphone at each source screen.
2. Write the name of each guest on the tape.
3. Push CH ON and AUTO until they light.
4. Ask each guest to talk, and look at DIALOG.
5. Pick D4N BUS 1 as the source of a console channel.

**Result:** The channel carries the voice of the person who talks, and the amber bars show the other microphones down.

#### How to give the host priority

1. Find the input of the host.
2. Turn WEIGHT to +6 dB.
3. Let the host and a guest talk together.

**Result:** The bar of the host shows less REDUCTION than the bar of the guest.

#### How to keep a music playback out of the automatic mix

1. Pick the playback on a free input.
2. Push AUTO until it is dark.
3. Set its level at the player.

**Result:** The playback plays at full level and does not turn the microphones down.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| A guest is cut at the start of a sentence. | GATE is lit, and the microphone opens too late for a soft voice. | Push GATE to share the gain, or turn WEIGHT up. |
| A noise opens a microphone. | The mixer listens to the whole band. | Turn FOCUS toward 100 %. |
| DIALOG is lit, but the guest is not in the mix. | CH ON is out, or no BUS key is lit. | Push CH ON and BUS 1. |

### D4N-F Automatic Mixer Focus Meter

#### What it is for

The D4N-F shows which microphone has the mix now. Put it where the director or the operator can see who the automatic mixer follows.

#### How it works

It is a display and has no control. It reads the gain of the eight inputs of the D4N from the Audio Tap. The yellow screen shows the name of the input that has the mix. Each column shows one input: a lamp, a bar, its number and the value of its FOCUS knob.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **IN FOCUS** | Shows the name of the person who has the mix. |
| 2 | **Amber lamps** | One lights above the input that has the mix. |
| 3 | **Gain bars** | Show the gain of each input: a full bar is full gain, an empty bar is 30 dB down. |
| 4 | **FOCUS value** | Shows the FOCUS of the input in per cent. |

#### How to see if the automatic mixer follows the talk

1. Let one person talk.
2. Look at the name on the yellow screen.
3. Make sure that this bar is full and the others are low.
4. Do the same with each person.

**Result:** The screen shows each name in turn, soon after the person starts.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| The screen shows the wrong person. | That microphone hears the talker louder than the correct one. | Move the microphones apart, or lower the WEIGHT of the wrong one. |
| Two bars are half full. | Two people talk at the same time and share the gain. | Nothing is wrong. When it stays so in a silence, look for noise on one input. |
| One bar is always full. | AUTO of that input is out, so it is not in the automatic mix. | Push AUTO on that input. |
<!-- /made:manual -->

## Front

<!-- made:front -->
<img src="docs/front.png" alt="The front of the D4N Automatic Microphone Mixer" height="420">
<!-- /made:front -->

## In its bucket

<!-- made:bucket -->
<img src="docs/bucket.png" alt="The whole bucket: A566 in the XTM" width="100%">
<!-- /made:bucket -->

## Its board

<!-- made:board -->
Hold the model number D4N for 0.6 s: the board opens.

<img src="docs/pcb.png" alt="The board: IN, GUIDE, CIRCUIT, SETTINGS, OUT" width="100%">
<!-- /made:board -->

## How to use

<!-- made:use -->
Open the XTM at [#a566](https://xtm.wbsps.ca/#a566). The [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap) must run on the same computer.

**D4N Automatic Microphone Mixer**

1. PICK the microphone at the top screen.
2. PUSH CH ON until the key lights.
3. PUSH AUTO until the key lights.
4. PICK the buses with keys 1 to 4.
5. TURN WEIGHT up for more of the mix.
6. WATCH DIALOG light when you talk.
7. WATCH REDUCTION get small while you talk.

**D4N-F Automatic Mixer Focus Meter**

1. WATCH the amber light: who has the mix.
2. WATCH each bar: one input's gain.
3. WATCH a pilot tone on another meter.
<!-- /made:use -->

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

## Ins and outs

<!-- made:io -->
| Module |  | Flow | Channels | Rate |
|---|---|---|---|---|
| D4N | in | the audio that you pick on the face | – | – |
| D4N | out | `wbs-a566-bus1`, `wbs-a566-bus2`, `wbs-a566-bus3`, `wbs-a566-bus4` | – | – |

Control by a protocol: each line of [Parameters](#parameters) has the same path in NMOS IS-12, NMOS IS-07 (a tally), Ember+ and SMPTE ST 2138. By RPC, `a566/gate_off` is `GetA566GateOff` and `SetA566GateOff`; by OSC, the address `/a566/gate_off`.
<!-- /made:io -->

## API

<!-- made:api -->
The Tap answers on `http://localhost:8467`. The answers below are from a Tap with no settings, cut where "…" stands. Send a body with `curl -s localhost:8467/<route> -d '<body>'`.

**`GET /api/a566`**

```json
{
  "channels": [
    { "ch": 1, "name": "HOST", "flow": "", "label": "", "sens_db": 0, "…": "10 more keys" },
    "… 7 more"
  ],
  "hold": true,
  "nom": { "A": 0, "B": 0, "C": 0 },
  "gated": { "A": false, "B": false, "C": false },
  "gate_off_db": -15,
  "buses": [{ "flow": "wbs-a566-bus1", "out_db": 0, "dbfs": -120 }, "… 3 more"],
  "error": ""
}
```

**`POST /api/a566`**. The answer is the new state, as `GET` gives it.

```jsonc
{"hold":true}
```
<!-- /made:api -->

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

The path words `a<n>/…, n = 566` in the table below mean `a566/…`.

## Parameters

<!-- made:params -->
| Path | Label | Kind | Range | Unit | Step |  |
|---|---|---|---|---|---|---|
| `a<n>/hold`, n = 566 | A566 · HOLD | bool | true, false | – | – | get, set |
| `a<n>/group/A/gated`, n = 566 | A566 GROUP A · GATED | bool | true, false | – | – | get, set |
| `a<n>/group/B/gated`, n = 566 | A566 GROUP B · GATED | bool | true, false | – | – | get, set |
| `a<n>/group/C/gated`, n = 566 | A566 GROUP C · GATED | bool | true, false | – | – | get, set |
| `a<n>/gate_off`, n = 566 | A566 · OFF ATTENUATION | number | −80 … 0 | dB | 0.5 | get, set |
| `a<n>/<m>/sens`, n = 566; m = 1 … 8 | A566 HOST · SENSITIVITY | number | −20 … 20 | dB | 0.1 | get, set |
| `a<n>/<m>/weight`, n = 566; m = 1 … 8 | A566 HOST · WEIGHT | number | −20 … 10 | dB | 0.1 | get, set |
| `a<n>/<m>/focus`, n = 566; m = 1 … 8 | A566 HOST · FOCUS | number | 0 … 1 | – | 0.01 | get, set |
| `a<n>/<m>/duck`, n = 566; m = 1 … 8 | A566 HOST · DUCK | number | −40 … 0 | dB | 0.5 | get, set |
| `a<n>/<m>/mute`, n = 566; m = 1 … 8 | A566 HOST · MUTE | bool | true, false | – | – | get, set |
| `a<n>/<m>/auto`, n = 566; m = 1 … 8 | A566 HOST · AUTO | bool | true, false | – | – | get, set |
| `a<n>/<m>/group`, n = 566; m = 1 … 8 | A566 HOST · GROUP | enum | A, B, C, X | – | – | get, set |
| `a<n>/<m>/input`, n = 566; m = 1 … 8 | A566 HOST · INPUT | text | – | – | – | get, set |
| `a<n>/<m>/bus/<k>`, n = 566; m = 1 … 8; k = 1 … 4 | A566 HOST · BUS 1 | bool | true, false | – | – | get, set |
| `a<n>/bus/<m>/level`, n = 566; m = 1 … 4 | A566 BUS 1 · OUTPUT | number | −80 … 10 | dB | 0.1 | get, set |

All of them, with their values now: `GET /api/params`.
<!-- /made:params -->

## Hooks and handles

<!-- made:hooks -->
### DSP and engine

Crate [`wbs-a566`](https://github.com/WardBeckSystems/A566-Automixer.WBSps.ca/tree/main/rust/src)

<details>
<summary>42 public items</summary>

| Public item | What it does |
|---|---|
| `const GATE_OFF_RANGE: [f64; 2] = [-80.0, 0.0]` | GATED: OFF ATTENUATION, decibels (minimum., maximum.). |
| `const GATE_OFF_DECIBELS: f64 = -15.0` | GATED: the OFF ATTENUATION at the start, decibels. |
| `struct Biquad` | A second-order filter section (the RBJ (Robert Bristow-Johnson) cookbook), direct form I. |
| `enum Mode` | What the mixer does with an input: AUTO (gain sharing), MAN (unity, out of the automix) or OFF (muted). |
| `fn parse(text: &str) -> Option<Mode>` (`Mode`) | Reads a mode from text ("auto", "man" or "manual", "off"). |
| `fn as_text(self) -> &'static str` (`Mode`) | Gives the mode as text. |
| `fn out_gain(decibels: f64) -> f64` | Gives the gain of a bus OUTPUT of `decibels` decibels. |
| `struct AutoMix` | The state of the automatic mixer: what the detector of each input found, and the last shares. |
| `struct Setup` | The settings of each input that the automixer uses. |
| `fn new(rate: u32) -> AutoMix` (`AutoMix`) | Makes a mixer for `rate` hertz: it works out each time constant for that rate. |
| `fn shares(&mut self, weights: &[f64; INPUTS], mode: &[Mode; INPUTS], group: &[usize; INPUTS], open: &[bool; INPUTS], hold: bool)` (`AutoMix`) | Calculates the shares for this moment. |
| `fn dialog(&self, input: usize) -> bool` (`AutoMix`) | Tells if a person talks into input `input` now (DIALOG). |
| `fn mix(&mut self, inputs: &[Vec<f64>], setup: &Setup, hold: bool, out: &mut [Vec<f64>])` (`AutoMix`) | Mixes one block onto the buses `out` (each bus as long as the block). |
| `fn open_microphones(&self, group: &[usize; INPUTS], group_index: usize) -> f64` (`AutoMix`) | Gives NOM of group `group_index`: the number of open microphones that its mix is equal to, 1 / Σ share² (0 with no open AUTO input). |
| `enum BusesSet` (`body`) | The mix assigns of an input in a POST. |
| `struct AutomixChannelSet` (`body`) | A change to one input: `ch` and the keys that change. |
| `struct RackSet` (`body`) | A change to the bucket: HOLD, and / or the OUTPUT of one bus. |
| `enum A566Post` (`body`) | The POST /api/a566 body: one input (with `ch`), or the bucket. |
| `fn parse(body_fields: &Map<String, Value>) -> Result<A566Post, String>` (`body`) | Reads a POST /api/a566 body, whole, before anything changes. |
| `fn plug()` | Plugs the automatic mixer into the host: the route, the signal path, the parameters and the start. |
| `enum Group` (`types`) | The group of an input. |
| `struct AutomixChannel` (`types`) | One input (one module). |
| `struct Bus` (`types`) | One bus output. |
| `struct A566` (`types`) | The GET /api/a566 reply: the inputs, HOLD, NOM (Number of Open Microphones) of each group, the buses and the error. |
| `const NAMES: [&str; 8] = ["HOST", "SIDEKICK", "GUEST 1", "GUEST 2", "GUEST 3" …` | The names of the eight modules, in bucket order. |
| `const INPUTS: usize = NAMES.len()` | The number of inputs (8). |
| `const SENS_RANGE: [f64; 2] = [-20.0, 20.0]` | SENSITIVITY, decibels (minimum, maximum). |
| `const WEIGHT_RANGE: [f64; 2] = [-20.0, 10.0]` | WEIGHT, decibels (minimum, maximum). |
| `const OUT_RANGE: [f64; 2] = [-80.0, 10.0]` | The OUTPUT of a bus, decibels (minimum = OFF, maximum). |
| `const BUSES: usize = 4` | The number of mix assign buses (BUS 1 … 4). |
| `const GROUPS: [&str; 4] = ["A", "B", "C", "X"]` | The groups: A, B and C are automixers, X is the ducker. |
| `const DUCKER: usize = 3` | The index of group X (the ducker) in `GROUPS`. |
| `const DUCK_RANGE: [f64; 2] = [-40.0, 0.0]` | DUCK, decibels (minimum, maximum). |
| `fn bus_flow(bus_index: usize) -> String` | Gives the MXL flow id of bus `j` (0 … 3): "wbs-a566-bus&lt;j+1>". |
| `fn pilot_flow(input_index: usize) -> String` | Gives the MXL flow id of the pilot tone of input `input_index` (0 … 7): "wbs-a566-pilot&lt;n>". |
| `struct Input` | The settings and the meter of one input (one module). |
| `fn new() -> Input` (`Input`) | Makes an input with the defaults: no flow, 0 decibels, FOCUS 50 %, AUTO, group A, on BUS 1. |
| `fn mode(&self) -> Mode` (`Input`) | Gives the mode for the mixer: MUTE has priority, then AUTO. |
| `fn status() -> Value` | Gives the GET /api/a566 reply: the inputs, HOLD, NOM of each group, the buses and the error. |
| `fn devices() -> Vec<wbs_plugin::Device>` | Gives the devices of the A566 (GET /api/plugins): its eight inputs (HOST … REMOTE 2), then BUS 1 … 4. |
| `fn post(body_fields: &Map<String, Value>) -> Result<Value, String>` | Applies POST /api/a566: one input (`ch`), or a bus OUTPUT (`bus`, `out_db`), or HOLD. |
| `fn start()` | Starts the bucket: it restores the saved settings and starts the worker thread. |

</details>

### Face

| Export | File | What it is |
|---|---|---|
| `const amTapes` | [web/a566-module.ts](web/a566-module.ts) | The names of the channels on masking tape, with one copy in the statebase. |
| `const weightRotation` | [web/a566-module.ts](web/a566-module.ts) | Gives the knob angle of a WEIGHT in decibels (−135° … +135°). |
| `const duckRotation` | [web/a566-module.ts](web/a566-module.ts) | Gives the knob angle of a DUCK in decibels (−135° … +135°). |
| `const focusRotation` | [web/a566-module.ts](web/a566-module.ts) | Gives the knob angle of a FOCUS of 0 … 1 (−135° … +135°). |
| `a566Html(moduleNumber)` | [web/a566-module.ts](web/a566-module.ts) | Gives the HTML of module `n` (1 … 8) from the state. |
| `a566FocusHtml()` | [web/a566-module.ts](web/a566-module.ts) | Gives the HTML of the focus module, beside the eight: a meter for each input's gain (what its pilot tone carries), its FOCUS setting, and the name of who has the mix now. |
| `const NAMES` | [web/a566.ts](web/a566.ts) | The names of the eight modules, in bucket order. |
| `const WEIGHT_MINIMUM` | [web/a566.ts](web/a566.ts) | The ranges of WEIGHT and DUCK, decibels. |
| `const GROUPS` | [web/a566.ts](web/a566.ts) | The groups: A, B, C automixers; X the ducker. |
| `const BUSES` | [web/a566.ts](web/a566.ts) | The number of mix assign buses. |
| `const OWN` | [web/a566.ts](web/a566.ts) | The outputs of the bucket, BUS 1 … 4. |
| `const a566` | [web/a566.ts](web/a566.ts) | The one client of the A566 bucket. |
| `class A566View` | [web/index.ts](web/index.ts) | The A566 bucket view. |

`data-*` handles (the code looks for them): `data-am`, `data-am-bar`, `data-am-ch`, `data-am-dialog`, `data-am-focus`, `data-am-key`, `data-am-mod`, `data-am-red`, `data-am-who`, `data-dm`, `data-mtape`.

`data-*` marks (the face writes them; the XTM's shell or CSS reads them): `data-dm-cols`, `data-dm-rows`.
<!-- /made:hooks -->

## Build with it

<!-- made:build -->
The crate `wbs-a566` is a member of the workspace of the [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap), where this repo is `modules/A566.WBSps.ca`. It builds there, not alone. Another crate of the workspace uses it with:

```toml
[dependencies]
wbs-a566 = { path = "../../A566.WBSps.ca/rust" }
```

The example [rust/examples/use_it.rs](rust/examples/use_it.rs):

```rust
//! One person talks into the first of two microphones: the automixer gives that microphone the gain.

use wbs_a566::{AutoMix, Setup};

fn main() {
    let mut mixer = AutoMix::new(48_000);
    let voice: Vec<f64> = (0..48_000).map(|sample_index| 0.1 * (sample_index as f64 * 0.13).sin()).collect(); // 1 s near 1 kHz
    let room = voice.iter().map(|sample| sample * 0.03).collect(); // the same voice, 30 decibels down, in the second microphone
    let mut buses = vec![vec![0.0; voice.len()]; 4];
    let setup = Setup::default(); // each input on BUS 1, in AUTO, in group A
    mixer.mix(&[voice, room], &setup, false, &mut buses);
    println!("the mix is equal to {:.2} open microphones", mixer.open_microphones(&setup.group, 0)); // near 1, not 2
}
```

Build and test:

```sh
git clone --recurse-submodules https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap && cd Ward-Beck-Audio-Tap
cargo test -p wbs-a566
cargo run -p wbs-a566 --example use_it

# the face, in the XTM
git clone --recurse-submodules https://github.com/WardBeckSystems/XTM.WBSps.ca && cd XTM.WBSps.ca
npm install && npx vite
```
<!-- /made:build -->

## Reuse it

<!-- made:reuse -->
- **As a Tap plugin**: `wbs-a566` plugs into the Audio Tap. Put it in the dependencies of `host/`; the host finds its `plug()`. Leave it out, and the Tap runs without it.
- **As a face**: the XTM mounts this repo as `A566.WBSps.ca/`. The face imports the parts that it shares (the module shell, the dot screens) from the `src/` of the XTM, so it runs inside the XTM or a page with that folder. The XTM uses it so (`src/app.ts`):

  ```ts
  mountLazy(a566StageElement, () => import('../A566.WBSps.ca/web'), (loaded, element) => new loaded.A566View(element).build());
  ```
- **Licence**: Apache 2.0 ([LICENSE](LICENSE), [NOTICE](NOTICE)). Keep the notices. Ward-Beck Systems is a trademark; the licence does not cover the name.
<!-- /made:reuse -->

- **In another program:** use the crate `wbs-a566`. `AutoMix` is the mixer alone, with no flows, files or threads. The
  top of [rust/src/lib.rs](rust/src/lib.rs) has an example that runs as a test. The crate builds in the workspace of the
  [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap).
- **From a control system:** use the API above, or the same settings as parameters.
- **On the next bucket:** pick `wbs-a566-bus1 … 4` on any input selector.

## Test

<!-- made:test -->
The tests and the procedure by hand: [TEST.md](TEST.md). From the XTM's folder:

```sh
node tools/module-test.mjs A566.WBSps.ca
```
<!-- /made:test -->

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

## Install

The Audio Tap contains the plugin of this module. The XTM contains the face. You do not install the module alone.

```sh
git clone --recursive https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap.git
bash Ward-Beck-Audio-Tap/linux/install.sh
```

The installer asks for a profile and shows each change before it starts.

## MIDI (Musical Instrument Digital Interface) 2.0

The draft profile is in [midi/README.md](midi/README.md) and [midi/profile.json](midi/profile.json).
`midi2_profiles.py` writes these files. Do not edit them.

## Test this repository alone

A clone of this repository is enough: the shared crates come from git. On Linux, first install `libasound2-dev libudev-dev pkg-config`.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```

## Licence

Licensed under the Apache License 2.0 (see LICENSE and NOTICE). © 2016 Tony Kuzub, contributor and maintainer.
Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
