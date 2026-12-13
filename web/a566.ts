/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The client of the A566 rack: the state of the rack from the TAP, and the changes to it.
 *
 * Why a separate file: the TAP does the automatic mixing (A566.WBSps.ca/rust, /api/a566). The face only shows the
 * state and sends the changes. This file polls GET /api/a566 ten times a second while the rack shows. It shows a
 * change at once and sends it. The next poll gives the TAP's state.
 *
 * Used by: index.ts (the view) and a566-module.ts (the module).
 */

import { ShownTimer } from '../../src/modules/visible-loop';
import { tapBase } from '../../src/core/tap-base';

/** The address of the TAP. Why: the TAP does the mixing and keeps the state. */
const DAEMON = tapBase();

/** One input (one module) as GET /api/a566 gives it. Why: the module draws itself from it. */
export interface AmCh {
  ch: number; name: string; flow: string; label: string; sens_db: number; weight_db: number;
  /** FOCUS 0 … 1: the whole band … the voice band only. */
  focus: number; mute: boolean;
  /** In the automix (false: removed, straight through). */
  auto: boolean;
  /** A, B, C: its automixer. X: a ducker (it goes down by duck_db while a person in A … C talks). */
  group: 'A' | 'B' | 'C' | 'X'; duck_db: number;
  /** The mix assigns, BUS 1 … 4. */
  buses: boolean[];
  /** DIALOG: a person talks into it now. */
  dialog: boolean; dbfs: number; gain_db: number;
}
/** One bus as GET /api/a566 gives it. */
export interface Bus { flow: string; out_db: number; dbfs: number }
/** The reply of GET /api/a566. */
export interface A566 { channels: AmCh[]; hold: boolean; nom: Record<string, number>; buses: Bus[]; error: string }

/** The names of the eight modules, in rack order. Why: the same names as the TAP (lib.rs NAMES). */
export const NAMES = ['HOST', 'SIDEKICK', 'GUEST 1', 'GUEST 2', 'GUEST 3', 'GUEST 4', 'REMOTE 1', 'REMOTE 2'];
/** The ranges of WEIGHT and DUCK, dB. Why: the knobs use the same ranges as the TAP. */
export const WEIGHT_MIN = -20, WEIGHT_MAX = 10, DUCK_MIN = -40, DUCK_MAX = 0;
/** The groups: A, B, C automixers; X the ducker. */
export const GROUPS = ['A', 'B', 'C', 'X'] as const;
/** The number of mix assign buses. */
export const BUSES = 4;
/** The outputs of the rack, BUS 1 … 4. Why: an input must not take them (a loop). */
export const OWN = [1, 2, 3, 4].map((j) => `wbs-a566-bus${j}`);

/** Gives input `ch` with the defaults of the TAP. Why: the face draws the rack before the first poll. */
const fresh = (ch: number): AmCh => ({ ch, name: NAMES[ch - 1], flow: '', label: '', sens_db: 0, weight_db: 0, focus: 0.5, mute: false, auto: true, group: 'A', duck_db: -15, buses: [true, false, false, false], dialog: false, dbfs: -120, gain_db: -120 });

/** The state of the rack, its poll and its changes. Why: one client for the whole rack. */
class A566Client {
  s: A566 = { channels: [], hold: true, nom: {}, buses: [], error: '' };
  /** True when the last poll got an answer from the TAP. */
  online = false;
  /** Goes up by 1 at each new state. Why: the view paints only after a change. */
  stamp = 0;
  private listeners = new Set<() => void>();
  private shape = '';
  private timer = new ShownTimer(100, () => void this.poll());
  private busy = false;

  /** Calls `cb` when the shape of the rack changes. Why: the view draws the rack again. */
  onChange(cb: () => void): void { this.listeners.add(cb); }
  /** Calls each listener. */
  private emit(): void { this.listeners.forEach((cb) => cb()); }
  /** Polls only while `el` shows. Why: a hidden view must not load the TAP ("lazy off screen"). */
  watch(el: Element): void { this.timer.watch(el); }
  /** Gives input `n` (1 … 8), or its defaults before the first poll. */
  ch(n: number): AmCh { return this.s.channels.find((c) => c.ch === n) ?? fresh(n); }

  /**
   * Gets GET /api/a566 and tells the listeners when the shape changes. Without the TAP, the rack goes offline once.
   *
   * Why: the lamps and bars change each poll, but the modules are drawn again only on a change of shape.
   */
  private async poll(): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    try {
      const d = await (await fetch(`${DAEMON}/api/a566`, { cache: 'no-store' })).json();
      this.s = { channels: d.channels ?? [], hold: d.hold ?? true, nom: d.nom ?? {}, buses: d.buses ?? [], error: d.error ?? '' };
      this.online = true;
      this.stamp++;
    } catch {
      if (this.online) { this.online = false; this.stamp++; this.shape = ''; this.emit(); }
      else if (!this.shape) { this.shape = 'off'; this.emit(); }
      return;
    } finally {
      this.busy = false;
    }
    // Draw again only when a value other than the lamps and the bars changed.
    const shape = JSON.stringify([this.s.channels.map((c) => [c.flow, c.label, c.mute, c.auto, c.group, c.buses]), this.s.error]);
    if (shape !== this.shape) { this.shape = shape; this.emit(); }
  }

  /** Sends a change ({ch, …}) to the TAP, and shows it at once. Why: the face must not wait for the next poll. */
  set(body: Record<string, unknown>): void {
    if (!this.online) return;
    const c = this.s.channels.find((x) => x.ch === body.ch);
    if (c) Object.assign(c, body);
    this.stamp++;
    void fetch(`${DAEMON}/api/a566`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }).catch(() => {});
  }
}

/** The one client of the A566 rack. */
export const a566 = new A566Client();
