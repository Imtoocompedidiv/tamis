/** How it works, with figures measured on the file that is open. */

import { el } from "./dom.js";
import { section } from "./column.js";
import * as format from "./format.js";
import { words } from "./words.js";

/** @param {{ memory: number, surveys: Int32Array } | null} figures From the engine. */
export function howPanel(session, figures) {
  const text = words();
  const { file, done, threads } = session;
  const line = (name, value, more) => el("tr", {}, el("th", { scope: "row" }, name), el("td", {}, value), el("td", {}, more));
  return [
    text.howText.map((paragraph) => el("p", {}, paragraph)),
    file &&
      section(
        text.measures,
        el(
          "table.facts",
          {},
          el(
            "tbody",
            {},
            // A sort goes over the file several times, so its rate means nothing.
            done.map(({ name, ms }) => line(text.stepDone[name], format.duration(ms), ["readFirst", "filter"].includes(name) && session.rateOf({ ms }) && `${format.size(session.rateOf({ ms }))}/s`)),
            line(text.measureThreads, format.count(threads)),
            figures && line(text.measureMemory, format.size(figures.memory)),
          ),
        ),
        figures && certainty(figures.surveys),
        file.fictional && el("p.note", {}, text.measureFictional),
      ),
    el("p", {}, el("a", { href: "https://github.com/Imtoocompedidiv/tamis" }, text.code)),
  ];
}

function certainty(surveys) {
  const text = words();
  const certain = surveys.filter((bytes) => bytes >= 0).sort();
  if (!certain.length) return null;
  const median = certain[certain.length >> 1];
  return el("p", {}, text.measureCertain(format.count(certain.length), format.count(surveys.length), format.count(median + 1)));
}
