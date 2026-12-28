# Block diagrams: A566.WBSps.ca

Written from `blocks.json` by `tools/block_diagrams.py`; do not edit by hand. Solid lines: audio or data. Dotted lines: side chain or control.

## D4N Automatic Microphone Mixer

Read from: [rust/src/automix.rs](rust/src/automix.rs), [rust/src/worker.rs](rust/src/worker.rs), [rust/src/lib.rs](rust/src/lib.rs), [rust/src/plugin.rs](rust/src/plugin.rs)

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

| Block | Role | What it does | Parameters |
|---|---|---|---|
| INPUTS 1-8 | input | Eight 48 kHz flows, first channel of each; a flow that gives frames in real time is the clock, else the wall clock | `a566/N/input` |
| SENSITIVITY | gain | Input trim -20 to +20 dB, ramped across the block | `a566/N/sens` |
| INPUT METER | meter | Peak of each input after SENSITIVITY | – |
| VOICE BAND | filter | Second-order Butterworth high-pass 200 Hz then low-pass 4000 Hz (side chain only) | – |
| FOCUS | processor | Detected signal = whole band + FOCUS x (voice band - whole band), 0 to 1 | `a566/N/focus` |
| LEVEL DETECTOR | detector | Rectified level follower: attack 5 ms, release 100 ms | – |
| DIALOG DETECTOR | detector | Voice band power (20 ms) 9 dB over its noise floor (falls at once, rises 10 dB per second, minimum -90 dBFS) and above about -70 dBFS; held 0.25 s | – |
| WEIGHT | control | Weight -20 to +10 dB on the level in the gain sharing | `a566/N/weight` |
| GAIN SHARING | dynamics | Per group A, B, C, every 16 samples: gain = weight x level / sum of the group; mean below -80 dBFS: even shares, or LAST MIC HOLD keeps them | `a566/hold` `a566/N/group` |
| GATED MODE | dynamics | In place of sharing, per group: voice-over-floor detector (attack 1 ms, hold 0.5 s, release 100 ms), soft S-curve (slope 0.75 per dB) around 9 dB, OFF ATTENUATION -80 to 0 dB, all x 1/sqrt(open microphones), last microphone stays on | `a566/gate_off` `a566/group/A/gated` `a566/group/B/gated` `a566/group/C/gated` |
| DUCKER | dynamics | Group X in AUTO goes down DUCK (-40 to 0 dB) while anyone in A, B or C talks: attack 50 ms, hold 2 s, release 1 s | `a566/N/duck` |
| AUTO / MUTE | switch | Gain target: MUTE 0, manual unity, AUTO the share, gate or ducker gain | `a566/N/auto` `a566/N/mute` |
| AUTOMIX GAIN | gain | Each input times its gain, smoothed with a 2 ms time constant | – |
| BUS ASSIGN | mixer | Sums each input onto the buses BUS 1 to 4 that it is assigned to | `a566/N/bus/N` |
| BUS LEVEL | gain | Output level of each bus -80 (off) to +10 dB, ramped across the block | `a566/bus/N/level` |
| BUS METERS | meter | Peak of each bus after its level | – |
| BUS 1-4 OUT | output | Four mono flows wbs-a566-bus1 to 4 | – |
| PILOT TONES | generator | Per input a 1 kHz sine whose level is the automix gain (unity = -18 dBFS); silent when muted or with no input | – |
| PILOTS 1-8 OUT | output | Eight mono flows wbs-a566-pilot1 to 8 | – |

## D4N-F Automatic Mixer Focus Meter

Read from: [rust/src/automix.rs](rust/src/automix.rs), [rust/src/lib.rs](rust/src/lib.rs)

```mermaid
flowchart LR
    D4N_F__shares>"AUTOMIX GAINS"]
    D4N__gain -.-> D4N_F__shares
    D4N__gain["D4N · AUTOMIX GAIN"]:::outside
    classDef outside stroke-dasharray: 4 4
```

| Block | Role | What it does | Parameters |
|---|---|---|---|
| AUTOMIX GAINS | meter | Shows the gain of each input of the D4N; no audio processing of its own | – |
