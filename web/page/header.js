/**
 * Head of a column: its name, what it holds in a few words, and its values as
 * piles of grains above the mesh of a sieve. Empty cells have fallen through.
 */

import { el, paper } from "./dom.js";
import * as format from "./format.js";
import { drawLayer, drawPiles } from "./grains.js";
import { words } from "./words.js";

const PILES = 44;
const FALLEN = 12;
const MARGIN = 10;
/** Values shown as piles when a column is not made of numbers. */
const MOST_VALUES = 10;

/** Counts of a column during the first pass, among those of all. */
const COUNTS = 63;

export class Head {
  /** @param {number} column @param {(action: "open" | "sort", column: number) => void} act */
  constructor(column, act) {
    this.column = column;
    this.name = el("span.head-name");
    this.fact = el("span.head-fact");
    this.canvas = el("canvas", { "aria-hidden": "true" });
    this.empties = el("span.head-empties");
    this.sort = el("button.head-sort", { type: "button", tabIndex: -1, onclick: () => act("sort", column) });
    this.element = el(
      "div.head",
      { role: "columnheader", id: `head-${column}`, "aria-colindex": column + 2 },
      el("button.head-open", { type: "button", tabIndex: -1, onclick: () => act("open", column) }, this.name, this.fact, this.canvas, this.empties),
      this.sort,
    );
  }

  /** @param {import("./session.js").Session} session */
  draw(session, width) {
    const { column } = this;
    const { sort } = session.wanted;
    const overview = session.columns[column];
    const direction = sort?.column === column ? (sort.down ? "descending" : "ascending") : null;
    this.name.textContent = session.nameOf(column);
    this.element.title = session.nameOf(column);
    this.fact.textContent = overview ? factOf(overview) : "\u00a0";
    const { sortUp, sortDown, sortNone } = words();
    const next = direction === null ? sortUp : direction === "ascending" ? sortDown : sortNone;
    this.sort.setAttribute("aria-label", `${next} (${session.nameOf(column)})`);
    this.sort.title = next;
    this.sort.dataset.direction = direction ?? "none";
    if (direction) this.element.setAttribute("aria-sort", direction);
    else this.element.removeAttribute("aria-sort");

    const share = overview ? emptyShare(overview) : liveEmptyShare(session, column);
    this.empties.textContent = overview?.empty ? words().empties(format.share(overview.empty, overview.cells)) : "";
    const context = paper(this.canvas, width, PILES + FALLEN);
    const area = { x: MARGIN, y: 0, width: width - 2 * MARGIN, height: PILES - 4 };
    const { counts, kept, flat } = overview ? shapeOf(session, column) : { counts: liveCounts(session, column) };
    if (flat) drawLayer(context, { ...area, y: PILES - 6 }, 1, "grain-2");
    else drawPiles(context, area, counts, kept);
    drawLayer(context, { ...area, y: PILES + 8 }, share, "fallen");
  }
}

const emptyShare = ({ empty, cells }) => (cells ? empty / cells : 0);

/** What a column holds, in a few words. */
export function factOf(overview) {
  const { kind, lowest, highest, distinct, exact } = overview;
  const { kinds, range, values, valuesOf, oneValue, allEmpty } = words();
  if (kind === "empty") return allEmpty;
  if (kind === "date") return range(format.date(lowest.value), format.date(highest.value));
  if (lowest) return range(format.value(lowest.value), format.value(highest.value));
  if (distinct === 1) return oneValue;
  return kind === "boolean" ? kinds.boolean : values(format.count(distinct), exact, valuesOf[kind]);
}

/** Bars of a column, and those of the rows that a filter keeps. */
export function shapeOf({ columns, selection }, column) {
  const all = columns[column];
  const some = selection?.[column];
  // Without numbers in the sample, a column has no scale prepared for them.
  if (all.lowest && all.histogram) {
    // The first and the last bar hold what lies outside the scale, if anything.
    const { counts } = all.histogram;
    const bars = (histogram) => histogram.counts.slice(counts[0] ? 0 : 1, counts.at(-1) ? undefined : -1);
    return { counts: bars(all.histogram), kept: some?.histogram && bars(some.histogram) };
  }
  const top = all.top.slice(0, MOST_VALUES);
  // Values that hardly ever come back make no pile.
  if (!top.length || (!all.exact && top[0].seen * 100 < all.cells)) return { flat: all.cells > all.empty, counts: [] };
  const seen = new Map(some?.top.map(({ text, seen }) => [text, seen]));
  return { counts: top.map(({ seen }) => seen), kept: some && top.map(({ text }) => seen.get(text) ?? 0) };
}

function liveCounts({ counts, file }, column) {
  const from = 1 + column * COUNTS + 1;
  return counts ? counts.subarray(from + 1, from + 1 + file.bars[column]) : [];
}

const liveEmptyShare = ({ counts }, column) => (counts?.[0] ? counts[1 + column * COUNTS] / counts[0] : 0);
