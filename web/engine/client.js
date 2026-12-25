/** The engine seen from the page. Every method answers later. */

import { Caller } from "./port.js";

/**
 * Half of the cores: with more threads, reading the file is what limits, and
 * each thread costs memory.
 */
export const threads = Math.min(8, Math.max(2, Math.ceil((navigator.hardwareConcurrency || 4) / 2)));

/**
 * @param {(event: object) => void} onEvent
 * @param {{ threads?: number }} [options]
 */
export async function startEngine(onEvent, { threads: count = threads } = {}) {
  const worker = new Worker(new URL("./foreman.js", import.meta.url), { type: "module" });
  const caller = new Caller(worker, onEvent);
  const module = new URL("./tamis.wasm", import.meta.url).href;
  await caller.call("start", [{ module, threads: count }]);
  const method = (name) => (...args) => caller.call(name, args);
  return {
    ledgerSize: method("ledgerSize"),
    open: method("open"),
    want: method("want"),
    window: method("window"),
    placeOf: method("placeOf"),
    cell: method("cell"),
    export: method("export"),
    placeOfStretch: method("placeOfStretch"),
    figures: method("figures"),
    cancelExport: method("cancelExport"),
    dismiss: () => worker.terminate(),
  };
}
