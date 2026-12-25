/**
 * Piles of grains: how the values of a column are spread. Each grain stands for
 * the same number of cells in the whole drawing.
 */

import { colour } from "./dom.js";

/** Pixels between two grains. */
const PITCH = 3.6;
/** Tones of a heap of sand. */
const TONES = ["grain-1", "grain-2", "grain-3"];

/** The same grain always has the same tone. */
const toneOf = (across, up) => (((across * 73_856_093) ^ (up * 19_349_663)) >>> 3) % 3;

/**
 * @param {CanvasRenderingContext2D} context
 * @param {{ x: number, y: number, width: number, height: number }} area
 * @param {ArrayLike<number>} counts Cells of each bar.
 * @param {ArrayLike<number>} [kept] Those that a filter keeps, drawn in front
 *   on a scale of their own, to compare the two shapes.
 */
export function drawPiles(context, { x, y, width, height }, counts, kept) {
  const bars = counts.length;
  if (!bars) return;
  const step = width / bars;
  const across = Math.max(1, Math.floor(step / PITCH));
  const pitch = Math.min(PITCH, step / across);
  const up = Math.floor(height / pitch);
  const left = (bar) => x + bar * step + (step - across * pitch) / 2;

  const pile = (values, paint) => {
    const most = Math.max(...values);
    if (!(most > 0)) return;
    for (let bar = 0; bar < bars; bar++) {
      // Whatever is there has one grain at least.
      const grains = values[bar] > 0 ? Math.max(1, Math.round((values[bar] / most) * across * up)) : 0;
      for (let grain = 0; grain < grains; grain++) {
        const level = Math.floor(grain / across);
        const last = level === Math.floor((grains - 1) / across) ? ((across - 1 - ((grains - 1) % across)) * pitch) / 2 : 0;
        paint(left(bar) + last + ((grain % across) + 0.5) * pitch, y + height - (level + 0.5) * pitch, bar * across + (grain % across), level);
      }
    }
  };

  const paths = TONES.map(() => new Path2D());
  const radius = pitch * 0.44;
  pile(counts, (cx, cy, column, level) => addGrain(paths[toneOf(column, level)], cx, cy, radius));
  context.globalAlpha = kept ? 0.35 : 1;
  paths.forEach((path, tone) => fill(context, path, TONES[tone]));
  context.globalAlpha = 1;
  if (kept) {
    const front = new Path2D();
    pile(kept, (cx, cy) => addGrain(front, cx, cy, radius));
    fill(context, front, "brass");
  }
}

/** A single layer of grains, over a share of the width. */
export function drawLayer(context, { x, y, width }, share, name) {
  const places = Math.floor(width / PITCH);
  const grains = share > 0 ? Math.max(1, Math.round(share * places)) : 0;
  const path = new Path2D();
  for (let grain = 0; grain < grains; grain++) addGrain(path, x + (grain + 0.5) * PITCH, y, PITCH * 0.44);
  fill(context, path, name);
}

function addGrain(path, x, y, radius) {
  path.moveTo(x + radius, y);
  path.arc(x, y, radius, 0, 2 * Math.PI);
}

function fill(context, path, name) {
  context.fillStyle = colour(name);
  context.fill(path);
}
