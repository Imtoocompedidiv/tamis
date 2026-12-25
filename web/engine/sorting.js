/**
 * Sorts the records of a file by keys that do not fit in memory.
 *
 * Every pass over the file collects the smallest keys not settled yet, as many
 * as the budget allows. Each stretch gives a sorted run. The runs are divided
 * at the same keys into buckets, which the hands merge. What remains is a list
 * of record numbers, four bytes each.
 *
 * A key is followed by the number of its record, so that no two are equal:
 * a column with three different values is cut like any other.
 */

import { clearBit, forEachBit, hasBit, maskFor, setBit, sliceBits } from "./bits.js";

/** Bytes of keys held at once. */
const BUDGET = 96 << 20;
/** Records merged at once by a hand. */
const BUCKET = 1 << 16;
/** Share of the budget that a pass aims at, when only a sample is known. */
const AIM = 0.8;
/** Runs are sampled this many times to find where to cut them. */
const SAMPLES = 24;
/** Stretches from which an excerpt is taken before the first pass. */
const EXCERPTS = 256;

/** Widest keys of texts, and those that settle ties: see `deeper` in the engine. */
const WIDEST = 4;
/** Tied records whose deeper keys are read in the same pass. */
const TIED = 1 << 21;
/** Bytes for a few of the widest keys, however small the budget or the table. */
const LEAST = 4 * (WIDEST * 8 + 8);

/**
 * Keys of a stretch that are in range, in order, and their records.
 * @typedef {{ keys: BigUint64Array, records: Uint32Array }} Run
 *
 * @typedef {object} Order
 * @property {import("./crew.js").Crew} crew
 * @property {import("./hand.js").View} view
 * @property {string} keyer Description of the keys.
 * @property {number} words Words per key.
 * @property {number} [depth] For texts: how many keys further to look.
 * @property {import("./table.js").Portion[]} stretches
 * @property {(index: number) => import("./table.js").Mask | null} mask Records
 *   to sort in a stretch, or null if there are none.
 * @property {number} total Number of records to sort.
 * @property {number} [budget] Bytes.
 * @property {(share: number) => void} [progress]
 * @property {AbortSignal} [signal]
 */

/**
 * Sorts by keys that say everything about the cells: numbers, dates, ranks.
 *
 * @param {Order} order
 * @returns {Promise<Uint32Array>} Numbers of the records.
 */
export function sortValues(order) {
  return withSorter(order, async (sorter) => {
    const records = new Uint32Array(order.total);
    await sorter.run((from, part) => records.set(part, from));
    return records;
  });
}

/**
 * Sorts texts entirely, however long they are.
 *
 * @param {Order} order Its keys are left to choose: `texts` describes them for
 *   a number of words, and `ascending` too, whatever the direction.
 * @returns {Promise<Uint32Array>} Numbers of the records.
 */
export async function sortTexts({ texts, ascending, ...order }) {
  const words = await widthOf({ ...order, keyer: ascending(WIDEST), words: WIDEST });
  return withSorter({ ...order, keyer: texts(words), words }, async (sorter) => {
    const records = new Uint32Array(order.total);
    const ties = maskFor(order.total);
    await sorter.run(keepIn(records, ties));
    for (let depth = 1; await sorter.settleTies(depth, records, ties); depth++);
    return records;
  });
}

/**
 * Finds the records whose key repeats another one. Of each group, the first in
 * the file is not among them, since ties keep the order of the file.
 *
 * @param {Order} order
 * @param {(record: number) => void} each
 */
export function findRepeated(order, each) {
  return withSorter(order, (sorter) => sorter.run((_, records, ties) => forEachBit(ties, (index) => each(records[index]))));
}

/** Gives the keys back as soon as the work is done. */
async function withSorter(order, work) {
  const sorter = new Sorter(order);
  try {
    return await work(sorter);
  } finally {
    // Otherwise they wait for the garbage collector, next to those of the
    // pass that follows. Older browsers do without.
    sorter.arena.transfer?.(0);
  }
}

/** Writes the parts of an order in their place, with their ties. */
const keepIn =
  (records, ties, start = 0) =>
  (from, part, tied) => {
    records.set(part, start + from);
    forEachBit(tied, (index) => setBit(ties, start + from + index));
  };

class Sorter {
  /**
   * @param {Order} order
   * @param {ArrayBuffer} [arena] Where the runs go: the largest part of the
   *   memory used, allocated once.
   */
  constructor(order, arena) {
    Object.assign(this, order);
    const size = this.words * 8 + 4;
    const { budget = BUDGET } = order;
    arena ??= new ArrayBuffer(Math.max(LEAST, Math.ceil(Math.min(budget, this.total * size) / 8) * 8));
    this.arena = arena;
    this.capacity = Math.floor(arena.byteLength / size);
    this.keys = new BigUint64Array(arena, 0, this.capacity * this.words);
    this.records = new Uint32Array(arena, this.keys.byteLength, this.capacity);
    /** Arrays of merged buckets, to be used again. */
    this.spares = [];
  }

  /**
   * @param {(from: number, records: Uint32Array, ties: Uint8Array) => void} settled
   *   Receives the records in order, in parts that start at the place `from`,
   *   with one bit per record whose key is the same as that of the one before.
   */
  async run(settled) {
    const { total, capacity } = this;
    const planned = total > capacity ? await this.plan(Math.ceil(total / (capacity * AIM))) : [];
    let floor;
    let place = 0;
    for (let pass = 0; ; pass++) {
      const passes = Math.max(planned.length, pass) + 1;
      const next = planned.findIndex((ceiling) => !floor || compare(ceiling, floor) > 0);
      const progress = (share) => this.progress?.((pass + share) / passes);
      const { runs, held, ceiling } = await this.collect(floor, planned[next], progress);
      await this.merge(runs, held, floor, (from, records, ties) => settled(place + from, records, ties));
      if (!ceiling) return;
      place += held;
      floor = ceiling;
    }
  }

  /** Keys that divide the records into passes, from a few excerpts. */
  async plan(passes) {
    const runs = await excerpts(this);
    return quantiles(runs, this.words, passes);
  }

  /**
   * Collects the keys above `floor` and up to `ceiling`. If there are more than
   * expected, the ceiling comes down and those above it wait for another pass.
   */
  async collect(floor, ceiling, progress) {
    const { crew, view, keyer, depth, words, stretches, mask, signal, capacity } = this;
    /** Runs already in the arena. @type {Run[]} */
    let runs = [];
    let held = 0;
    let done = 0;
    const add = (run) => {
      const count = run.records.length;
      const keys = this.keys.subarray(held * words, (held + count) * words);
      const records = this.records.subarray(held, held + count);
      keys.set(run.keys);
      records.set(run.records);
      runs.push({ keys, records });
      held += count;
    };
    await crew.pass({
      view,
      task: { name: "keys", keyer, depth },
      count: stretches.length,
      stretch(index) {
        const taken = mask(index);
        const { from, to, entry, base } = stretches[index];
        return taken && { from, to, entry, base, ...taken, floor, ceiling };
      },
      settle(_, run) {
        progress(++done / stretches.length);
        // The ceiling may have come down since the stretch was given.
        let part = ceiling ? below(run, words, ceiling) : run;
        while (held + part.records.length > capacity) {
          const all = [...runs, part];
          [ceiling] = quantiles(all, words, (held + part.records.length) / (capacity * AIM));
          part = below(part, words, ceiling);
          const kept = runs.map((own) => below(own, words, ceiling));
          [runs, held] = [[], 0];
          kept.forEach(add);
        }
        if (part.records.length > 0) add(part);
      },
      signal,
    });
    return { runs, held, ceiling };
  }

  /** Divides the runs into buckets and has them merged. */
  async merge(runs, held, before, settled) {
    const { crew, words, signal } = this;
    if (held === 0) return;
    const splitters = quantiles(runs, words, Math.ceil(held / BUCKET));
    const cuts = runs.map((run) => [
      0,
      ...splitters.map((splitter) => placeOf(run, words, splitter)),
      run.records.length,
    ]);
    const starts = [0];
    for (let bucket = 0; bucket <= splitters.length; bucket++) {
      starts.push(cuts.reduce((sum, cut) => sum + cut[bucket + 1] - cut[bucket], starts[bucket]));
    }
    await crew.share(
      splitters.length + 1,
      async (hand, bucket) => {
        const { keys, records } = this.spare(starts[bucket + 1] - starts[bucket], words);
        let at = 0;
        runs.forEach((run, index) => {
          const [from, to] = [cuts[index][bucket], cuts[index][bucket + 1]];
          keys.set(run.keys.subarray(from * words, to * words), at * words);
          records.set(run.records.subarray(from, to), at);
          at += to - from;
        });
        // The key at the end of the bucket before is its splitter.
        const last = bucket > 0 ? splitters[bucket - 1] : before;
        const sorted = await hand.sort({ words, before: last?.slice(0, words), keys, records });
        settled(starts[bucket], sorted.records, sorted.ties);
        this.spares.push(sorted.keys.buffer);
      },
      signal,
    );
  }

  /** Arrays for the keys and the numbers of `count` records. */
  spare(count, words) {
    const size = count * (words * 8 + 4);
    const last = this.spares.pop();
    const buffer = last?.byteLength >= size ? last : new ArrayBuffer(Math.ceil((size * 1.2) / 8) * 8);
    return {
      keys: new BigUint64Array(buffer, 0, count * words),
      records: new Uint32Array(buffer, count * words * 8, count),
    };
  }

  /**
   * Compares what follows the keys that are the same. A group of records in tie
   * keeps its place in the order, and is sorted inside it.
   *
   * @returns {Promise<boolean>} Whether there was anything to settle.
   */
  async settleTies(depth, records, ties) {
    const most = Math.min(TIED, Math.floor(this.arena.byteLength / (WIDEST * 8)));
    let batch = [];
    let tied = 0;
    let any = false;
    for (const group of groupsOf(ties)) {
      any = true;
      const size = group.end - group.start;
      if (size > Math.min(BUCKET, most)) {
        await this.settleGroup(depth, records, ties, group);
        continue;
      }
      if (tied + size > most) {
        await this.settleBatch(depth, records, ties, batch, tied);
        [batch, tied] = [[], 0];
      }
      batch.push(group);
      tied += size;
    }
    if (tied > 0) await this.settleBatch(depth, records, ties, batch, tied);
    return any;
  }

  /** Sorts a large group as if it were the whole file. */
  async settleGroup(depth, records, ties, { start, end }) {
    const members = Float64Array.from(records.subarray(start, end)).sort();
    const only = masksOf(this.stretches, members, (record) => record);
    const { crew, view, keyer, stretches, progress, signal } = this;
    const mask = (index) => (only.has(index) ? { only: only.get(index).mask } : null);
    const order = { crew, view, keyer, depth, words: WIDEST, stretches, mask, total: end - start, progress, signal };
    for (let index = start; index < end; index++) clearBit(ties, index);
    await new Sorter(order, this.arena).run(keepIn(records, ties, start));
  }

  /** Reads the deeper keys of many small groups in one pass, then sorts them. */
  async settleBatch(depth, records, ties, groups, tied) {
    const { crew, view, keyer, stretches, signal } = this;
    // The record and its place among the members, in one number that sorts.
    // Both fit in 53 bits, since a table has less than two billion records.
    const members = new Float64Array(tied);
    let place = 0;
    for (const { start, end } of groups) {
      for (let index = start; index < end; index++) members[place] = records[index] * TIED + place++;
    }
    members.sort();
    const only = masksOf(stretches, members, (member) => Math.floor(member / TIED));
    const wanted = [...only.keys()];
    // The runs are no longer needed, so their place is free.
    const keys = new BigUint64Array(this.arena, 0, tied * WIDEST);
    let done = 0;
    await crew.pass({
      view,
      task: { name: "keys", keyer, depth, sorted: false },
      count: wanted.length,
      stretch(index) {
        const { from, to, entry, base } = stretches[wanted[index]];
        return { from, to, entry, base, only: only.get(wanted[index]).mask };
      },
      settle: (index, run) => {
        const { first } = only.get(wanted[index]);
        for (let at = 0; at < run.records.length; at++) {
          const place = (members[first + at] % TIED) * WIDEST;
          for (let word = 0; word < WIDEST; word++) keys[place + word] = run.keys[at * WIDEST + word];
        }
        this.progress?.(++done / wanted.length);
      },
      signal,
    });

    const jobs = [];
    let first = 0;
    for (const { start, end } of groups) {
      const size = end - start;
      if (!jobs.length || jobs.at(-1).size + size > BUCKET) jobs.push({ groups: [], size: 0, first });
      jobs.at(-1).groups.push({ start, end });
      jobs.at(-1).size += size;
      first += size;
    }
    const words = WIDEST + 1;
    await crew.share(
      jobs.length,
      async (hand, index) => {
        const { groups, size, first } = jobs[index];
        const own = this.spare(size, words);
        let at = 0;
        groups.forEach(({ start, end }, number) => {
          const group = BigInt(number);
          for (let index = start; index < end; index++, at++) {
            own.keys[at * words] = group;
            for (let word = 0; word < WIDEST; word++) {
              own.keys[at * words + 1 + word] = keys[(first + at) * WIDEST + word];
            }
            own.records[at] = records[index];
          }
        });
        const sorted = await hand.sort({ words, ...own });
        at = 0;
        for (const { start, end } of groups) {
          for (let index = start; index < end; index++, at++) {
            records[index] = sorted.records[at];
            if (!hasBit(sorted.ties, at)) clearBit(ties, index);
          }
        }
        this.spares.push(sorted.keys.buffer);
      },
      signal,
    );
  }
}

/** Keys of a few places of the file, in runs. */
async function excerpts({ crew, view, keyer, depth, stretches, mask, signal }) {
  /** @type {Run[]} */
  const runs = [];
  const count = Math.min(stretches.length, EXCERPTS);
  await crew.pass({
    view,
    task: { name: "keys", keyer, depth },
    count,
    stretch(index) {
      const at = Math.floor(((index + 0.5) * stretches.length) / count);
      const taken = mask(at);
      return taken && excerpt(stretches[at], taken);
    },
    settle: (_, { keys, records }) => runs.push({ keys: keys.slice(), records: records.slice() }),
    signal,
  });
  return runs;
}

/** What a stretch holds between two marks, in its middle. */
function excerpt({ from, to, entry, base, marks }, { hidden, only }) {
  if (marks.length < 4) return { from, to, entry, base, hidden, only };
  const middle = Math.min((marks.length >> 2) * 2, marks.length - 4);
  const [first, start, next, end] = marks.subarray(middle, middle + 4);
  const part = (bits) => bits && sliceBits(bits, first, next - first);
  return { from: from + start, to: from + end, entry: 0, base: base + first, hidden: part(hidden), only: part(only) };
}

/**
 * Words that a key of text should have. Short keys leave ties, whose records
 * must be read again; long ones take room, hence more passes. A sample tells
 * how many keys would be the same as another one while the text goes on.
 */
async function widthOf(order) {
  const { total, budget = BUDGET } = order;
  const runs = await excerpts(order);
  const sampled = runs.reduce((sum, run) => sum + run.records.length, 0);
  let best;
  for (let words = 1; words <= WIDEST; words++) {
    const seen = new Map();
    let goingOn = 0;
    for (const { keys } of runs) {
      for (let at = 0; at < keys.length; at += WIDEST) {
        const key = beginning(keys.subarray(at, at + WIDEST), words);
        if (key === null) continue;
        goingOn++;
        seen.set(key, (seen.get(key) ?? 0) + 1);
      }
    }
    let alike = 0;
    for (const count of seen.values()) if (count > 1) alike += count;
    // Chance meetings are as many times more frequent as there are records.
    const tied = Math.min(goingOn, (alike * total) / Math.max(1, sampled)) / Math.max(1, sampled);
    const passes = Math.ceil((total * (words * 8 + 4)) / (budget * AIM)) + Math.ceil((tied * total) / TIED);
    if (!best || passes < best.passes) best = { words, passes };
  }
  return best.words;
}

/** Start of a widest key, as a shorter one holds it, if the text goes on. */
function beginning(key, words) {
  // The last byte is the length of the text and one more, or 255 if it goes on.
  // As many bytes as the shorter key has, except its own last one, are enough.
  if (Number(key[WIDEST - 1] & 0xffn) <= words * 8 || key.every((word) => word === 0xffff_ffff_ffff_ffffn)) return null;
  return `${key.subarray(0, words - 1).join()},${key[words - 1] >> 8n}`;
}

/**
 * Keys that divide the runs in `parts` of about the same size. Each run is
 * sampled at regular places, so a part is off by one sample per run at most.
 */
function quantiles(runs, words, parts) {
  const samples = [];
  let held = 0;
  for (const run of runs) {
    const count = run.records.length;
    held += count;
    const step = Math.max(1, count / SAMPLES);
    for (let place = step; place < count + 1; place += step) {
      const index = Math.min(count, Math.round(place)) - 1;
      const key = new BigUint64Array(words + 1);
      key.set(run.keys.subarray(index * words, (index + 1) * words));
      key[words] = BigInt(run.records[index]);
      samples.push({ key, weight: step });
    }
  }
  samples.sort((a, b) => compare(a.key, b.key));
  const keys = [];
  let before = 0;
  for (const { key, weight } of samples) {
    before += weight;
    if (keys.length + 1 < parts && before >= ((keys.length + 1) * held) / parts) keys.push(key);
  }
  return keys;
}

function compare(a, b) {
  for (let word = 0; word < a.length; word++) {
    if (a[word] !== b[word]) return a[word] < b[word] ? -1 : 1;
  }
  return 0;
}

/** Beginning of a run, up to a key. */
function below(run, words, ceiling) {
  const count = placeOf(run, words, ceiling);
  return { keys: run.keys.subarray(0, count * words), records: run.records.subarray(0, count) };
}

/** Number of keys of a run up to a given one, included. */
function placeOf(run, words, key) {
  let low = 0;
  let high = run.records.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (isAbove(run, words, middle, key)) high = middle;
    else low = middle + 1;
  }
  return low;
}

function isAbove({ keys, records }, words, index, key) {
  for (let word = 0; word < words; word++) {
    const own = keys[index * words + word];
    if (own !== key[word]) return own > key[word];
  }
  return records[index] > Number(key[words]);
}

/** Runs of records that have the same key. */
function* groupsOf(ties) {
  for (let index = 1; index < ties.length * 8; index++) {
    if (ties[index >> 3] === 0) {
      index |= 7;
    } else if (hasBit(ties, index)) {
      const start = index - 1;
      while (hasBit(ties, index)) index++;
      yield { start, end: index };
    }
  }
}

/**
 * Masks of a sorted list of records, for each stretch that has some, with the
 * index of the first one in the list.
 */
function masksOf(stretches, list, recordOf) {
  const masks = new Map();
  let stretch = 0;
  for (let index = 0; index < list.length; index++) {
    const record = recordOf(list[index]);
    while (record >= stretches[stretch].base + stretches[stretch].records) stretch++;
    if (!masks.has(stretch)) masks.set(stretch, { mask: maskFor(stretches[stretch].records), first: index });
    setBit(masks.get(stretch).mask, record - stretches[stretch].base);
  }
  return masks;
}
