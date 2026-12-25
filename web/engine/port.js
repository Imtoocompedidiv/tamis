/** Calls the methods of an object that lives in another thread. */

export class Caller {
  /**
   * @param {Worker} worker
   * @param {(event: object) => void} [onEvent] What it says without being asked.
   */
  constructor(worker, onEvent = () => {}) {
    this.worker = worker;
    this.waiting = new Map();
    this.last = 0;
    worker.onmessage = ({ data: { event, id, value, error } }) => {
      if (event) {
        onEvent(event);
        return;
      }
      const { resolve, reject } = this.waiting.get(id);
      this.waiting.delete(id);
      if (error) reject(error);
      else resolve(value);
    };
    worker.onerror = (event) => {
      event.preventDefault();
      this.fail(new Error(event.message || "A worker could not start"));
    };
  }

  call(method, args, transfer = []) {
    const id = ++this.last;
    this.worker.postMessage({ id, method, args }, transfer);
    return new Promise((resolve, reject) => this.waiting.set(id, { resolve, reject }));
  }

  fail(error) {
    for (const { reject } of this.waiting.values()) reject(error);
    this.waiting.clear();
  }
}

/** Answers calls in a worker. Buffers in the answers are given away. */
export function serve(methods) {
  self.onmessage = async ({ data: { id, method, args } }) => {
    try {
      const value = await methods[method](...args);
      self.postMessage({ id, value }, buffersOf(value));
    } catch (error) {
      self.postMessage({ id, error });
    }
  };
}

export const tell = (event) => self.postMessage({ event });

function buffersOf(value) {
  const parts = ArrayBuffer.isView(value) ? [value] : Object.values(value ?? {}).filter(ArrayBuffer.isView);
  return [...new Set(parts.map((part) => part.buffer))];
}
