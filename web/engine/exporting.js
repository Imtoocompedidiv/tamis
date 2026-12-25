/**
 * Writes the table as the page shows it: rules applied, without the rows left
 * out, in the order chosen. The text goes to the disk as it is made.
 */

import { maskFor, setBit } from "./bits.js";
import { mergeTallies } from "./table.js";

/** Bytes of new text held at once when the rows are sorted. */
const SEGMENT = 48 << 20;
/** Bytes read at once from a record that is copied as it is. */
const PIECE = 4 << 20;

const encoder = new TextEncoder();

/**
 * @typedef {object} Sink Where text goes.
 * @property {(bytes: Uint8Array) => Promise<void> | void} write
 *
 * @param {import("./table.js").Table} table
 * @param {object} options
 * @param {string} options.delimiter
 * @param {boolean} [options.windowsLineEnds]
 * @param {boolean} [options.mark] Starts the file with a byte order mark, for
 *   spreadsheets that would not read accents without it.
 * @param {string[]} options.names Of the columns, for the journal.
 * @param {Sink} sink
 * @param {Sink | null} journal
 * @param {AbortSignal} signal
 * @returns What each rule did, and the number of records copied as they were.
 */
export async function writeTable(table, options, sink, journal, signal) {
  const writer = new Writer(table, options, sink, journal, signal);
  if (options.mark) await sink.write(encoder.encode("\ufeff"));
  if (table.dialect.header) await writer.header();
  const tallies = table.order ? await writer.sorted() : await writer.inFileOrder();
  return { rules: mergeTallies(tallies), copied: writer.copied };
}

class Writer {
  constructor(table, options, sink, journal, signal) {
    Object.assign(this, { table, sink, journal, signal });
    this.lineEnd = encoder.encode(options.windowsLineEnds ? "\r\n" : "\n");
    this.task = {
      name: "clean",
      to: options.delimiter,
      windowsLineEnds: options.windowsLineEnds,
      journal: journal ? options.names.join("\u001f") : "",
      firstRow: table.dialect.header ? 0 : 1,
    };
    /** Records too long to go through the rules. */
    this.copied = 0;
    this.progress = table.progress("export");
  }

  /** The names of the columns are not subject to the rules. */
  async header() {
    const { hand, start, stretches, view } = this.table;
    const { text } = await this.table.alone(() => {
      hand.prepare({ ...view, recipe: "" }, { ...this.task, journal: "" });
      return hand.stretch({ from: start, to: stretches[0].to, entry: 0, only: Uint8Array.of(1) });
    });
    await this.sink.write(text);
    await this.journal?.write(encoder.encode("row,column,before,after\n"));
  }

  /** Each hand waits for its turn to write, so few stretches are held. */
  async inFileOrder() {
    const { table } = this;
    const { crew, stretches } = table;
    const turns = stretches.map(() => Promise.withResolvers());
    turns.push(Promise.withResolvers());
    turns[0].resolve();
    const masks = table.given((index) => table.mask(index));
    try {
      return await crew.pass({
        view: table.view,
        task: this.task,
        count: stretches.length,
        stretch: (index) => {
          const given = masks(index);
          if (!given) turns[index].promise.then(turns[index + 1].resolve);
          return given;
        },
        settle: async (index, { text, ends, copies, journal }) => {
          await turns[index].promise;
          let from = 0;
          for (const [place, ...range] of triples(copies)) {
            const to = place > 0 ? ends[place - 1] : 0;
            await this.sink.write(text.subarray(from, to));
            await this.copy(index, range);
            from = to;
          }
          await this.sink.write(text.subarray(from));
          if (journal?.length) await this.journal.write(journal);
          this.progress((index + 1) / stretches.length);
          turns[index + 1].resolve();
        },
        signal: this.signal,
      });
    } finally {
      // Whoever still waits must not wait for ever.
      for (const { promise, reject } of turns) {
        promise.catch(() => {});
        reject(new Error("The export was interrupted"));
      }
    }
  }

  /**
   * Sorted rows come from all over the file. Each pass gathers the text of as
   * many of the next ones as can be held.
   */
  async sorted() {
    const { order, size, records } = this.table;
    const count = Math.max(1, Math.floor((SEGMENT * records) / size));
    const tallies = [];
    for (let from = 0; from < order.length; from += count) {
      tallies.push(...(await this.segment(order.subarray(from, from + count), from / order.length)));
    }
    return tallies;
  }

  async segment(records, done) {
    const { table } = this;
    const { crew, stretches, order } = table;
    // Places in the segment, by stretch and in the order of the file there.
    const byRecord = Float64Array.from(records, (record, place) => record * records.length + place).sort();
    const wanted = [];
    for (const both of byRecord) {
      const record = Math.floor(both / records.length);
      const index = table.stretchOf(record);
      if (wanted.at(-1)?.index !== index) {
        wanted.push({ index, only: maskFor(stretches[index].records), places: [] });
      }
      setBit(wanted.at(-1).only, record - stretches[index].base);
      wanted.at(-1).places.push(both % records.length);
    }

    /** Text of each row: a result, and where it is in its text. */
    const lengths = new Uint32Array(records.length);
    const results = [];
    const copies = new Map();
    let settled = 0;
    const tallies = await crew.pass({
      view: table.view,
      task: this.task,
      count: wanted.length,
      stretch: (at) => {
        const { index, only } = wanted[at];
        const { from, to, entry, base } = stretches[index];
        return { from, to, entry, base, only };
      },
      settle: async (at, result) => {
        const { index, places } = wanted[at];
        results[at] = result;
        places.forEach((place, row) => (lengths[place] = result.ends[row] - (result.ends[row - 1] ?? 0)));
        for (const [row, ...range] of triples(result.copies)) copies.set(places[row], [index, range]);
        if (result.journal?.length) await this.journal.write(result.journal);
        this.progress(done + ((++settled / wanted.length) * records.length) / order.length);
      },
      signal: this.signal,
    });

    const starts = new Float64Array(records.length + 1);
    lengths.forEach((length, place) => (starts[place + 1] = starts[place] + length));
    const out = new Uint8Array(starts.at(-1));
    results.forEach(({ text, ends }, at) => {
      wanted[at].places.forEach((place, row) => out.set(text.subarray(ends[row - 1] ?? 0, ends[row]), starts[place]));
      results[at] = null;
    });
    let from = 0;
    for (const [place, [index, range]] of [...copies].sort((a, b) => a[0] - b[0])) {
      await this.sink.write(out.subarray(from, starts[place]));
      await this.copy(index, range);
      from = starts[place];
    }
    await this.sink.write(out.subarray(from));
    return tallies;
  }

  /** Copies a record that starts in a stretch, and may end in another one. */
  async copy(index, [from, to]) {
    const { hand, size, stretches } = this.table;
    const { from: start, to: limit } = stretches[index];
    let end = start + to;
    if (end === limit) {
      const next = stretches.findIndex((stretch, at) => at > index && stretch.records > 0);
      end = next < 0 ? size : stretches[next].from + stretches[next].marks[1];
    }
    this.copied++;
    for (let at = start + from; at < end; at += PIECE) {
      const length = Math.min(PIECE, end - at);
      const bytes = await this.table.alone(async () => {
        let address;
        await hand.read(at, length, () => (address = hand.module.call.input(length)));
        return new Uint8Array(hand.module.memory, address, length).slice();
      });
      await this.sink.write(bytes);
    }
    if (end === size) await this.sink.write(this.lineEnd);
  }
}

function* triples(numbers) {
  for (let at = 0; at < numbers.length; at += 3) yield numbers.subarray(at, at + 3);
}
