/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The HTML (HyperText Markup Language) of one A566 automatic mixer module.
 *
 * Why: the user asked for these modules (user, 2026-12-07: "HOST, SIDEKICK, then GUEST 1 2 3 4, then REMOTE 1 and
 * REMOTE 2"; "each module should have a detector for dialog, and one for weight and one for focus and one for
 * reduction and a button for mute and a button for remove from automix"). This file draws a module from the state;
 * index.ts places eight of them and handles the clicks.
 *
 * The controls, from top to bottom:
 * - The red input selector: any MXL (Media eXchange Layer) flow.
 * - DIALOG: a green lamp. It comes on when a person talks into the input.
 * - The input bar and REDUCTION: amber, it goes down from the top. It shows how much the automixer has the input down.
 * - WEIGHT: how much the input pulls the mix to itself, −20 … +10 decibels.
 * - FOCUS: what the automixer hears: the whole band … only the voice band.
 * - 1 2 3 4: the mix assigns, WINK keys (user, 2026-12-07: "need to be on mix assign busses and groups", then
 *   "replace these all with WINK for 1 2 3 4").
 * - `CH ON` (CHANNEL ON): lit = the channel is on (it was MUTE: `"MUTE should be the channel on button and should be CH ON"`).
 * - AUTO: a red round button ("another red round button that says AUTO"). In = in the automix. Out = removed from the
 *   automix, straight through.
 *
 * - GATE: a square amber lamp key, lit = the module's group is GATED (XTM.WBSps.ca#132: `"panels and press conferences`
 *   `where mics should open and close clearly, last mic left on, NOM attenuation"`, NOM (Number of Open Microphones): Number of Open Microphones): each microphone opens on its own gate,
 *   a closed microphone sits at OFF ATTENUATION, every gain × 1/√NOM, and the last microphone stays on. Out = gain SHARING. The key
 *   sets the whole group (every module of the group lights with it). A DUCKER has none.
 *
 * The GROUP key (A · B · C, X the DUCKER) is not on the face now. The TAP keeps the group in its saved state.
 */

import { ELMA_KNOB } from '../../src/modules/elma-knob';
import { racks } from '../../src/audio/engine/racks';
import { flowOptions } from '../../src/modules/flow-options';
import { maskingTape, tapeStore } from '../../src/modules/masking-tape';

/**
 * The names of the channels on masking tape, with one copy in the statebase.
 *
 * Why: the user asked for it (user, 2026-12-09: "the name should be on masking tape"). index.ts edits the tapes.
 */
export const amTapes = tapeStore('xtm.a566');
import { a566, NAMES, OWN, WEIGHT_MINIMUM, WEIGHT_MAXIMUM, DUCK_MINIMUM, DUCK_MAXIMUM, BUSES, type AmCh } from './a566';

/** Escapes text for HTML. Why: flow labels and names go into the HTML. */
const escapeHtml = (value: unknown): string => String(value ?? '').replace(/[&<>"]/g, (character) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[character]!));
/** Gives the knob angle of a WEIGHT in decibels (−135° … +135°). Why: the knob shows the value of the TAP. */
export const weightRotation = (decibels: number) => ((Math.max(WEIGHT_MINIMUM, Math.min(WEIGHT_MAXIMUM, decibels)) - WEIGHT_MINIMUM) / (WEIGHT_MAXIMUM - WEIGHT_MINIMUM)) * 270 - 135;
/** Gives the knob angle of a DUCK in decibels (−135° … +135°). */
export const duckRotation = (decibels: number) => ((Math.max(DUCK_MINIMUM, Math.min(DUCK_MAXIMUM, decibels)) - DUCK_MINIMUM) / (DUCK_MAXIMUM - DUCK_MINIMUM)) * 270 - 135;
/** Gives the knob angle of a FOCUS of 0 … 1 (−135° … +135°). */
export const focusRotation = (focus: number) => Math.max(0, Math.min(1, focus)) * 270 - 135;
/** Gives ' disabled' without the TAP. Why: without the TAP, a control does nothing. */
const off = () => (a566.online ? '' : ' disabled');

/**
 * Gives the input selector of input `c`. A flow that is not there now shows as its last label.
 *
 * Why: each module takes any MXL flow, except the buses of the rack.
 */
function pick(channel: AmCh): string {
  // The options of the flows are made once and shared by each selector. Only the selected flow shows until it opens (XTM (Ward-Beck XTM console) #65).
  const { attribute: attributes, options: options } = flowOptions('a566', (flow) => OWN.includes(flow.id), channel.flow);
  const lost = channel.flow && !racks.flows.some((flow) => flow.id === channel.flow) ? `<option value="${escapeHtml(channel.flow)}" selected>${escapeHtml(channel.label || channel.flow)}</option>` : '';
  return `<select class="ir-rx-pick am-pick"${attributes} data-am-ch="${channel.ch}" data-dm-cols="8" data-dm-rows="2" aria-label="${escapeHtml(`${channel.name} source`)}"${a566.online ? '' : ' disabled title="Start the Ward-Beck Audio Tap: it does the mixing"'}><option value="">${a566.online ? `${channel.name} —` : 'no TAP'}</option>${lost}${options}</select>`;
}

/** Gives an Elma knob with its range input and its label. Why: WEIGHT, DUCK and FOCUS use the same knob. */
const knob = (control: string, rotation: number, minimum: number, maximum: number, step: number, value: number, label: string, title: string) =>
  `<div class="am-knob"><div class="wr-pan" style="--rot:${rotation}deg">${ELMA_KNOB}
    <input type="range" class="wr-mix-pan" data-am="${control}" min="${minimum}" max="${maximum}" step="${step}" value="${value}" aria-label="${escapeHtml(label)}" title="${escapeHtml(title)}"${off()}></div>
    <span class="am-lbl">${label}</span></div>`;

/** Gives a square lamp key. Why: GATE (XTM#132); the other keys are WINK keys and round buttons (2026-12-09). */
const key = (keyName: string, lit: boolean, colour: string, label: string, title: string) =>
  `<button type="button" class="am-key ir-led ir-led-sq ir-led-${colour}${lit ? ' lit' : ''}" data-am-key="${keyName}" aria-pressed="${lit}" title="${escapeHtml(title)}"${off()}><b>${label}</b></button>`;

/**
 * Gives the GATE key of input `c`: lit when its group is GATED. A DUCKER (X) has none.
 *
 * Why: GATED or SHARING is set for a whole group (XTM#132); each module shows its own group's mode.
 */
function gate(channel: AmCh): string {
  if (channel.group === 'X') return '';
  const on = !!a566.state.gated[channel.group];
  return key('gated', on, 'amber', 'GATE', on
    ? `GATE lit: group ${channel.group} is GATED: each mic opens on its own gate (9 dB over its noise), a closed mic sits at ${a566.state.gate_off_db} dB, every gain × 1/√NOM, the last mic stays on. Press: back to gain SHARING`
    : `GATE out: group ${channel.group} shares the gain (one mic's worth among the talkers). Press: GATED, mics open and close clearly, last mic left on`);
}

/** Gives the HTML of module `n` (1 … 8) from the state. Why: index.ts draws the rack from these modules. */
export function a566Html(moduleNumber: number): string {
  const channel = a566.channel(moduleNumber);
  const weight = channel.weight_db, focusPercent = Math.round(channel.focus * 100);
  return `<section class="wbs-mod am-mod${a566.online ? '' : ' ir-idle'}${channel.mute ? ' am-muted' : ''}" data-am-mod="${moduleNumber}" aria-label="${escapeHtml(`D4N ${channel.name}`)}">
    <div class="wbs-mod-top"><span>WBS</span><i class="wbs-screw"></i><span>D4N</span></div>
    ${pick(channel)}
    <span class="am-dialog"><i class="ir-led ir-led-green" data-am-dialog title="DIALOG: someone talking into it (the voice band over the microphone's own noise)"></i><span class="am-lbl">DIALOG</span>${gate(channel)}</span>
    <div class="am-bars" title="the input (green) and REDUCTION (amber, from the top: how far the automixer has it down)">
      <i class="am-bar" data-am-bar><i></i></i>
      <i class="am-red" data-am-red><i></i></i>
    </div>
    <span class="am-lbl am-redlbl">REDUCTION</span>
    ${channel.group === 'X'
      ? knob('duck', duckRotation(channel.duck_db), DUCK_MINIMUM, DUCK_MAXIMUM, 0.5, channel.duck_db, 'DUCK', `DUCK ${channel.duck_db.toFixed(1)} dB: how far this bed dips while anyone in A, B or C talks (double-click: −15)`)
      : knob('weight', weightRotation(weight), WEIGHT_MINIMUM, WEIGHT_MAXIMUM, 0.5, weight, 'WEIGHT', `WEIGHT ${weight > 0 ? '+' : ''}${weight.toFixed(1)} dB: how hard it pulls the mix to itself (double-click: 0)`)}
    ${knob('focus', focusRotation(channel.focus), 0, 1, 0.01, channel.focus, 'FOCUS', `FOCUS ${focusPercent} %: what the automixer listens to, the whole band (0) … only the voice band (100) (double-click: 50)`)}
    <div class="am-winks">
      ${Array.from({ length: BUSES }, (_, busIndex) => `<span class="mf-silk">${busIndex + 1}</span>`).join('')}
      ${Array.from({ length: BUSES }, (_, busIndex) => `<button type="button" class="mf-wink${channel.buses[busIndex] ? ' lit' : ''}" data-am-key="bus${busIndex + 1}" aria-pressed="${!!channel.buses[busIndex]}" title="BUS ${busIndex + 1}"${off()}><span class="mf-lens"></span></button>`).join('')}
    </div>
    <div class="am-keys">
      <!-- CH ON is red, as on the M470. AUTO is round and shows AUTO (user, 2026-12-09: "auto is weird... it should be
           round and say auto", "the CH on button should be red like the m470") -->
      <button type="button" class="wr-chon${!channel.mute ? ' lit' : ''}" data-am-key="chon" aria-pressed="${!channel.mute}" title="CH ON lit: the channel is on. Out: off the mix"${off()}><span>CH ON</span></button>
      <button type="button" class="wr-chon am-auto${channel.auto ? ' lit' : ''}" data-am-key="auto" aria-pressed="${channel.auto}" title="AUTO in: in the automix. Out: removed from the automix, straight through at unity"${off()}><span>AUTO</span></button>
    </div>
    ${maskingTape(amTapes, String(moduleNumber), channel.name, { cls: 'mf-name am-name' })}
    <div class="wbs-mod-does">AUTOMIX</div>
  </section>`;
}

/**
 * Gives the HTML of the focus module, beside the eight: a meter for each input's gain (what its pilot tone carries), its
 * FOCUS setting, and the name of who has the mix now.
 *
 * Why: user, 2026-12-24: "the audo mix here should subscribe to all those levle tones and the focus and the indication
 * of who is in focus now".
 */
export function a566FocusHtml(): string {
  const columns = NAMES.map((name, inputIndex) => `<div class="am-focus-col" data-am-focus="${inputIndex + 1}" title="${escapeHtml(name)}">
      <i class="ir-led ir-led-amber"></i><i class="am-gain"><i></i></i><span class="am-lbl">${inputIndex + 1}</span><span class="am-focus-value">–</span></div>`).join('');
  return `<section class="wbs-mod am-mod am-focus${a566.online ? '' : ' ir-idle'}" aria-label="D4N FOCUS">
    <div class="wbs-mod-top"><span>WBS</span><i class="wbs-screw"></i><span>D4N-F</span></div>
    <span class="am-who" data-am-who></span>
    <span class="am-lbl">IN FOCUS</span>
    <div class="am-focus-cols">${columns}</div>
    <span class="am-lbl">GAIN · FOCUS %</span>
    <div class="wbs-mod-does">FOCUS</div>
  </section>`;
}
