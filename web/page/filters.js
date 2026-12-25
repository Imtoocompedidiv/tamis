/** The search field and the filters under way, each as a phrase. */

import { button, el, refill } from "./dom.js";
import * as format from "./format.js";
import { words } from "./words.js";

/** Milliseconds without a key before a search starts. */
const PAUSE = 250;

export class Filters {
  constructor(session) {
    this.session = session;
    this.input = el("input", { type: "search", id: "search", autocomplete: "off", spellcheck: false });
    this.label = el("label.visually-hidden", { htmlFor: "search" });
    this.list = el("ul.filters");
    this.element = el("div.filtering", { role: "search" }, this.label, this.input, this.list);
    this.input.addEventListener("input", () => {
      clearTimeout(this.waiting);
      this.waiting = setTimeout(() => this.search(), PAUSE);
    });
    // Whoever leaves the field does not wait.
    this.input.addEventListener("change", () => this.search());
    this.input.addEventListener("keydown", ({ key }) => key === "Enter" && this.search());
  }

  search() {
    clearTimeout(this.waiting);
    const text = this.input.value.trim();
    const { conditions } = this.session.wanted;
    const others = conditions.filter((condition) => !isSearch(condition));
    if (text === (conditions.find(isSearch)?.operands[0] ?? "")) return;
    this.session.want({ conditions: text ? [...others, { column: null, test: "contains", operands: [text] }] : others });
  }

  update() {
    const { session } = this;
    const { search, invert, removeFilter, clearFilters } = words();
    const { conditions } = session.wanted;
    this.label.textContent = this.input.placeholder = search;
    this.input.disabled = !session.file;
    if (!conditions.some(isSearch) && document.activeElement !== this.input) this.input.value = "";
    const set = (changed) => session.want({ conditions: changed });
    refill(
      this.list,
      conditions.map((condition, index) => {
        if (isSearch(condition)) return null;
        const phrase = phraseOf(session, condition);
        return el(
          "li",
          {},
          button(phrase, () => set(conditions.with(index, { ...condition, not: !condition.not })), {
            title: invert,
            "aria-pressed": String(Boolean(condition.not)),
            "data-key": `invert-${index}`,
          }),
          button("×", () => set(conditions.toSpliced(index, 1)), {
            className: "remove",
            "aria-label": removeFilter(phrase),
            "data-key": `remove-${index}`,
          }),
        );
      }),
      conditions.length > 1 && el("li", {}, button(clearFilters, () => set([]), { className: "plain" })),
    );
  }
}

const isSearch = ({ column, test, not }) => column === null && test === "contains" && !not;

/** @param {import("../engine/messages.js").Condition} condition */
export function phraseOf(session, { column, not, test, operands = [] }) {
  const { conditions, anyColumn, kinds, remarks } = words();
  const name = column === null ? anyColumn : session.nameOf(column);
  const phrase = {
    numbers: () => conditions.between(name, ...operands.map((bound) => (bound === "" ? "" : format.value(bound)))),
    dates: () => conditions.between(name, ...operands.map((bound) => (bound === "" ? "" : format.date(bound)))),
    "not-of": () => conditions["not-of"](name, kinds[operands[0]]),
    remark: () => conditions.remark(name, lowerFirst(remarks[operands[0]])),
  }[test] ?? (() => conditions[test](name, operands));
  return not ? conditions.not(phrase()) : phrase();
}

const lowerFirst = (text) => text[0].toLowerCase() + text.slice(1);
