/**
 * The WebAssembly module, with its memory hidden behind typed arrays.
 *
 * Views on the memory are made again at each use: they stop working whenever
 * the module asks for more of it.
 */

const encoder = new TextEncoder();
const decoder = new TextDecoder();

export class Module {
  /** @param {WebAssembly.Module} compiled */
  static async start(compiled) {
    const { exports } = await WebAssembly.instantiate(compiled, {});
    return new Module(exports);
  }

  constructor(exports) {
    this.call = exports;
  }

  get memory() {
    return this.call.memory.buffer;
  }

  /** Copies typed arrays one after the other in the input. Returns its length. */
  put(...arrays) {
    const length = arrays.reduce((sum, array) => sum + array.byteLength, 0);
    let place = this.call.input(length);
    for (const array of arrays) {
      new Uint8Array(this.memory, place, array.byteLength).set(bytesOf(array));
      place += array.byteLength;
    }
    return length;
  }

  putText(text) {
    return this.put(encoder.encode(text));
  }

  /** What the module shows, as a view that the next call may spoil. */
  peek() {
    return new Uint8Array(this.memory, this.call.pointer(), this.call.length());
  }

  /** The same as a copy, in elements of the given type. */
  take(Type = Uint8Array, parcel = new Parcel()) {
    return parcel.add(this.peek(), Type);
  }

  takeText() {
    return decoder.decode(this.peek());
  }

  configure({ delimiter, encoding, recipe }) {
    const accepted = this.call.configure(this.putText(recipe), delimiter.charCodeAt(0), encoding === "windows-1252" ? 1 : 0);
    if (!accepted) throw new Error(`The engine does not know the rules ${JSON.stringify(recipe)}`);
  }
}

/**
 * Results on their way to another thread. A worker that made new buffers for
 * each stretch would let tens of megabytes pile up before the browser takes
 * them back, so the same buffer comes and goes.
 */
export class Parcel {
  /** @param {ArrayBuffer} [buffer] One that came back. */
  constructor(buffer = new ArrayBuffer(0)) {
    this.buffer = buffer;
    this.used = 0;
  }

  /** Copies bytes in the parcel, and returns them as elements of a type. */
  add(bytes, Type) {
    const from = Math.ceil(this.used / 8) * 8;
    if (from + bytes.length > this.buffer.byteLength) {
      // What was added before stays in the buffer that is left behind.
      this.buffer = new ArrayBuffer(bytes.length + (bytes.length >> 3));
      this.used = 0;
      return this.add(bytes, Type);
    }
    new Uint8Array(this.buffer, from, bytes.length).set(bytes);
    this.used = from + bytes.length;
    return new Type(this.buffer, from, bytes.length / Type.BYTES_PER_ELEMENT);
  }
}

function bytesOf(array) {
  return array instanceof Uint8Array ? array : new Uint8Array(array.buffer, array.byteOffset, array.byteLength);
}
