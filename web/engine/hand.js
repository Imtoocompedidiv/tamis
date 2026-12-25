/**
 * One pair of hands: a module and the stretches of the file it is given. The
 * same code runs in a worker, in the foreman, and in the tests without either.
 *
 * @typedef {object} View What the cells are, once decoded and cleaned.
 * @property {string} delimiter
 * @property {"utf-8" | "windows-1252"} encoding
 * @property {string} recipe Rules, as the engine reads them.
 *
 * @typedef {object} Stretch
 * @property {number} from
 * @property {number} to
 * @property {number} [entry] State at the first byte. Without it, the hand
 *   follows the quotes first, and asks.
 * @property {number} [base] Number of the first record.
 * @property {Uint8Array} [hidden] Records to leave out, one bit each.
 * @property {Uint8Array} [only] Or the only ones to take.
 * @property {BigUint64Array} [floor] For keys, see `Range` in the engine.
 * @property {BigUint64Array} [ceiling]
 */

import { Module, Parcel } from "./module.js";
import { reader, sizeOf } from "./source.js";

/** Bytes asked for past the end of a stretch, to complete its last record. */
const FIRST_TAIL = 16 << 10;
const LONGEST_TAIL = 4 << 20;

const NOTHING = new Uint8Array(0);

export class Hand {
  /** @param {WebAssembly.Module} compiled */
  static async start(compiled) {
    return new Hand(await Module.start(compiled));
  }

  constructor(module) {
    this.module = module;
  }

  open(description) {
    this.size = sizeOf(description);
    this.read = reader(description, this.module);
  }

  /** Chooses what to do with the next stretches. */
  prepare(view, task) {
    this.module.configure(view);
    this.task = TASKS[task.name];
    this.task.prepare(this.module, task);
    this.options = task;
  }

  /**
   * @param {Stretch} stretch
   * @param {(passage: number, certain: number) => Promise<number>} [ask]
   *   Receives where the stretch leads from each state, and after how many bytes
   *   they all led to the same one, -1 if they never did. Answers the state at
   *   its start.
   * @returns What the task found. Its arrays are only good until the next
   *   stretch, which writes over them.
   */
  async stretch(stretch, ask) {
    const { module, size } = this;
    const { call } = module;
    const { from, to, base = 0, hidden, only } = stretch;
    let length = to - from;
    let at = to;
    await this.read(from, length, () => call.first_room(length));
    let { entry } = stretch;
    if (entry === undefined) {
      const survey = call.survey(length);
      entry = await ask(survey % 256, Math.floor(survey / 256) - 1);
    }

    if (stretch.floor || stretch.ceiling) {
      const { floor = NOTHING, ceiling = NOTHING } = stretch;
      module.put(floor, ceiling);
      call.restrict(floor.length, ceiling.length);
    }
    const mask = only ?? hidden ?? NOTHING;
    call.begin(entry, length, base, module.put(mask), only ? 1 : 0);
    let tail = FIRST_TAIL;
    while (call.advance(length, at === size ? 1 : 0)) {
      length = Math.min(tail, size - at);
      await this.read(at, length, () => call.room(length));
      at += length;
      tail = Math.min(tail * 2, LONGEST_TAIL);
    }
    const parcel = new Parcel(this.spare);
    const result = this.task.result(module, this.options, parcel);
    this.spare = parcel.buffer;
    return result;
  }

  /** What was gathered over all the stretches since `prepare`. */
  finish() {
    return this.task.gathered?.(this.module);
  }

  /** Bytes of the module, which never gives any back. */
  memory() {
    return this.module.memory.byteLength;
  }

  /**
   * Puts keys in order, see `sort` in the module. The sorted records take the
   * place of those given.
   */
  sort({ words, before, keys, records }) {
    const { module } = this;
    module.put(before ?? NOTHING, keys, records);
    module.call.sort(words, records.length, before ? 1 : 0);
    const shown = module.peek();
    new Uint8Array(records.buffer, records.byteOffset, records.byteLength).set(shown.subarray(0, records.byteLength));
    return { keys, records, ties: shown.slice(records.byteLength) };
  }
}

const TASKS = {
  profile: {
    prepare(module, { plans }) {
      module.call.task_profile(module.put(plans));
    },
    result(module, _, parcel) {
      module.call.show_marks();
      const marks = module.take(Uint32Array, parcel);
      module.call.show_progress();
      return { records: module.call.records(), marks, progress: module.take(Float64Array, parcel) };
    },
    gathered(module) {
      module.call.show_profile();
      return module.take();
    },
  },

  filter: {
    prepare(module, { conditions }) {
      if (!module.call.task_filter(module.putText(conditions))) throw new Error("The engine does not know this filter");
    },
    result(module, _, parcel) {
      const count = module.call.show_found();
      return { count, found: module.take(Uint8Array, parcel) };
    },
  },

  keys: {
    prepare(module, { keyer, depth = 0, sorted = true }) {
      const words = module.call.task_keys(module.putText(keyer), depth, sorted ? 1 : 0);
      if (!words) throw new Error("The engine does not know this order");
    },
    result(module, _, parcel) {
      module.call.show_keys();
      const keys = module.take(BigUint64Array, parcel);
      module.call.show_key_records();
      return { keys, records: module.take(Uint32Array, parcel) };
    },
  },

  show: {
    prepare(module, { records, longest }) {
      module.put(records);
      module.call.task_show(records.length, longest);
    },
    result(module) {
      module.call.show_records();
      return JSON.parse(`[${module.takeText()}]`);
    },
  },

  clean: {
    prepare(module, { to = "\0", windowsLineEnds = false, journal = "", firstRow = 0 }) {
      module.call.task_clean(module.putText(journal), to.charCodeAt(0), windowsLineEnds ? 1 : 0, firstRow);
    },
    result(module, { to, journal }, parcel) {
      const { call } = module;
      const take = (show, Type) => {
        show();
        return module.take(Type, parcel);
      };
      return {
        ...(to && {
          text: take(call.show_cleaned, Uint8Array),
          ends: take(call.show_ends, Uint32Array),
          copies: take(call.show_copies, Float64Array),
        }),
        ...(journal && { journal: take(call.show_journal, Uint8Array) }),
      };
    },
    gathered(module) {
      module.call.show_tallies();
      return JSON.parse(module.takeText());
    },
  },
};
