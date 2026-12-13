/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The face of the A566 rack in MIX: eight A566 modules, HOST, SIDEKICK, GUEST 1-4, REMOTE 1-2.
 *
 * Why: the user asked for it (user, 2026-12-07: "a new rack called A566, an automatic multi-mic audio input for mixing
 * automatically"; "need to be on mix assign busses and groups"). This file places the modules (a566-module.ts),
 * handles the clicks and the knobs, and paints the lamps and the bars. a566.ts is the TAP client
 * (A566.WBSps.ca/rust → /api/a566, the mixes on wbs-a566-bus1 … 4). Without the TAP, the rack is dim.
 *
 * Used by: src/app.ts (A566View).
 */

import { patchRack } from '../../src/modules/rack-patch';
import { racks } from '../../src/audio/engine/racks';
import { shownFrames, drawWhenShown } from '../../src/modules/visible-loop';
import { a566, NAMES } from './a566';
import { a566Html, amTapes } from './a566-module';
import { editTape, tapeBusy } from '../../src/modules/masking-tape';
import { onState } from '../../src/state/statebase';

/** The A566 rack view. Why: the XTM mounts one view for each rack. */
export class A566View {
  /** True while a knob is held: the rack is not drawn again. */
  private held = false;
  /** The client stamp of the last paint. */
  private stamp = -1;
  /** The time of the last POST of each knob ("<n>:<key>"), ms. */
  private last = new Map<string, number>();
  constructor(private el: HTMLElement) {}

  /** Connects the view to the TAP and the racks, and sets the event handlers. Why: the XTM calls it once. */
  build(): this {
    a566.onChange(() => this.render());
    a566.watch(this.el);
    racks.onChange(drawWhenShown(this.el, () => this.render()));
    racks.watch(this.el);
    this.render();
    shownFrames(this.el, () => this.paint());
    this.el.addEventListener('change', (e) => {
      const t = (e.target as HTMLElement).closest<HTMLSelectElement>('select[data-am-ch]');
      if (t) a566.set({ ch: +t.dataset.amCh!, flow: t.value });
      const r = (e.target as HTMLElement).closest<HTMLInputElement>('input[data-am]');
      if (r) this.send(r, true);
    });
    this.el.addEventListener('input', (e) => {
      const r = (e.target as HTMLElement).closest<HTMLInputElement>('input[data-am]');
      if (r) this.send(r, false);
    });
    this.el.addEventListener('pointerdown', (e) => { if ((e.target as HTMLElement).closest('input[data-am]')) this.held = true; });
    for (const ev of ['pointerup', 'pointercancel'] as const) window.addEventListener(ev, () => { if (this.held) { this.held = false; this.render(); } });
    this.el.addEventListener('dblclick', (e) => {
      const r = (e.target as HTMLElement).closest<HTMLInputElement>('input[data-am]');
      if (!r) return;
      r.value = r.dataset.am === 'focus' ? '0.5' : r.dataset.am === 'duck' ? '-15' : '0';
      this.send(r, true);
    });
    onState((k) => k.startsWith('xtm.a566.'), () => this.render());
    this.el.addEventListener('click', (e) => {
      const nm = (e.target as HTMLElement).closest<HTMLElement>('.am-name[data-mtape]');
      if (nm) { e.stopPropagation(); editTape(nm, amTapes, () => this.render(), 16); return; }
      const b = (e.target as HTMLElement).closest<HTMLElement>('[data-am-key]');
      const mod = b?.closest<HTMLElement>('[data-am-mod]');
      if (!b || !mod || !a566.online) return;
      const n = +mod.dataset.amMod!, k = b.dataset.amKey!, c = a566.ch(n);
      if (k === 'chon') a566.set({ ch: n, mute: !c.mute });
      else if (k.startsWith('bus')) { const buses = [...c.buses]; buses[+k.slice(3) - 1] = !buses[+k.slice(3) - 1]; a566.set({ ch: n, buses }); }
      else if (k === 'auto') a566.set({ ch: n, [k]: !c[k] });
      // GATE sets GATED or SHARING for the module's whole group (XTM#132)
      else if (k === 'gated' && c.group !== 'X') { a566.s.gated[c.group] = !a566.s.gated[c.group]; a566.set({ gated: { [c.group]: a566.s.gated[c.group]! } }); }
      this.render();
    });
    return this;
  }

  /**
   * Turns the knob of `r` at once, and sends the value to the TAP approx. 15 times a second (and always on release).
   *
   * Why: the knob must move without delay, but the TAP must not get a POST for each pixel.
   */
  private send(r: HTMLInputElement, done: boolean): void {
    const n = +r.closest<HTMLElement>('[data-am-mod]')!.dataset.amMod!, k = r.dataset.am!, v = +r.value;
    const rot = k === 'focus' ? v * 270 - 135 : k === 'duck' ? ((v + 40) / 40) * 270 - 135 : ((v + 20) / 30) * 270 - 135;
    r.closest<HTMLElement>('.wr-pan')?.style.setProperty('--rot', `${rot}deg`);
    const id = `${n}:${k}`, now = performance.now();
    if (!done && now - (this.last.get(id) ?? 0) < 66) return;
    this.last.set(id, now);
    a566.set(k === 'focus' ? { ch: n, focus: v } : k === 'duck' ? { ch: n, duck_db: v } : { ch: n, weight_db: v });
  }

  /** Draws the rack again, except while a knob is held or a tape is edited. Why: a change of shape needs new modules. */
  private render(): void {
    if (this.held || tapeBusy(this.el)) return;
    // Only the modules that changed are drawn again (src/modules/rack-patch.ts).
    patchRack(this.el, `<div class="wbs-bay am-bay">${NAMES.map((_, i) => a566Html(i + 1)).join('')}</div>`);
    this.stamp = -1;
  }

  /**
   * Paints DIALOG, the input bar (−60 … 0 dBFS) and REDUCTION (0 … 30 dB) in each frame after a new poll.
   *
   * Why: the lamps and the bars change each poll. A paint is faster than a new draw of the rack.
   */
  private paint(): void {
    if (a566.stamp === this.stamp) return;
    this.stamp = a566.stamp;
    for (const c of a566.s.channels) {
      const m = this.el.querySelector(`[data-am-mod="${c.ch}"]`);
      if (!m) continue;
      const live = a566.online && !!c.flow;
      m.querySelector('[data-am-dialog]')?.classList.toggle('lit', live && c.dialog);
      const bar = m.querySelector<HTMLElement>('[data-am-bar]');
      if (bar) {
        bar.style.setProperty('--lvl', (live ? Math.max(0, Math.min(1, (c.dbfs + 60) / 60)) : 0).toFixed(3));
        bar.classList.toggle('hot', c.dbfs > -6);
      }
      // MAN (removed from the automix) is at unity: no reduction. MUTE: full reduction. A DUCKER shows its dip.
      const red = !live ? 0 : c.mute ? 1 : Math.max(0, Math.min(1, -c.gain_db / 30));
      m.querySelector<HTMLElement>('[data-am-red]')?.style.setProperty('--red', red.toFixed(3));
    }
  }
}
