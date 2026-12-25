/**
 * Several hands that share the stretches of a file. Stretches are given out in
 * order, one at a time, to whoever is free.
 */

import { Hand } from "./hand.js";
import { Caller } from "./port.js";

/** A hand in another thread, with the same methods. */
class RemoteHand {
  constructor(compiled) {
    const worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
    this.caller = new Caller(worker, ({ passage, certain }) => this.asked(passage, certain));
    this.ready = this.caller.call("start", [compiled]);
  }

  async asked(passage, certain) {
    try {
      await this.caller.call("answer", [await this.ask(passage, certain)]);
    } catch (error) {
      // The stretch before failed, and this one will never start.
      this.caller.fail(error);
    }
  }

  open(description) {
    return this.caller.call("open", [description]);
  }

  prepare(view, task) {
    return this.caller.call("prepare", [view, task]);
  }

  /** The arrays of the last result go back to be used again. */
  async stretch(stretch, ask) {
    this.ask = ask;
    const { spare } = this;
    this.spare = undefined;
    const result = await this.caller.call("stretch", [stretch, spare], spare ? [spare] : []);
    this.spare = Object.values(result).findLast(ArrayBuffer.isView)?.buffer;
    return result;
  }

  finish() {
    return this.caller.call("finish", []);
  }

  /** The keys and the records are given away. */
  sort(input) {
    return this.caller.call("sort", [input], [...new Set([input.keys.buffer, input.records.buffer])]);
  }

  memory() {
    return this.caller.call("memory", []);
  }

  dismiss() {
    this.caller.worker.terminate();
  }
}

export class Crew {
  /**
   * @param {WebAssembly.Module} compiled
   * @param {number} threads None: the work is done by hands of this thread.
   */
  static async hire(compiled, threads, hands = 1) {
    if (threads === 0) return new Crew(await Promise.all(Array.from({ length: hands }, () => Hand.start(compiled))));
    const remote = Array.from({ length: threads }, () => new RemoteHand(compiled));
    await Promise.all(remote.map((hand) => hand.ready));
    return new Crew(remote);
  }

  constructor(hands) {
    this.hands = hands;
    /** Where the stretch that each hand is reading starts in the file. */
    this.busy = hands.map(() => null);
  }

  async open(description) {
    await Promise.all(this.hands.map((hand) => hand.open(description)));
  }

  /**
   * One pass over the file.
   *
   * @param {object} pass
   * @param {import("./hand.js").View} pass.view
   * @param {object} pass.task
   * @param {number} pass.count Number of stretches.
   * @param {(index: number) => import("./hand.js").Stretch | null} pass.stretch
   *   Called when a hand is ready for it. Without one, the pass skips it.
   * @param {(index: number, passage: number, certain: number) => Promise<number>} [pass.surveyed]
   *   Answers the state at the start of a stretch, see `Hand.stretch`.
   * @param {(index: number, result: object, hand: number) => unknown} pass.settle
   *   The hand waits for it before it takes another stretch, and then uses the
   *   arrays of the result again.
   * @param {AbortSignal} [pass.signal]
   * @returns What each hand gathered.
   */
  async pass({ view, task, count, stretch, surveyed, settle, signal }) {
    const prepared = this.hands.map((hand) => hand.prepare(view, task));
    await this.share(
      count,
      async (hand, index, number) => {
        await prepared[number];
        const given = stretch(index);
        if (!given) return;
        this.busy[number] = given.from;
        const result = await hand.stretch(given, surveyed && ((...survey) => surveyed(index, ...survey)));
        signal?.throwIfAborted();
        await settle(index, result, number);
      },
      signal,
    ).finally(() => this.busy.fill(null));
    return Promise.all(this.hands.map((hand) => hand.finish()));
  }

  /**
   * Gives `count` jobs to the hands. After a failure no job is given, and those
   * under way are waited for: every hand must be idle before the next pass.
   *
   * @param {(hand: Hand, index: number, number: number) => Promise<void>} job
   */
  async share(count, job, signal) {
    let next = 0;
    let failure;
    const work = async (hand, number) => {
      while (next < count && !failure) {
        try {
          signal?.throwIfAborted();
          await job(hand, next++, number);
        } catch (error) {
          failure ??= { error };
        }
      }
    };
    await Promise.all(this.hands.map(work));
    if (failure) throw failure.error;
  }

  dismiss() {
    for (const hand of this.hands) hand.dismiss?.();
  }
}
