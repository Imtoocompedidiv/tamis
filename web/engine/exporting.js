/**
 * Writes the table as the page shows it: rules applied, without the rows left
 * out, in the order chosen. The text goes to the disk as it is made.
 */

import { maskFor, setBit } from "./bits.js";
import { mergeTallies } from "./table.js";

/** Bytes of the file whose text is held at once when the rows are sorted. */
const SEGMENT = 48 << 20;
/** Bytes written at once then, or read from a record copied as it is. */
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
          if (!given) turns[index].promise.then(turns[index + 1].resolve, () => {});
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
    const { table } = this;
    const { order } = table;
    this.gathered = new Uint8Array(0);
    const tallies = [];
    let from = 0;
    do {
      let to = from;
      let size = 0;
      while (to < order.length && size < SEGMENT) size += table.sizeOf(order[to++]);
      tallies.push(...(await this.segment(order.subarray(from, to), from / order.length)));
      from = to;
    } while (from < order.length);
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

    /** Where the text of each row is among what is gathered. */
    const starts = new Float64Array(records.length);
    const ends = new Float64Array(records.length);
    const copies = new Map();
    let held = 0;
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
        this.gather(result.text, held);
        places.forEach((place, row) => {
          starts[place] = held + (result.ends[row - 1] ?? 0);
          ends[place] = held + result.ends[row];
        });
        held += result.text.length;
        for (const [row, ...range] of triples(result.copies)) copies.set(places[row], [index, range]);
        if (result.journal?.length) await this.journal.write(result.journal);
        this.progress(done + ((++settled / wanted.length) * records.length) / order.length);
      },
      signal: this.signal,
    });

    const block = new Uint8Array(PIECE);
    let filled = 0;
    const flush = async () => {
      await this.sink.write(block.subarray(0, filled));
      filled = 0;
    };
    for (let place = 0; place < records.length; place++) {
      if (copies.has(place)) {
        await flush();
        await this.copy(...copies.get(place));
      }
      const text = this.gathered.subarray(starts[place], ends[place]);
      if (filled + text.length > block.length) await flush();
      if (text.length > block.length) {
        await this.sink.write(text);
      } else {
        block.set(text, filled);
        filled += text.length;
      }
    }
    await flush();
    return tallies;
  }

  /** Keeps a text, in the same memory from one segment to the next. */
  gather(text, at) {
    const needed = at + text.length;
    if (needed > this.gathered.length) {
      const larger = new Uint8Array(needed + (needed >> 2));
      larger.set(this.gathered.subarray(0, at));
      this.gathered = larger;
    }
    this.gathered.set(text, at);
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
