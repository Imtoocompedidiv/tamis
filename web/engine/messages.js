/** Writes rules, conditions and orders the way the engine reads them. */

const FIELD = "\u001f";
const LINE = "\u001e";

/** Control characters separate the parts of a message, so none can be in them. */
const clean = (text) => String(text).replaceAll(/[\u001e\u001f]/g, "");

const line = (...fields) => fields.map(clean).join(FIELD);

const habits = ({ decimalComma, monthFirst } = {}) =>
  [decimalComma && "decimal", monthFirst && "month"].filter(Boolean).join(" ");

/**
 * @typedef {object} Rule
 * @property {number[]} columns
 * @property {"spaces" | "lower" | "upper" | "words" | "blanks" | "emails" | "amounts" | "dates" | "formulas"} name
 * @property {string[]} [settings] Markers of `blanks`; for `amounts`, what a
 *   comma means and the expected currency; for `dates`, `day` or `month`.
 *
 * @param {Rule[]} rules
 */
export const recipe = (rules) =>
  rules.map(({ columns, name, settings = [] }) => line(columns, name, ...settings)).join(LINE);

/**
 * @typedef {object} Condition
 * @property {number | null} column None for any column.
 * @property {boolean} [not]
 * @property {"contains" | "is" | "empty" | "numbers" | "dates" | "not-of" | "remark" | "irregular"} test
 * @property {(string | number)[]} [operands]
 *
 * @param {Condition[]} conditions
 * @param {object[]} columns Overview of the columns.
 */
export const filter = (conditions, columns) =>
  conditions
    .map(({ column, not, test, operands = [] }) =>
      line(not ? "not" : "", column ?? "", habits(columns[column]), test, ...operands),
    )
    .join(LINE);

/** Whole numbers above this one are not all doubles. */
const EXACT = 2 ** 53;

/**
 * Description of the keys that sort by a column, and their width. The width of
 * texts is for the sort to choose.
 *
 * @param {{ column: number, down?: boolean }} sort
 * @param {object} column Overview of the column.
 * @param {string | null} ranks Rank of each value, if they are all known.
 * @param {number} shared Bytes at the start of every text.
 */
export function keyer({ column, down }, { kind, lowest, highest, ...column_ }, ranks, shared) {
  const start = [column, down ? "down" : ""];
  if (["integer", "decimal", "amount"].includes(kind)) {
    const wide = kind === "integer" && Math.max(Math.abs(lowest.value), Math.abs(highest.value)) >= EXACT;
    return { keyer: line(...start, wide ? "wide-numbers" : "numbers", habits(column_)), words: wide ? 2 : 1 };
  }
  if (kind === "date") return { keyer: line(...start, "dates", habits(column_)), words: 1 };
  if (ranks !== null) return { keyer: line(...start, "ranks") + FIELD + ranks, words: 1 };
  return {
    texts: (words) => line(...start, "text", shared, words),
    ascending: (words) => line(column, "", "text", shared, words),
  };
}

/**
 * Number of bars of each histogram that the plans prepare, see `Plan` in the engine.
 * @param {Uint8Array} plans
 */
export function barsOf(plans) {
  const view = new DataView(plans.buffer, plans.byteOffset, plans.byteLength);
  const bars = [];
  // Two habits, a number of bounds, the bounds: eight bytes each.
  for (let at = 0; at < plans.length; ) {
    const bounds = Number(view.getBigUint64(at + 16, true));
    bars.push(Math.max(0, bounds - 1));
    at += 24 + 8 * bounds;
  }
  return bars;
}

/** Keys that are the same for records with the same cells in some columns. */
export const hashes = (columns) => ({ keyer: line(columns, "", "hashes"), words: 2 });
