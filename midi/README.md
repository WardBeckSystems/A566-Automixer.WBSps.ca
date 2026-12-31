# MIDI 2.0 profile: A566.WBSps.ca

Draft, under the development manufacturer identifier 7D. Written by `midi2_profiles.py` of the site building tools; do not edit by hand.

## Profile messages (universal System Exclusive sub-ID 2)

| Sub-ID | Message |
|---|---|
| `20` | Profile Inquiry |
| `21` | Reply to Profile Inquiry |
| `22` | Set Profile On |
| `23` | Set Profile Off |
| `24` | Profile Enabled Report |
| `25` | Profile Disabled Report |

## a566 (bucket MIXERS, 7)

Profile `7D 00 00 07 01`. Resources: ResourceList, DeviceInfo, X-State, X-ParameterList, X-Blocks, X-Blocks.

Blocks and connections: [BLOCKS.md](../BLOCKS.md).

The order is that of every control protocol of the Tap: the inputs, then the named parameters, then bare numbered controls.

### Inputs (source connected, signal state, level)

| Parameter | Kind |
|---|---|
| `inputs/a566/chN-read-N/source` | text |
| `inputs/a566/chN-read-N/state` | enum |
| `inputs/a566/chN-read-N/level_db` | number |

### Parameters

| Parameter | Kind |
|---|---|
| `a566/N/auto` | bool |
| `a566/N/bus/N` | bool |
| `a566/N/duck` | number |
| `a566/N/focus` | number |
| `a566/N/group` | enum |
| `a566/N/input` | text |
| `a566/N/mute` | bool |
| `a566/N/sens` | number |
| `a566/N/weight` | number |
| `a566/bus/N/level` | number |
| `a566/gate_off` | number |
| `a566/group/A/gated` | bool |
| `a566/group/B/gated` | bool |
| `a566/group/C/gated` | bool |
| `a566/hold` | bool |

An input reads `null` when nothing is connected, `connected` when the Tap does not measure it, `silent` or `active` when it does. A level is given only while the state is `active`.
