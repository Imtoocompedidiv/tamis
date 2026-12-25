/** What a column holds, in detail, and how to filter or sort by it. */

import { button, el, onOneLine, paper } from "./dom.js";
import * as format from "./format.js";
import { drawPiles } from "./grains.js";
import { factOf, shapeOf } from "./header.js";
import { words } from "./words.js";

const [WIDTH, HEIGHT, MARGIN] = [312, 130, 6];
const NUMBERS = ["integer", "decimal", "amount"];

/** @param {import("./session.js").Session} session @param {number} column */
export function columnPanel(session, column) {
  const overview = session.columns[column];
  const text = words();
  if (!overview) return [el("p", {}, text.steps.read)];
  return [
    el("p.what", {}, `${text.kinds[overview.kind]}, ${factOf(overview)}`),
    el("div.actions", {}, sortButtons(session, column)),
    overview.lowest && overview.histogram && distribution(session, column, overview),
    facts(session, column, overview),
    oddities(session, column, overview),
    frequent(session, column, overview),
  ];
}

function sortButtons(session, column) {
  const { sortUp, sortDown, sortNone } = words();
  const { sort } = session.wanted;
  const pressed = (down) => String(sort?.column === column && Boolean(sort.down) === down);
  return [
    button(sortUp, () => session.want({ sort: { column, down: false } }), { "aria-pressed": pressed(false), "data-key": "up" }),
    button(sortDown, () => session.want({ sort: { column, down: true } }), { "aria-pressed": pressed(true), "data-key": "down" }),
    sort?.column === column && button(sortNone, () => session.want({ sort: null }), { className: "plain", "data-key": "none" }),
  ];
}

/** The histogram. Dragging over it gives the bounds of a filter. */
function distribution(session, column, { kind, histogram, lowest, highest }) {
  const text = words();
  const dates = kind === "date";
  const show = dates ? format.date : format.value;
  const { counts, kept } = shapeOf(session, column);
  const canvas = el("canvas.histogram", { role: "img", "aria-label": `${text.distribution}, ${text.range(show(lowest.value), show(highest.value))}` });
  const shade = el("span.shade", { hidden: true });
  const area = { x: MARGIN, y: 0, width: WIDTH - 2 * MARGIN, height: HEIGHT };
  drawPiles(paper(canvas, WIDTH, HEIGHT + 2), area, counts, kept);

  // The bars at both ends hold what lies outside the scale, if anything.
  const bounds = [histogram.counts[0] ? lowest.value : null, ...histogram.bounds, histogram.counts.at(-1) ? highest.value : null].filter((bound) => bound !== null);
  const step = area.width / counts.length;
  const field = (name) => el("input", { type: "text", inputMode: dates ? "text" : "decimal", id: `bound-${name}`, "data-key": name, placeholder: show(name === "from" ? lowest.value : highest.value) });
  const [from, to] = [field("from"), field("to")];
  const set = (input, value) => {
    input.value = dates ? new Date(value * 1000).toISOString().slice(0, 10) : String(Number(value.toPrecision(12)));
  };

  let start = null;
  const barAt = ({ clientX }) => Math.max(0, Math.min(counts.length - 1, Math.floor((clientX - canvas.getBoundingClientRect().left - MARGIN) / step)));
  const drag = (event) => {
    if (start === null) return;
    const [low, high] = [start, barAt(event)].sort((a, b) => a - b);
    shade.hidden = false;
    shade.style.left = `${MARGIN + low * step}px`;
    shade.style.width = `${(high - low + 1) * step}px`;
    set(from, bounds[low]);
    set(to, bounds[high + 1]);
  };
  canvas.addEventListener("pointerdown", (event) => {
    canvas.setPointerCapture(event.pointerId);
    start = barAt(event);
    drag(event);
  });
  canvas.addEventListener("pointermove", drag);
  canvas.addEventListener("pointerup", () => (start = null));

  const keep = (event) => {
    event.preventDefault();
    const range = [from, to].map(({ value }) => boundOf(value, dates));
    // The end of a range of dates is a whole day.
    if (dates && range[1] !== "") range[1] += 86_399;
    if (range.some((bound) => bound !== "")) session.keep({ column, test: dates ? "dates" : "numbers", operands: range });
  };
  return section(
    text.distribution,
    el("div.drawing", {}, canvas, shade),
    el("p.ends", {}, (dates ? [0, 0.5, 1] : [0, 0.25, 0.5, 0.75, 1]).map((share) => el("span", {}, show(bounds[Math.round(share * counts.length)])))),
    el("p.note", {}, text.distributionNote, " ", kept && text.distributionKept),
    el(
      "form.range",
      { onsubmit: keep },
      el("label", { htmlFor: "bound-from" }, text.from),
      from,
      el("label", { htmlFor: "bound-to" }, text.to),
      to,
      el("button", { type: "submit" }, text.keepRange),
    ),
  );
}

/** A bound as typed, with a comma or a point. Empty if it makes no sense. */
function boundOf(typed, dates) {
  const text = typed.trim();
  if (!text) return "";
  const value = dates ? Date.parse(`${text}T00:00:00Z`) / 1000 : Number(text.replaceAll(/[\s\u202f\u00a0]/g, "").replace(",", "."));
  return Number.isNaN(value) ? "" : value;
}

function facts(session, column, overview) {
  const text = words();
  const { kind, cells, empty, exceptions, distinct, exact, lowest, highest, mean, longest } = overview;
  const dates = kind === "date";
  const show = dates ? format.date : format.value;
  const keep = (test, operands) => button(text.see, () => session.keep({ column, test, operands }), { className: "plain", "data-key": test });
  const line = (name, value, more) => el("tr", {}, el("th", { scope: "row" }, name), el("td", {}, value), el("td", {}, more));
  return section(
    text.facts,
    el(
      "table.facts",
      {},
      el(
        "tbody",
        {},
        line(text.filled, format.count(cells - empty), format.share(cells - empty, cells)),
        empty > 0 && line(text.empty, format.count(empty), keep("empty", [])),
        exceptions > 0 && line(text.exceptions(text.kinds[kind]), format.count(exceptions), keep("not-of", [kind])),
        line(text.distinct, exact ? format.count(distinct) : text.about(format.count(distinct))),
        lowest && line(dates ? text.first : text.lowest, show(lowest.value)),
        highest && line(dates ? text.last : text.highest, show(highest.value)),
        NUMBERS.includes(kind) && mean !== null && line(text.mean, format.value(mean)),
        line(text.longest, text.bytes(format.count(longest))),
      ),
    ),
    !exact && el("p.note", {}, text.aboutNote),
  );
}

/** Signs that a rule may be needed, or that the file mixes two habits. */
function oddities(session, column, { kind, remarks }) {
  const text = words();
  // A decimal point is only worth a word next to decimal commas.
  const told = Object.keys(text.remarks).filter(
    (name) => remarks[name] > 0 && (name !== "english" || remarks.french > 0) && (name !== "dayFirst" || remarks.monthFirst > 0 || kind === "date"),
  );
  if (!told.length) return null;
  return section(
    text.oddities,
    el(
      "table.facts",
      {},
      el(
        "tbody",
        {},
        told.map((name) =>
          el(
            "tr",
            {},
            el("th", { scope: "row" }, text.remarks[name]),
            el("td", {}, format.count(remarks[name])),
            el("td", {}, button(text.see, () => session.keep({ column, test: "remark", operands: [name] }), { className: "plain", "data-key": name })),
          ),
        ),
      ),
    ),
  );
}

function frequent(session, column, { top, cells }) {
  const text = words();
  const known = top.filter(({ seen }) => seen > 1);
  if (!known.length) return section(text.frequent, el("p.note", {}, text.noFrequent));
  return section(
    text.frequent,
    el("p.note", {}, text.frequentNote),
    el(
      "ol.values",
      {},
      known.map(({ text: value, seen }, index) => {
        const row = button(
          [el("span.value", {}, onOneLine(value)), el("span.seen", {}, format.share(seen, cells))],
          () => session.keep({ column, test: "is", operands: [value] }),
          { "data-key": `value-${index}` },
        );
        row.style.setProperty("--share", seen / known[0].seen);
        return el("li", {}, row);
      }),
    ),
  );
}

export const section = (title, ...children) => el("section", {}, el("h3", {}, title), ...children);
