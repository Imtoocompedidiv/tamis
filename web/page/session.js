/**
 * The file that is open, what the user wants from it, and what the engine has
 * said about it so far. The rest of the page draws this.
 */

import { startEngine, threads } from "../engine/client.js";
import { words } from "./words.js";

const NOTHING_WANTED = { rules: [], unique: [], conditions: [], sort: null, draft: null };
/** Layers that change which rows are at which place. */
const MOVING = ["findDuplicates", "filter", "sort"];

export class Session {
  threads = threads;
  /** Name, size and dialect of the file; null while another one opens. */
  file = null;
  /** Word for what went wrong, among `failures` or `refusals`. */
  problem = null;

  /** @param {() => void} onChange */
  constructor(onChange) {
    this.onChange = onChange;
    this.forget();
  }

  async start() {
    this.engine = await startEngine((event) => this.heard(event));
  }

  forget() {
    this.wanted = { ...NOTHING_WANTED };
    this.columns = [];
    this.selection = null;
    this.tallies = null;
    [this.rows, this.records, this.duplicates] = [0, 0, 0];
    this.mesh = new Uint8Array(0);
    this.busy = [];
    /** Counts of the first pass so far, see `Profile::progress` in the engine. */
    this.counts = null;
    /** The pass under way and how far it is. */
    this.step = null;
    /** Requests that the engine has not finished answering. */
    this.waiting = 0;
    /** Passes done, with their time. */
    this.done = [];
    /** Changes whenever the rows on screen must be asked again. */
    this.epoch = (this.epoch ?? 0) + 1;
  }

  /**
   * @param {import("../engine/source.js").Description} source
   * @param {{ name: string, fictional?: boolean, publisher?: { name: string, link: string } }} about
   * @param {object} [chosen] Dialect that the user knows better.
   */
  async open(source, about, chosen = {}) {
    this.file = null;
    this.problem = null;
    this.forget();
    const attempt = (this.attempt = Symbol(about.name));
    this.waiting++;
    this.onChange();
    try {
      const opened = await this.engine.open(source, chosen);
      if (this.attempt !== attempt) return;
      this.waiting--;
      if (opened.refusal) {
        this.problem = { refusal: opened.refusal, name: about.name };
      } else {
        this.file = { ...opened, ...about, source };
        this.want({});
      }
    } catch (error) {
      if (this.attempt === attempt) this.fail(error);
    }
    this.onChange();
  }

  /** Changes a part of what is wanted. The answers come as events. */
  want(change) {
    Object.assign(this.wanted, change);
    if (Object.keys(change).some((key) => key !== "draft")) this.epoch++;
    const { attempt } = this;
    const answered = (settle) => (error) => {
      if (this.attempt === attempt) settle(error);
    };
    this.waiting++;
    this.engine.want(change).then(
      answered(() => {
        this.waiting--;
        this.onChange();
      }),
      answered((error) => this.fail(error)),
    );
    this.onChange();
  }

  fail(error) {
    console.error(error);
    if (error?.reason) this.problem = { refusal: error.reason, name: this.file?.name };
    else this.problem = { failure: error?.name === "NotReadableError" || error?.name === "NotFoundError" ? "changed" : "unknown" };
    this.step = null;
    this.waiting = 0;
    this.onChange();
  }

  heard(event) {
    // What an earlier file still says comes before the answer of `open`.
    if (!this.file) return;
    const { type, rows, records, duplicates, mesh, busy } = event;
    Object.assign(this, { rows, records, duplicates, mesh, busy });
    if (type === "progress") {
      this.step = { name: event.step, share: event.share };
      this.counts = event.counts ?? this.counts;
    } else {
      const { name, ms, columns, selection, tallies } = event;
      Object.assign(this, { columns, selection, tallies, step: null });
      // The others take no time when they have nothing to do.
      if (name === "readFirst" || ms > 1) this.done.push({ name, ms });
      if (MOVING.includes(name)) this.epoch++;
    }
    this.onChange();
  }

  /** The first pass once it is over, with its time. */
  get firstPass() {
    return this.done.find(({ name }) => name === "readFirst");
  }

  /** Bytes per second of a pass, unless the file is too small to tell. */
  rateOf({ ms }) {
    return this.file.size > 1e6 && ms > 1 ? (this.file.size / ms) * 1000 : null;
  }

  /** @param {number} column */
  nameOf(column) {
    return this.file.names[column] || words().column(column + 1);
  }

  /** Adds a condition, or replaces the one of the same test on this column. */
  keep(condition) {
    const others = this.wanted.conditions.filter(
      ({ column, test }) => column !== condition.column || test !== condition.test,
    );
    this.want({ conditions: [...others, condition] });
  }

  sortBy(column) {
    const { sort } = this.wanted;
    const next = sort?.column !== column ? { column, down: false } : sort.down ? null : { column, down: true };
    this.want({ sort: next });
  }
}
