// Answers the questions of compare.py with the engine of the page: the same
// WebAssembly module and the same scripts, without threads. One question and one
// answer per line, in JSON.
import { readFile } from "node:fs/promises";
import { openAsBlob } from "node:fs";
import { createInterface } from "node:readline";

import { Crew } from "../../web/engine/crew.js";
import { writeTable } from "../../web/engine/exporting.js";
import { Hand } from "../../web/engine/hand.js";
import { Refusal, Table } from "../../web/engine/table.js";

const url = new URL("../../target/wasm32-unknown-unknown/release/tamis_wasm.wasm", import.meta.url);
const compiled = await WebAssembly.compile(await readFile(url));
const crews = new Map();

async function answer({ path, base64, chosen, stretch, budget, hands = 2, steps }) {
  if (!crews.has(hands)) crews.set(hands, await Crew.hire(compiled, 0, hands));
  const file = path ? await openAsBlob(path) : new Blob([Buffer.from(base64, "base64")]);
  const table = new Table({ crew: crews.get(hands), hand: await Hand.start(compiled), stretch, budget });
  try {
    await table.open({ file }, chosen);
  } catch (error) {
    if (error instanceof Refusal) return { refusal: error.reason };
    throw error;
  }
  const { dialect, names, width } = table;
  const answers = [];
  for (const { want, exported } of steps) answers.push(want ? await show(table, want) : await write(table, exported));
  return { dialect, names, width, steps: answers };
}

async function show(table, want) {
  await table.want(want);
  const rows = [];
  for (let from = 0; from < table.rows; from += 1000) rows.push(...(await table.window(from, from + 1000, 1 << 20)));
  return {
    rows: rows.map(({ record }) => record),
    cells: rows.map(({ cells }) => cells.map((cell) => cell.text ?? cell)),
    places: rows.map(({ record }) => table.placeOf(record)),
    columns: table.columns,
    selection: table.selection,
    duplicates: table.duplicates?.count ?? 0,
    tallies: table.tallies,
  };
}

async function write(table, options) {
  const sink = () => ({ parts: [], write(bytes) { this.parts.push(bytes.slice()); } });
  const [text, journal] = [sink(), sink()];
  const done = await writeTable(table, { names: table.names, ...options }, text, journal, new AbortController().signal);
  const base64 = ({ parts }) => Buffer.concat(parts).toString("base64");
  return { ...done, text: base64(text), journal: base64(journal) };
}

for await (const line of createInterface({ input: process.stdin })) {
  const answered = await answer(JSON.parse(line)).catch((error) => ({ error: error.stack }));
  process.stdout.write(JSON.stringify(answered) + "\n");
}
