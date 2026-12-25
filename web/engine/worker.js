/** A hand in a thread of its own, see `RemoteHand`. */

import { Hand } from "./hand.js";
import { serve, tell } from "./port.js";

let hand;
/** Settles the question that the stretch under way has asked. */
let answer;

serve({
  async start(compiled) {
    hand = await Hand.start(compiled);
  },
  open: (description) => hand.open(description),
  prepare: (view, task) => hand.prepare(view, task),
  stretch(stretch, spare) {
    hand.spare = spare;
    return hand.stretch(stretch, (passage, certain) => {
      tell({ passage, certain });
      return new Promise((resolve) => (answer = resolve));
    });
  },
  answer: (entry) => answer(entry),
  finish: () => hand.finish(),
  sort: (input) => hand.sort(input),
  memory: () => hand.memory(),
});
