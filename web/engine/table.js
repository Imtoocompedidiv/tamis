/**
 * A CSV file as a table: what is known about it, and what it takes to learn
 * the rest. The table never holds the file. It holds a sparse index, masks of
 * one bit per record, and an order of four bytes per record when it is sorted.
 *
 * What the user wants is a state: rules, columns without repetitions, a filter,
 * an order. Each layer is a pass over the file whose result depends on some
 * parts of that state, and is made again when they change.
 *
 * @typedef {object} Portion A stretch of the file.
 * @property {number} from
 * @property {number} to
 * @property {number} entry State at its first byte.
 * @property {number} records Records that start in it.
 * @property {number} base Number of the first one in the file.
 * @property {Uint32Array} marks A record and its offset, every 32 KiB.
 *
 * @typedef {{ hidden?: Uint8Array, only?: Uint8Array }} Mask
 *   Records to leave out of a pass, or the only ones to take.
 */

import { countBits, hasBit, maskFor, rankBit, setBit, sliceBits } from "./bits.js";
import * as messages from "./messages.js";
import { sizeOf } from "./source.js";
import { findRepeated, sortTexts, sortValues } from "./sorting.js";

/** Bytes of a stretch. Small files have small ones, to show something sooner. */
const STRETCH = 4 << 20;
const SMALLEST_STRETCH = 1 << 20;
const STRETCHES = 256;

/** Bytes that decide the dialect, and excerpts that decide the histograms. */
const HEAD = 256 << 10;
const EXCERPT = 32 << 10;
const EXCERPTS = 32;

/** Records are numbered with 31 bits. */
const MOST_RECORDS = 2 ** 31;

/** Bytes read at once to show neighbouring records. */
const WINDOW = 1 << 20;

const DELIMITERS = [",", ";", "\t", "|"];
/** The state between two records, see `State` in the engine. */
const BETWEEN = 0;

/** A file that cannot be read as CSV. `reason` is a word for the page. */
export class Refusal extends Error {
  constructor(reason) {
    super(`This file cannot be read: ${reason}`);
    this.reason = reason;
  }
}

export class Table {
  /**
   * @param {object} means
   * @param {import("./crew.js").Crew} means.crew
   * @param {import("./hand.js").Hand} means.hand For short tasks.
   * @param {(event: object) => void} [means.tell] Receives what the page shows
   *   while a pass is under way.
   * @param {number} [means.stretch] Bytes per stretch, for the tests.
   * @param {number} [means.budget] Bytes for the keys of a sort.
   */
  constructor({ crew, hand, tell = () => {}, stretch, budget }) {
    Object.assign(this, { crew, hand, tell, stretch, budget });
    this.wanted = { rules: [], unique: [], conditions: [], sort: null, draft: null };
    /** Part of the wanted state that each layer was made from. */
    this.made = {};
    /** Overview of the columns, then of the records that the filter keeps. */
    this.columns = [];
    this.selection = null;
    /** Records that repeat another one: one bit each, and their number. */
    this.duplicates = null;
    /** Records that the filter keeps in each stretch, and their number. */
    this.matches = null;
    /** Numbers of the records in the order of a column. */
    this.order = null;
    /** Tasks of the hand, one after the other. */
    this.turn = Promise.resolve();
  }

  /**
   * Learns how the file is written.
   *
   * @param {import("./source.js").Description} description
   * @param {{ delimiter?: string, encoding?: string, header?: boolean }} [chosen]
   *   What the user knows better.
   */
  async open(description, chosen = {}) {
    this.size = sizeOf(description);
    if (this.size === 0) throw new Refusal("empty");
    this.hand.open(description);
    const { module } = this.hand;
    const { call } = module;
    const head = Math.min(this.size, HEAD);
    await this.hand.read(0, head, () => call.input(head));
    const guess = call.guess(head);
    if (guess < 0) throw new Refusal(guess === -1 ? "utf-16" : "binary");
    this.dialect = {
      delimiter: String.fromCharCode(guess & 0xff),
      encoding: guess & 0x100 ? "windows-1252" : "utf-8",
      header: (guess & 0x200) !== 0,
      ...chosen,
    };
    if (!DELIMITERS.includes(this.dialect.delimiter)) throw new Refusal("delimiter");
    this.start = guess & 0x400 ? 3 : 0;

    const { delimiter, encoding, header } = this.dialect;
    const first = await this.show({ delimiter, encoding, recipe: "" }, [0], 200, { from: this.start, to: this.start + head });
    if (!first.length) throw new Refusal("empty");
    this.width = first[0].length;
    this.names = first[0].map((cell) => (header ? (cell.text ?? cell) : ""));
    this.plans = await this.sample();

    this.stretches = [];
    const stretch =
      this.stretch ?? Math.min(STRETCH, SMALLEST_STRETCH * Math.ceil(this.size / STRETCHES / SMALLEST_STRETCH));
    for (let from = this.start; from < this.size; ) {
      const to = Math.min(this.size, (Math.floor(from / stretch) + 1) * stretch);
      this.stretches.push({ from, to, records: 0 });
      from = to;
    }
    /** Bytes after which each stretch no longer depends on where it starts. */
    this.surveys = new Int32Array(this.stretches.length).fill(-1);
    /** Stretches indexed so far, without a gap, and their records. */
    this.indexed = 0;
    this.records = 0;
    this.kept = [];
    this.starts = [0];
    await this.crew.open(description);
  }

  /** Looks at a few places to choose the histograms. */
  async sample() {
    const { module } = this.hand;
    const { delimiter, encoding } = this.dialect;
    module.call.sample_start(delimiter.charCodeAt(0), encoding === "windows-1252" ? 1 : 0, this.width);
    const length = Math.min(EXCERPT, this.size);
    const count = Math.min(EXCERPTS, Math.ceil(this.size / length));
    for (let index = 0; index < count; index++) {
      const from = Math.floor(((this.size - length) * index) / Math.max(1, count - 1));
      await this.hand.read(from, length, () => module.call.input(length));
      module.call.sample_add(length);
    }
    module.call.show_plans();
    return module.take();
  }

  // What the user wants.

  /**
   * Changes a part of the state, and makes again the layers that depend on it.
   * Resolves once everything is up to date.
   */
  async want(change = {}) {
    Object.assign(this.wanted, change);
    // Something else than a layer is under way.
    while (this.running && !this.running.layers) await this.running.end;
    if (!this.running) {
      this.running = { layers: true };
      this.running.end = this.catchUp();
    } else if (this.running.name && this.keyOf(this.running.name) !== this.running.key) {
      this.running.controller.abort();
    }
    return this.running.end;
  }

  async catchUp() {
    await null;
    try {
      for (let name; !this.closed && (name = LAYERS.find((name) => this.made[name] !== this.keyOf(name))); ) {
        const controller = new AbortController();
        const key = this.keyOf(name);
        Object.assign(this.running, { name, key, controller });
        // A layer that is interrupted is neither the old one nor the new one.
        this.made[name] = undefined;
        const start = performance.now();
        try {
          await this[name](controller.signal);
          this.made[name] = key;
          const { columns, selection, tallies } = this;
          const ms = performance.now() - start;
          this.tell({ type: "layer", name, ms, ...this.state(), columns, selection, tallies });
        } catch (error) {
          if (!controller.signal.aborted) throw error;
        }
      }
    } finally {
      this.running = null;
    }
  }

  /** Does something else with the crew. Changes wait until it is done. */
  async exclusive(work) {
    while (this.running) await this.running.end;
    const done = Promise.resolve().then(work);
    this.running = { end: done.catch(() => {}).then(() => (this.running = null)) };
    return done;
  }

  /** Stops the pass under way, for good. */
  async close() {
    this.closed = true;
    this.running?.controller?.abort();
    await this.running?.end.catch(() => {});
  }

  /** The part of the wanted state on which a layer depends, as text. */
  keyOf(name) {
    const { rules, unique, conditions, sort, draft } = this.wanted;
    const touching = (columns) => rules.filter((rule) => rule.columns.some((column) => columns.includes(column)));
    const parts = {
      readFirst: [],
      findDuplicates: unique.length ? [unique, touching(unique)] : null,
      profileAll: [rules, unique, touching(unique)],
      filter: conditions.length ? [conditions, rules, unique] : null,
      sort: sort && [sort, touching([sort.column]), conditions, conditions.length ? rules : [], unique, touching(unique)],
      preview: draft && [draft, rules],
      profileSelection: conditions.length ? [conditions, rules, unique] : null,
    };
    return JSON.stringify(parts[name]);
  }

  get view() {
    const { delimiter, encoding } = this.dialect;
    return { delimiter, encoding, recipe: messages.recipe(this.wanted.rules) };
  }

  /** What changes while a pass is under way. */
  state() {
    return {
      rows: this.rows,
      records: this.records - (this.dialect.header ? 1 : 0),
      duplicates: this.duplicates?.count ?? 0,
      mesh: this.mesh(),
      busy: this.crew.busy.filter((from) => from !== null).map((from) => this.stretches.findIndex((stretch) => stretch.from === from)),
    };
  }

  /** Share of the records of each stretch that are shown: 0 to 254, or 255 if it was not read yet. */
  mesh() {
    return Uint8Array.from(this.stretches, ({ records, marks }, index) => {
      if (!marks || index >= this.kept.length) return 255;
      // A few records among many still show.
      return Math.ceil((254 * this.kept[index]) / Math.max(1, records));
    });
  }

  // Which records are left.

  /**
   * Records of a stretch before any filter: neither the header nor repetitions.
   * @returns {Mask}
   */
  base(index) {
    const { records, base } = this.stretches[index];
    if (this.duplicates) return { hidden: sliceBits(this.duplicates.bits, base, records) };
    return index === 0 && this.dialect.header ? { hidden: Uint8Array.of(1) } : {};
  }

  /** @returns {Mask | null} Records of a stretch that the filter keeps. */
  mask(index) {
    const { matches } = this;
    if (!matches) return this.base(index);
    return matches[index].count > 0 ? { only: matches[index].found } : null;
  }

  /** Counts what is left in the stretches known without a gap. */
  count() {
    const { matches, duplicates } = this;
    while (this.kept.length < this.indexed) {
      const index = this.kept.length;
      if (matches && !matches[index]) break;
      const { records } = this.stretches[index];
      const header = index === 0 && this.dialect.header ? 1 : 0;
      const hidden = duplicates ? countBits(this.base(index).hidden) : header;
      const kept = matches ? matches[index].count : records - hidden;
      this.kept.push(kept);
      this.starts.push(this.starts.at(-1) + kept);
    }
  }

  recount() {
    [this.kept, this.starts] = [[], [0]];
    this.count();
  }

  get rows() {
    return this.order ? this.order.length : this.starts.at(-1);
  }

  /** Number in the file of the record shown at each place. */
  recordsAt(from, to) {
    if (this.order) return [...this.order.subarray(from, to)];
    const records = [];
    let index = lastAtMost(this.starts, from);
    while (records.length < to - from && index < this.kept.length) {
      const place = from + records.length - this.starts[index];
      const { base, records: count } = this.stretches[index];
      const { hidden, only } = this.mask(index) ?? { only: maskFor(count) };
      let seen = 0;
      if (!hidden && !only) {
        for (let at = place; at < count && records.length < to - from; at++) records.push(base + at);
      } else {
        for (let at = 0; at < count && records.length < to - from; at++) {
          if (hasBit(only ?? hidden, at) !== (only ? 1 : 0)) continue;
          if (seen++ >= place) records.push(base + at);
        }
      }
      index++;
    }
    return records;
  }

  /** Place of a record, or of the next one shown if it is hidden. */
  placeOf(record) {
    if (this.order) return Math.max(0, this.order.indexOf(record));
    const index = this.stretchOf(record);
    const at = record - this.stretches[index].base;
    const { hidden, only } = this.mask(index) ?? { only: maskFor(0) };
    const before = only ? rankBit(only, at) : at - (hidden ? rankBit(hidden, at) : 0);
    return Math.min(this.starts[index] + before, this.rows - 1);
  }

  /** Index of the stretch where a record starts. */
  stretchOf(record) {
    let low = 0;
    let high = this.indexed - 1;
    while (low < high) {
      const middle = (low + high + 1) >> 1;
      if (this.stretches[middle].base <= record) low = middle;
      else high = middle - 1;
    }
    return low;
  }

  /** Bytes of a record, about: the mean between the two marks around it. */
  sizeOf(record) {
    const { from, to, base, records, marks } = this.stretches[this.stretchOf(record)];
    const mark = lastMark(marks, record - base);
    const last = mark + 2 >= marks.length;
    const [next, end] = last ? [records, to - from] : [marks[mark + 2], marks[mark + 3]];
    return (end - marks[mark + 1]) / (next - marks[mark]);
  }

  // Text of the records.

  /**
   * @param {number} from
   * @param {number} to
   * @returns {Promise<{ record: number, stretch: number, cells: (string | object)[] }[]>}
   */
  async window(from, to, longest = 200) {
    const records = this.recordsAt(from, Math.min(to, this.rows));
    const cells = await this.cells(records, longest);
    return records.map((record) => ({ record, stretch: this.stretchOf(record), cells: cells.get(record) }));
  }

  /** Cells of records given by their numbers, in any order. */
  async cells(records, longest, view = this.view) {
    const found = new Map();
    for (const part of this.reads(Uint32Array.from(records).sort())) {
      const { base, first, from, to } = part;
      const rows = await this.show(view, part.records.map((record) => record - base - first), longest, { from, to });
      rows.forEach((row, index) => found.set(part.records[index], row));
    }
    return found;
  }

  /** Groups sorted records into parts of the file to read. */
  reads(records) {
    const parts = [];
    for (const record of records) {
      const { from, to, base, marks } = this.stretches[this.stretchOf(record)];
      const mark = lastMark(marks, record - base);
      const end = mark + 2 < marks.length ? from + marks[mark + 3] : to;
      const last = parts.at(-1);
      if (last && last.base === base && from + marks[mark + 1] <= last.to && end - last.from <= WINDOW) {
        last.to = end;
        last.records.push(record);
      } else {
        parts.push({ base, first: marks[mark], from: from + marks[mark + 1], to: end, records: [record] });
      }
    }
    return parts;
  }

  /** Has the hand read a few records, once it is free. */
  show(view, records, longest, { from, to }) {
    return this.alone(() => {
      this.hand.prepare(view, { name: "show", records: Uint32Array.from(records), longest });
      return this.hand.stretch({ from, to: Math.min(to, this.size), entry: BETWEEN });
    });
  }

  /** Does something with the hand when it has finished what it was doing. */
  alone(work) {
    const done = this.turn.then(work);
    this.turn = done.catch(() => {});
    return done;
  }

  // Passes over the whole file.

  /** Tells the page how far a pass is, from time to time. */
  progress(step) {
    let last = 0;
    return (share, more) => {
      const now = performance.now();
      if (share < 1 && now - last < 80) return;
      last = now;
      this.tell({ type: "progress", step, share, ...this.state(), ...more?.() });
    };
  }

  /**
   * First pass: follows the quotes from one stretch to the next, builds the
   * index and the profile.
   */
  async readFirst(signal) {
    const { stretches } = this;
    const entries = new Entries(stretches);
    const header = this.dialect.header ? { hidden: Uint8Array.of(1) } : {};
    try {
      this.columns = await this.profile("read", 0, signal, {
        stretch: (index) => ({ from: stretches[index].from, to: stretches[index].to, ...(index === 0 && header) }),
        surveyed: (index, passage, certain) => {
          this.surveys[index] = certain;
          return entries.surveyed(index, passage);
        },
        settle: (index, { records, marks }) =>
          this.learn(index, { entry: entries.at(index), records, marks: marks.slice() }),
      });
    } catch (error) {
      entries.fail(error);
      throw error;
    }
    if (!this.wanted.rules.length && !this.wanted.unique.length) this.made.profileAll = this.keyOf("profileAll");
  }

  /** Takes note of a stretch read for the first time. */
  learn(index, known) {
    Object.assign(this.stretches[index], known);
    while (this.stretches[this.indexed]?.marks) {
      const stretch = this.stretches[this.indexed++];
      stretch.base = this.records;
      this.records += stretch.records;
      if (this.records > MOST_RECORDS) throw new Refusal("rows");
    }
    this.count();
  }

  async profileAll(signal) {
    this.columns = await this.profile("profile", 0, signal, { stretch: this.given((index) => this.base(index)) });
  }

  async profileSelection(signal) {
    this.selection = this.matches
      ? await this.profile("select", 1, signal, { stretch: this.given((index) => this.mask(index)) })
      : null;
  }

  /** What to give to the crew for a stretch, once the index is made. */
  given(mask) {
    return (index) => {
      const taken = mask(index);
      const { from, to, entry, base } = this.stretches[index];
      return taken && { from, to, entry, base, ...taken };
    };
  }

  /** Overview number `which` of the records that a pass takes. */
  async profile(step, which, signal, { stretch, surveyed, settle }) {
    const { stretches, view, plans } = this;
    const progress = this.progress(step);
    /** Last counts of each hand. */
    const counts = [];
    let bytes = 0;
    const profiles = await this.crew.pass({
      view,
      task: { name: "profile", plans },
      count: stretches.length,
      stretch,
      surveyed,
      settle: (index, result, hand) => {
        settle?.(index, result);
        bytes += stretches[index].to - stretches[index].from;
        counts[hand] = result.progress.slice();
        progress(bytes / (this.size - this.start), () => ({ counts: add(counts) }));
      },
      signal,
    });
    return this.alone(() => {
      const { module } = this.hand;
      module.configure(view);
      module.call.overview(which, module.put(plans));
      for (const profile of profiles) {
        if (!module.call.absorb(which, module.put(profile))) throw new Error("A profile was damaged");
      }
      module.call.show_overview(which);
      return JSON.parse(module.takeText()).columns;
    });
  }

  async findDuplicates(signal) {
    const { unique } = this.wanted;
    let duplicates = null;
    if (unique.length) {
      duplicates = { bits: maskFor(this.records), count: 0 };
      if (this.dialect.header) setBit(duplicates.bits, 0);
      this.duplicates = null;
      await findRepeated(this.sorting(messages.hashes(unique), "duplicates", signal, null), (record) => {
        setBit(duplicates.bits, record);
        duplicates.count++;
      });
    }
    this.duplicates = duplicates;
    this.recount();
  }

  async filter(signal) {
    const { conditions } = this.wanted;
    // Matches appear as they are found, in the order of the file.
    this.order = null;
    this.made.sort = undefined;
    this.matches = conditions.length ? [] : null;
    this.recount();
    if (!conditions.length) return;
    const progress = this.progress("filter");
    let done = 0;
    await this.crew.pass({
      view: this.view,
      task: { name: "filter", conditions: messages.filter(conditions, this.columns) },
      count: this.stretches.length,
      stretch: this.given((index) => this.base(index)),
      settle: (index, { count, found }) => {
        this.matches[index] = { count, found: found.slice() };
        this.count();
        progress(++done / this.stretches.length);
      },
      signal,
    });
  }

  async sort(signal) {
    const { sort } = this.wanted;
    if (!sort) {
      this.order = null;
      return;
    }
    const keys = await this.alone(() => {
      const { module } = this.hand;
      const ranks = module.call.show_ranks(sort.column) ? module.takeText() : null;
      return messages.keyer(sort, this.columns[sort.column], ranks, module.call.shared(sort.column));
    });
    const sorting = this.sorting(keys, "sort", signal, this.matches);
    this.order = await (keys.texts ? sortTexts(sorting) : sortValues(sorting));
  }

  /** @returns {import("./sorting.js").Order} */
  sorting(keys, step, signal, matches) {
    const header = this.dialect.header ? 1 : 0;
    return {
      ...keys,
      crew: this.crew,
      view: this.view,
      stretches: this.stretches,
      mask: matches ? (index) => this.mask(index) : (index) => this.base(index),
      total: matches ? this.starts.at(-1) : this.records - (this.duplicates?.count ?? 0) - header,
      budget: this.budget,
      progress: this.progress(step),
      signal,
    };
  }

  /** Counts what a rule would change after those already there. */
  async preview(signal) {
    const { rules, draft } = this.wanted;
    this.tallies = null;
    if (!draft) return;
    const progress = this.progress("preview");
    let done = 0;
    const tallies = await this.crew.pass({
      view: { ...this.view, recipe: messages.recipe([...rules, draft]) },
      task: { name: "clean" },
      count: this.stretches.length,
      stretch: this.given((index) => this.base(index)),
      settle: () => progress(++done / this.stretches.length),
      signal,
    });
    this.tallies = mergeTallies(tallies).at(-1);
  }
}

/**
 * What is known about the file, from the first thing to learn to the last: the
 * methods that make it.
 */
const LAYERS = [
  "readFirst",
  "findDuplicates",
  "profileAll",
  "filter",
  "sort",
  "preview",
  "profileSelection",
];

/** Examples of each rule kept in the end. */
const EXAMPLES = 6;

/**
 * Adds up what each hand counted.
 * @param {{ changed: number, unreadable: number, examples: object[] }[][]} tallies
 */
export function mergeTallies(tallies) {
  return tallies[0].map((_, rule) => {
    const all = tallies.map((hand) => hand[rule]);
    const sum = (name) => all.reduce((total, tally) => total + tally[name], 0);
    const seen = new Set();
    const examples = all
      .flatMap((tally) => tally.examples)
      .sort((a, b) => a.record - b.record)
      .filter(({ before }) => !seen.has(before) && seen.add(before));
    const some = (changed) => examples.filter(({ after }) => (after !== null) === changed).slice(0, EXAMPLES);
    return { changed: sum("changed"), unreadable: sum("unreadable"), examples: some(true), refused: some(false) };
  });
}

/** State at the start of each stretch, as the surveys come in. */
class Entries {
  constructor(stretches) {
    this.states = stretches.map(() => Promise.withResolvers());
    this.known = [];
    this.set(0, BETWEEN);
  }

  set(index, state) {
    this.known[index] = state;
    this.states[index]?.resolve(state);
  }

  /** Composes a survey with the state before it, once it is known. */
  async surveyed(index, passage) {
    const exit = (entry) => (passage >> (2 * entry)) & 3;
    // Most of the time all the states have met, and the next stretch can start.
    if ([1, 2, 3].every((entry) => exit(entry) === exit(0))) this.set(index + 1, exit(0));
    const entry = await this.states[index].promise;
    this.set(index + 1, exit(entry));
    return entry;
  }

  at(index) {
    return this.known[index];
  }

  fail(error) {
    for (const { promise, reject } of this.states) {
      promise.catch(() => {});
      reject(error);
    }
  }
}

function add(arrays) {
  const sum = new Float64Array(arrays.find(Boolean).length);
  for (const array of arrays.filter(Boolean)) array.forEach((value, index) => (sum[index] += value));
  return sum;
}

/** Index of the last element that is not above a value, in a sorted array. */
function lastAtMost(sorted, value) {
  let low = 0;
  let high = sorted.length - 1;
  while (low < high) {
    const middle = (low + high + 1) >> 1;
    if (sorted[middle] <= value) low = middle;
    else high = middle - 1;
  }
  return low;
}

/** The same among the marks of a stretch, by record. */
function lastMark(marks, record) {
  let low = 0;
  let high = marks.length / 2 - 1;
  while (low < high) {
    const middle = (low + high + 1) >> 1;
    if (marks[middle * 2] <= record) low = middle;
    else high = middle - 1;
  }
  return low * 2;
}
