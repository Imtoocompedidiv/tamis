/**
 * The thread that holds the table and leads the crew. The page only sends it
 * what the user wants, and asks for the rows on screen.
 */

import { Crew } from "./crew.js";
import { writeTable } from "./exporting.js";
import { Hand } from "./hand.js";
import { barsOf } from "./messages.js";
import { serve, tell } from "./port.js";
import { Refusal, Table } from "./table.js";
import { openSinks } from "./sinks.js";

let compiled;
let crew;
/** @type {Table} */
let table;
/** Interrupts the export under way. */
let exporting;

serve({
  /** @param {{ module: string, threads: number }} means */
  async start({ module, threads }) {
    compiled = await WebAssembly.compileStreaming(fetch(module));
    crew = await Crew.hire(compiled, threads);
  },

  /** Size of the ledger closest to the one asked for. */
  async ledgerSize(size) {
    return (await Hand.start(compiled)).module.call.ledger_size(size);
  },

  /**
   * Opens a file. Another may be under way: its last pass stops first.
   * @returns What is known before the first pass, or why there will be none.
   */
  async open(source, chosen, options) {
    exporting?.abort();
    await table?.close();
    table = new Table({ crew, hand: await Hand.start(compiled), tell, ...options });
    try {
      await table.open(source, chosen);
    } catch (error) {
      if (error instanceof Refusal) return { refusal: error.reason };
      throw error;
    }
    const { dialect, names, width, size, plans, stretches } = table;
    return { dialect, names, width, size, bars: barsOf(plans), stretches: stretches.length };
  },

  want: (change) => table.want(change),
  window: (from, to) => table.window(from, to),
  placeOf: (record) => table.placeOf(record),

  /** The whole text of a cell, before and after the rules. */
  async cell(record, column) {
    const cells = (await table.cells([record], 1 << 20)).get(record);
    return cells[column];
  },

  async export(options, handle) {
    await table.want();
    exporting = new AbortController();
    const sinks = await openSinks(options, handle);
    try {
      const done = await table.exclusive(() =>
        writeTable(table, options, sinks.text, sinks.journal, exporting.signal),
      );
      return { ...done, ...(await sinks.close()) };
    } catch (error) {
      await sinks.discard();
      if (exporting.signal.aborted) return { cancelled: true };
      throw error;
    } finally {
      exporting = null;
    }
  },

  /** Bytes of the modules, and what the first pass learnt about quotes. */
  async figures() {
    const memories = await Promise.all([...crew.hands, table.hand].map((hand) => hand.memory()));
    return { memory: memories.reduce((sum, bytes) => sum + bytes, 0), surveys: table.surveys.slice() };
  },

  /** Place among the rows shown of the first one of a stretch. */
  placeOfStretch: (index) => table.placeOf(table.stretches[index].base),

  cancelExport: () => exporting?.abort(),
});
