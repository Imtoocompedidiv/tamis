/**
 * Rules and duplicates. A rule is first tried on the whole file, and shows what
 * it would change before it is applied.
 */

import { section } from "./column.js";
import { button, el, onOneLine } from "./dom.js";
import * as format from "./format.js";
import { words } from "./words.js";

/** Ways to say that nothing is known. */
const MARKERS = ["N/A", "NA", "#N/A", "NULL", "none", "nan", "néant", "n.c.", "-", "--", "?"];
const SIGNS = { euro: ["€", "EUR"], dollar: ["$", "USD"], pound: ["£", "GBP"], franc: ["CHF"] };

/**
 * @param {import("./session.js").Session} session
 * @param {(column: number) => void} reveal Shows a column in the table.
 */
export function cleaningPanel(session, reveal) {
  const text = words();
  return [
    el("p", {}, text.cleanIntro),
    session.wanted.draft ? trial(session, reveal) : suggestions(session),
    applied(session),
    duplicates(session),
  ];
}

/** Rules that the profile of the columns calls for. */
export function proposals({ columns, wanted }) {
  const found = [];
  columns.forEach(({ kind, kinds, remarks, top, lowest, highest, decimalComma, monthFirst }, column) => {
    const propose = (name, count, settings = []) => {
      const known = wanted.rules.some((rule) => rule.name === name && rule.columns.includes(column));
      if (count > 0 && !known) found.push({ rule: { name, columns: [column], settings }, count });
    };
    const blanks = top.filter(({ text }) => MARKERS.some((marker) => marker.toLowerCase() === text.trim().toLowerCase()));
    propose("blanks", blanks.reduce((sum, { seen }) => sum + seen, 0), MARKERS);
    if (kind === "email") propose("emails", Math.max(remarks.capitals, remarks.padded));
    else if (kind === "amount") {
      const comma = decimalComma ? "decimal" : remarks.eitherNumber ? "" : "grouping";
      const texts = [...top.map(({ text }) => text), lowest.text, highest.text].join(" ");
      const currency = Object.keys(SIGNS).find((name) => SIGNS[name].some((sign) => texts.includes(sign))) ?? "euro";
      propose("amounts", kinds.amount, [comma, currency]);
    } else if (kind === "date") {
      const order = monthFirst ? "month" : remarks.dayFirst || !remarks.eitherDate ? "day" : "";
      propose("dates", remarks.otherDate, [order]);
    } else if (kind === "text") propose("spaces", remarks.padded);
  });
  return found;
}

function suggestions(session) {
  const text = words();
  const found = proposals(session);
  const draft = (rule) => session.want({ draft: rule });
  const { file } = session;
  return section(
    text.proposed,
    found.length
      ? el(
          "ul.proposals",
          {},
          found.map(({ rule, count }, index) =>
            el(
              "li",
              {},
              el("span", {}, el("strong", {}, session.nameOf(rule.columns[0])), el("span.count", {}, text.cells(format.count(count))), el("br"), text.rules[rule.name]),
              button(text.tryRule, () => draft(rule), { "data-key": `try-${index}`, "aria-label": `${text.tryRule}, ${session.nameOf(rule.columns[0])}, ${text.rules[rule.name]}` }),
            ),
          ),
        )
      : el("p.note", {}, text.nothingProposed),
    button(text.otherRule, () => draft({ name: "spaces", columns: file.names.map((_, column) => column), settings: [] }), { "data-key": "other", className: "plain" }),
  );
}

/** The rule on trial: its settings, and what it does to the file. */
function trial(session, reveal) {
  const text = words();
  const { draft, rules } = session.wanted;
  const change = (part) => session.want({ draft: { ...draft, ...part } });
  const setting = (index, value) => change({ settings: Object.assign([...draft.settings], { [index]: value }) });
  const { name, settings } = draft;
  const apply = () => {
    session.want({ rules: [...rules, draft], draft: null });
    reveal(draft.columns[0]);
  };
  return section(
    text.rules[name],
    text.ruleNotes[name] && el("p.note", {}, text.ruleNotes[name]),
    session.tallies ? outcome(session.tallies) : el("p", { role: "status" }, text.counting),
    el(
      "div.actions",
      {},
      button(text.apply, apply, { className: "main", disabled: !session.tallies?.changed, "data-key": "apply" }),
      button(text.cancel, () => session.want({ draft: null }), { "data-key": "cancel" }),
    ),
    el(
      "div.fields",
      {},
      choice("rule", text.rule, text.rules, name, (value) => change({ name: value, settings: value === "blanks" ? MARKERS : [] })),
      name === "amounts" && [
        choice("comma", text.comma, text.commas, settings[0] ?? "", (value) => setting(0, value)),
        choice("currency", text.currency, text.currencies, settings[1] ?? "", (value) => setting(1, value)),
      ],
      name === "dates" && choice("order", text.order, text.orders, settings[0] ?? "", (value) => setting(0, value)),
      tickColumns(session, "draft", draft.columns, (columns) => change({ columns })),
    ),
  );
}

function outcome({ changed, unreadable, examples, refused }) {
  const text = words();
  const cell = (value) => el("td", {}, value === "" ? el("i", {}, text.emptyCell) : onOneLine(value));
  const table = (caption, rows) => el("table.examples", {}, el("caption", {}, caption), el("tbody", {}, rows.map((cells) => el("tr", {}, cells.map(cell)))));
  return [
    el("p", { role: "status" }, el("strong", {}, text.wouldChange(format.count(changed))), ". ", unreadable > 0 && `${text.wouldRefuse(format.count(unreadable))}.`),
    examples.length > 0 && table(text.changes, examples.map(({ before, after }) => [before, after])),
    refused.length > 0 && table(text.left, refused.map(({ before }) => [before])),
  ];
}

function applied(session) {
  const text = words();
  const { rules } = session.wanted;
  return section(
    text.applied,
    rules.length
      ? el(
          "ol.rules",
          {},
          rules.map((rule, index) =>
            el(
              "li",
              {},
              el("span", {}, text.ruleOn(text.rules[rule.name], rule.columns.map((column) => session.nameOf(column)).join(", "))),
              button(text.remove, () => session.want({ rules: rules.toSpliced(index, 1) }), { "data-key": `rule-${index}` }),
            ),
          ),
        )
      : el("p.note", {}, text.noneApplied),
  );
}

/** Columns ticked for the next search of duplicates, by file. */
const ticked = new WeakMap();

/** All columns but the identifiers: a row entered twice has two of them. */
const comparable = ({ file, columns }) =>
  file.names
    .map((_, column) => column)
    .filter((column) => !columns[column] || columns[column].distinct < 0.97 * (columns[column].cells - columns[column].empty));

function duplicates(session) {
  const text = words();
  const { unique } = session.wanted;
  const { file } = session;
  const columns = unique.length ? unique : (ticked.get(file) ?? comparable(session));
  const searching = session.step?.name === "duplicates";
  return section(
    text.duplicatesTitle,
    el("p.note", {}, text.duplicatesText),
    tickColumns(session, "unique", columns, (chosen) => {
      ticked.set(file, chosen);
      if (unique.length) session.want({ unique: chosen });
      else session.onChange();
    }),
    unique.length > 0 && !searching && el("p", { role: "status" }, text.duplicatesRemoved(format.count(session.duplicates))),
    el(
      "div.actions",
      {},
      unique.length > 0
        ? button(text.restore, () => session.want({ unique: [] }), { "data-key": "unique" })
        : button(text.removeDuplicates, () => session.want({ unique: columns }), { "data-key": "unique", disabled: !columns.length }),
    ),
  );
}

function choice(key, label, options, value, onChange) {
  const id = `choice-${key}`;
  const select = el(
    "select",
    { id, "data-key": id, onchange: () => onChange(select.value) },
    Object.entries(options).map(([name, text]) => el("option", { value: name, selected: name === value }, text)),
  );
  return el("p.field", {}, el("label", { htmlFor: id }, label), select);
}

function tickColumns(session, key, chosen, onChange) {
  return el(
    "fieldset.columns",
    {},
    el("legend", {}, words().onColumns),
    session.file.names.map((_, column) =>
      el(
        "label",
        {},
        el("input", {
          type: "checkbox",
          checked: chosen.includes(column),
          "data-key": `${key}-${column}`,
          onchange: ({ target }) =>
            onChange((target.checked ? [...chosen, column] : chosen.filter((other) => other !== column)).sort((a, b) => a - b)),
        }),
        session.nameOf(column),
      ),
    ),
  );
}
