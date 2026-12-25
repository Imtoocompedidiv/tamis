/**
 * Where bytes come from: a file, or the ledger that the engine writes itself.
 * A description of either can be sent to a worker.
 *
 * @typedef {{ file: Blob } | { ledger: number }} Description
 */

export const sizeOf = (description) => description.file?.size ?? description.ledger;

/** Bytes moved at once from the file to the memory of the module. */
const PIECE = 1 << 20;

/**
 * @param {Description} description
 * @param {import("./module.js").Module} module
 * @returns {(offset: number, length: number, place: () => number) => Promise<void> | void}
 *   Copies bytes in the memory of the module. `place` gives their address, and
 *   is asked again after each wait, since the memory may have moved.
 */
export function reader(description, module) {
  if (description.ledger !== undefined) {
    const size = description.ledger;
    return (offset, length, place) => module.call.ledger_write(size, offset, place(), length);
  }
  const { file } = description;
  // The same buffer serves for the whole file. Thousands of new ones would pile
  // up long before the browser takes them back.
  let buffer = new ArrayBuffer(PIECE);
  // It stays here, where something holds it. Chrome 158 takes a stream for
  // garbage when only the function that reads it does, and never answers.
  let stream;
  return async (offset, length, place) => {
    stream = openStream(file.slice(offset, offset + length));
    const address = place();
    for (let at = 0; at < length; ) {
      const { value, done } = await stream.read(new Uint8Array(buffer, 0, Math.min(PIECE, length - at)));
      if (done) throw new Error("The file is shorter than it was");
      new Uint8Array(module.memory, address + at, value.length).set(value);
      at += value.length;
      // It came back as another object, unless the stream made its own.
      if (buffer.byteLength === 0) buffer = value.buffer;
    }
    await stream.cancel();
  };
}

/** Some browsers cannot fill a buffer that they did not make. */
function openStream(blob) {
  try {
    return blob.stream().getReader({ mode: "byob" });
  } catch {
    return blob.stream().getReader();
  }
}
