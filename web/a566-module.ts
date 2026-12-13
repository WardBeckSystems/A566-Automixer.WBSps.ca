/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The HTML of one A566 automatic mixer module.
 *
 * Why: the user asked for these modules (user, 2026-12-07: "HOST, SIDEKICK, then GUEST 1 2 3 4, then REMOTE 1 and
 * REMOTE 2"; "each module should have a detector for dialog, and one for weight and one for focus and one for
 * reduction and a button for mute and a button for remove from automix"). This file draws a module from the state;
 * index.ts places eight of them and handles the clicks.
 *
 * The controls, from top to bottom:
 * - The red input selector: any MXL flow.
 * - DIALOG: a green lamp. It comes on when a person talks into the input.
 * - The input bar and REDUCTION: amber, it goes down from the top. It shows how much the automixer has the input down.
 * - WEIGHT: how much the input pulls the mix to itself, −20 … +10 dB.
 * - FOCUS: what the automixer hears: the whole band … only the voice band.
 * - 1 2 3 4: the mix assigns, WINK keys (user, 2026-12-07: "need to be on mix assign busses and groups", then
 *   "replace these all with WINK for 1 2 3 4").
 * - CH ON: lit = the channel is on (it was MUTE: "MUTE should be the channel on button and should be CH ON").
 * - AUTO: a red round button ("another red round button that says AUTO"). In = in the automix. Out = removed from the
 *   automix, straight through.
 *
 * - GATE: a square amber lamp key, lit = the module's group is GATED (XTM.WBSps.ca#132: "panels and press conferences
 *   where mics should open and close clearly, last mic left on, NOM attenuation"): each mic opens on its own gate,
 *   a closed mic sits at OFF ATTENUATION, every gain × 1/√NOM, and the last mic stays on. Out = gain SHARING. The key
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
import { a566, OWN, WEIGHT_MIN, WEIGHT_MAX, DUCK_MIN, DUCK_MAX, BUSES, type AmCh } from './a566';

/** Escapes text for HTML. Why: flow labels and names go into the HTML. */
const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]!));
/** Gives the knob angle of a WEIGHT in dB (−135° … +135°). Why: the knob shows the value of the TAP. */
export const weightRot = (v: number) => ((Math.max(WEIGHT_MIN, Math.min(WEIGHT_MAX, v)) - WEIGHT_MIN) / (WEIGHT_MAX - WEIGHT_MIN)) * 270 - 135;
/** Gives the knob angle of a DUCK in dB (−135° … +135°). */
export const duckRot = (v: number) => ((Math.max(DUCK_MIN, Math.min(DUCK_MAX, v)) - DUCK_MIN) / (DUCK_MAX - DUCK_MIN)) * 270 - 135;
/** Gives the knob angle of a FOCUS of 0 … 1 (−135° … +135°). */
export const focusRot = (v: number) => Math.max(0, Math.min(1, v)) * 270 - 135;
/** Gives ' disabled' without the TAP. Why: without the TAP, a control does nothing. */
const off = () => (a566.online ? '' : ' disabled');

/**
 * Gives the input selector of input `c`. A flow that is not there now shows as its last label.
 *
 * Why: each module takes any MXL flow, except the buses of the rack.
 */
function pick(c: AmCh): string {
  // The options of the flows are made once and shared by each selector. Only the selected flow shows until it opens (XTM#65).
  const { attr, opts } = flowOptions('a566', (f) => OWN.includes(f.id), c.flow);
  const lost = c.flow && !racks.flows.some((f) => f.id === c.flow) ? `<option value="${esc(c.flow)}" selected>${esc(c.label || c.flow)}</option>` : '';
  return `<select class="ir-rx-pick am-pick"${attr} data-am-ch="${c.ch}" data-dm-cols="8" data-dm-rows="2" aria-label="${esc(`${c.name} source`)}"${a566.online ? '' : ' disabled title="Start the Ward-Beck Audio Tap: it does the mixing"'}><option value="">${a566.online ? `${c.name} —` : 'no TAP'}</option>${lost}${opts}</select>`;
}

/** Gives an Elma knob with its range input and its label. Why: WEIGHT, DUCK and FOCUS use the same knob. */
const knob = (k: string, rot: number, min: number, max: number, step: number, v: number, label: string, title: string) =>
  `<div class="am-knob"><div class="wr-pan" style="--rot:${rot}deg">${ELMA_KNOB}
    <input type="range" class="wr-mix-pan" data-am="${k}" min="${min}" max="${max}" step="${step}" value="${v}" aria-label="${esc(label)}" title="${esc(title)}"${off()}></div>
    <span class="am-lbl">${label}</span></div>`;

/** Gives a square lamp key. Why: GATE (XTM#132); the other keys are WINK keys and round buttons (2026-12-09). */
const key = (k: string, lit: boolean, colour: string, label: string, title: string) =>
  `<button type="button" class="am-key ir-led ir-led-sq ir-led-${colour}${lit ? ' lit' : ''}" data-am-key="${k}" aria-pressed="${lit}" title="${esc(title)}"${off()}><b>${label}</b></button>`;

/**
 * Gives the GATE key of input `c`: lit when its group is GATED. A DUCKER (X) has none.
 *
 * Why: GATED or SHARING is set for a whole group (XTM#132); each module shows its own group's mode.
 */
function gate(c: AmCh): string {
  if (c.group === 'X') return '';
  const on = !!a566.s.gated[c.group];
  return key('gated', on, 'amber', 'GATE', on
    ? `GATE lit: group ${c.group} is GATED: each mic opens on its own gate (9 dB over its noise), a closed mic sits at ${a566.s.gate_off_db} dB, every gain × 1/√NOM, the last mic stays on. Press: back to gain SHARING`
    : `GATE out: group ${c.group} shares the gain (one mic's worth among the talkers). Press: GATED, mics open and close clearly, last mic left on`);
}

/** Gives the HTML of module `n` (1 … 8) from the state. Why: index.ts draws the rack from these modules. */
export function a566Html(n: number): string {
  const c = a566.ch(n);
  const w = c.weight_db, f = Math.round(c.focus * 100);
  return `<section class="wbs-mod am-mod${a566.online ? '' : ' ir-idle'}${c.mute ? ' am-muted' : ''}" data-am-mod="${n}" aria-label="${esc(`A566 ${c.name}`)}">
    <div class="wbs-mod-top"><span>WBS</span><i class="wbs-screw"></i><span>A566</span></div>
    ${pick(c)}
    <span class="am-dialog"><i class="ir-led ir-led-green" data-am-dialog title="DIALOG: someone talking into it (the voice band over the microphone's own noise)"></i><span class="am-lbl">DIALOG</span>${gate(c)}</span>
    <div class="am-bars" title="the input (green) and REDUCTION (amber, from the top: how far the automixer has it down)">
      <i class="am-bar" data-am-bar><i></i></i>
      <i class="am-red" data-am-red><i></i></i>
    </div>
    <span class="am-lbl am-redlbl">REDUCTION</span>
    ${c.group === 'X'
      ? knob('duck', duckRot(c.duck_db), DUCK_MIN, DUCK_MAX, 0.5, c.duck_db, 'DUCK', `DUCK ${c.duck_db.toFixed(1)} dB: how far this bed dips while anyone in A, B or C talks (double-click: −15)`)
      : knob('weight', weightRot(w), WEIGHT_MIN, WEIGHT_MAX, 0.5, w, 'WEIGHT', `WEIGHT ${w > 0 ? '+' : ''}${w.toFixed(1)} dB: how hard it pulls the mix to itself (double-click: 0)`)}
    ${knob('focus', focusRot(c.focus), 0, 1, 0.01, c.focus, 'FOCUS', `FOCUS ${f} %: what the automixer listens to, the whole band (0) … only the voice band (100) (double-click: 50)`)}
    <div class="am-winks">
      ${Array.from({ length: BUSES }, (_, j) => `<span class="mf-silk">${j + 1}</span>`).join('')}
      ${Array.from({ length: BUSES }, (_, j) => `<button type="button" class="mf-wink${c.buses[j] ? ' lit' : ''}" data-am-key="bus${j + 1}" aria-pressed="${!!c.buses[j]}" title="BUS ${j + 1}"${off()}><span class="mf-lens"></span></button>`).join('')}
    </div>
    <div class="am-keys">
      <!-- CH ON is red, as on the M470. AUTO is round and shows AUTO (user, 2026-12-09: "auto is weird... it should be
           round and say auto", "the CH on button should be red like the m470") -->
      <button type="button" class="wr-chon${!c.mute ? ' lit' : ''}" data-am-key="chon" aria-pressed="${!c.mute}" title="CH ON lit: the channel is on. Out: off the mix"${off()}><span>CH ON</span></button>
      <button type="button" class="wr-chon am-auto${c.auto ? ' lit' : ''}" data-am-key="auto" aria-pressed="${c.auto}" title="AUTO in: in the automix. Out: removed from the automix, straight through at unity"${off()}><span>AUTO</span></button>
    </div>
    ${maskingTape(amTapes, String(n), c.name, { cls: 'mf-name am-name' })}
    <div class="wbs-mod-does">AUTOMIX</div>
  </section>`;
}
