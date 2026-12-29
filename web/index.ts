/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The face of the A566 rack in MIX: eight A566 modules, HOST, SIDEKICK, GUEST 1-4, REMOTE 1-2.
 *
 * Why: the user asked for it (user, 2026-12-07: "a new rack called A566, an automatic multi-mic audio input for mixing
 * automatically"; "need to be on mix assign busses and groups"). This file places the modules (a566-module.ts),
 * handles the clicks and the knobs, and paints the lamps and the bars. a566.ts is the TAP client
 * (SUB MODULE - A566.WBSps.ca/rust → /api/a566, the mixes on wbs-a566-bus1 … 4). Without the TAP, the rack is dim.
 *
 * Used by: src/app.ts (A566View).
 */

import { patchRack } from '../../src/modules/rack-patch';
import { racks } from '../../src/audio/engine/racks';
import { shownFrames, drawWhenShown } from '../../src/modules/visible-loop';
import { a566, NAMES } from './a566';
import { a566Html, a566FocusHtml, amTapes } from './a566-module';
import { dotNameSvg } from '../../src/views/xtm/lib/dot-name';
import { editTape, tapeBusy } from '../../src/modules/masking-tape';
import { onState } from '../../src/state/statebase';

/** The A566 rack view. Why: the XTM (Ward-Beck XTM console) mounts one view for each rack. */
export class A566View {
  /** True while a knob is held: the rack is not drawn again. */
  private held = false;
  /** The client stamp of the last paint. */
  private stamp = -1;
  /** The time of the last POST of each knob ("<n>:<key>"), milliseconds. */
  private last = new Map<string, number>();
  constructor(private element: HTMLElement) {}

  /** Connects the view to the TAP and the racks, and sets the event handlers. Why: the XTM calls it once. */
  build(): this {
    a566.onChange(() => this.render());
    a566.watch(this.element);
    racks.onChange(drawWhenShown(this.element, () => this.render()));
    racks.watch(this.element);
    this.render();
    shownFrames(this.element, () => this.paint());
    this.element.addEventListener('change', (changeEvent) => {
      const selector = (changeEvent.target as HTMLElement).closest<HTMLSelectElement>('select[data-am-ch]');
      if (selector) a566.set({ ch: +selector.dataset.amCh!, flow: selector.value });
      const rangeInput = (changeEvent.target as HTMLElement).closest<HTMLInputElement>('input[data-am]');
      if (rangeInput) this.send(rangeInput, true);
    });
    this.element.addEventListener('input', (inputEvent) => {
      const rangeInput = (inputEvent.target as HTMLElement).closest<HTMLInputElement>('input[data-am]');
      if (rangeInput) this.send(rangeInput, false);
    });
    this.element.addEventListener('pointerdown', (pointerEvent) => { if ((pointerEvent.target as HTMLElement).closest('input[data-am]')) this.held = true; });
    for (const eventName of ['pointerup', 'pointercancel'] as const) window.addEventListener(eventName, () => { if (this.held) { this.held = false; this.render(); } });
    this.element.addEventListener('dblclick', (clickEvent) => {
      const rangeInput = (clickEvent.target as HTMLElement).closest<HTMLInputElement>('input[data-am]');
      if (!rangeInput) return;
      rangeInput.value = rangeInput.dataset.am === 'focus' ? '0.5' : rangeInput.dataset.am === 'duck' ? '-15' : '0';
      this.send(rangeInput, true);
    });
    onState((key) => key.startsWith('xtm.a566.'), () => this.render());
    this.element.addEventListener('click', (clickEvent) => {
      const nameTape = (clickEvent.target as HTMLElement).closest<HTMLElement>('.am-name[data-mtape]');
      if (nameTape) { clickEvent.stopPropagation(); editTape(nameTape, amTapes, () => this.render(), 16); return; }
      const button = (clickEvent.target as HTMLElement).closest<HTMLElement>('[data-am-key]');
      const module = button?.closest<HTMLElement>('[data-am-mod]');
      if (!button || !module || !a566.online) return;
      const moduleNumber = +module.dataset.amMod!, keyName = button.dataset.amKey!, channel = a566.channel(moduleNumber);
      if (keyName === 'chon') a566.set({ ch: moduleNumber, mute: !channel.mute });
      else if (keyName.startsWith('bus')) { const buses = [...channel.buses]; buses[+keyName.slice(3) - 1] = !buses[+keyName.slice(3) - 1]; a566.set({ ch: moduleNumber, buses }); }
      else if (keyName === 'auto') a566.set({ ch: moduleNumber, [keyName]: !channel[keyName] });
      // GATE sets GATED or SHARING for the module's whole group (XTM#132)
      else if (keyName === 'gated' && channel.group !== 'X') { a566.state.gated[channel.group] = !a566.state.gated[channel.group]; a566.set({ gated: { [channel.group]: a566.state.gated[channel.group]! } }); }
      this.render();
    });
    return this;
  }

  /**
   * Turns the knob of `r` at once, and sends the value to the TAP approximately 15 times a second (and always on release).
   *
   * Why: the knob must move without delay, but the TAP must not get a POST for each pixel.
   */
  private send(rangeInput: HTMLInputElement, done: boolean): void {
    const moduleNumber = +rangeInput.closest<HTMLElement>('[data-am-mod]')!.dataset.amMod!, control = rangeInput.dataset.am!, value = +rangeInput.value;
    const rotation = control === 'focus' ? value * 270 - 135 : control === 'duck' ? ((value + 40) / 40) * 270 - 135 : ((value + 20) / 30) * 270 - 135;
    rangeInput.closest<HTMLElement>('.wr-pan')?.style.setProperty('--rot', `${rotation}deg`);
    const id = `${moduleNumber}:${control}`, now = performance.now();
    if (!done && now - (this.last.get(id) ?? 0) < 66) return;
    this.last.set(id, now);
    a566.set(control === 'focus' ? { ch: moduleNumber, focus: value } : control === 'duck' ? { ch: moduleNumber, duck_db: value } : { ch: moduleNumber, weight_db: value });
  }

  /** Draws the rack again, except while a knob is held or a tape is edited. Why: a change of shape needs new modules. */
  private render(): void {
    if (this.held || tapeBusy(this.element)) return;
    // Only the modules that changed are drawn again (src/modules/rack-patch.ts).
    patchRack(this.element, `<div class="wbs-bay am-bay">${NAMES.map((_, moduleIndex) => a566Html(moduleIndex + 1)).join('')}${a566FocusHtml()}</div>`);
    this.stamp = -1;
  }

  /**
   * Paints the focus module: each input's gain (30 decibels down … full) and FOCUS, and who has the mix now: of the
   * automixed inputs that are talking, the one with the most gain.
   */
  private paintFocus(): void {
    const talking = a566.state.channels.filter((channel) => a566.online && !!channel.flow && channel.dialog && !channel.mute && channel.auto && channel.group !== 'X');
    const leader = talking.sort((first, second) => second.gain_db - first.gain_db)[0];
    for (const channel of a566.state.channels) {
      const column = this.element.querySelector<HTMLElement>(`[data-am-focus="${channel.ch}"]`);
      if (!column) continue;
      const live = a566.online && !!channel.flow && !channel.mute;
      column.querySelector<HTMLElement>('.am-gain')!.style.setProperty('--gain', (live ? Math.max(0, Math.min(1, 1 + channel.gain_db / 30)) : 0).toFixed(3));
      column.querySelector('.ir-led')!.classList.toggle('lit', channel.ch === leader?.ch);
      const value = column.querySelector<HTMLElement>('.am-focus-value')!, percent = String(Math.round(channel.focus * 100));
      if (value.textContent !== percent) value.textContent = percent;
      column.title = `${amTapes.text[String(channel.ch)] || channel.name}: gain ${live ? `${channel.gain_db.toFixed(1)} dB` : 'off'}, FOCUS ${percent} %`;
    }
    const screen = this.element.querySelector<HTMLElement>('[data-am-who]');
    const name = leader ? amTapes.text[String(leader.ch)] || leader.name : '';
    if (screen && screen.dataset.dm !== name) { screen.dataset.dm = name; screen.innerHTML = dotNameSvg(name, 8, 'yellow'); }
  }

  /**
   * Paints DIALOG, the input bar (−60 … 0 dBFS) and REDUCTION (0 … 30 decibels) in each frame after a new poll.
   *
   * Why: the lamps and the bars change each poll. A paint is faster than a new draw of the rack.
   */
  private paint(): void {
    if (a566.stamp === this.stamp) return;
    this.stamp = a566.stamp;
    for (const channel of a566.state.channels) {
      const module = this.element.querySelector(`[data-am-mod="${channel.ch}"]`);
      if (!module) continue;
      const live = a566.online && !!channel.flow;
      module.querySelector('[data-am-dialog]')?.classList.toggle('lit', live && channel.dialog);
      const bar = module.querySelector<HTMLElement>('[data-am-bar]');
      if (bar) {
        bar.style.setProperty('--lvl', (live ? Math.max(0, Math.min(1, (channel.dbfs + 60) / 60)) : 0).toFixed(3));
        bar.classList.toggle('hot', channel.dbfs > -6);
      }
      // MAN (removed from the automix) is at unity: no reduction. MUTE: full reduction. A DUCKER shows its dip.
      const reduction = !live ? 0 : channel.mute ? 1 : Math.max(0, Math.min(1, -channel.gain_db / 30));
      module.querySelector<HTMLElement>('[data-am-red]')?.style.setProperty('--red', reduction.toFixed(3));
    }
    this.paintFocus();
  }
}
