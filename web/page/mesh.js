/**
 * The whole file as the mesh of a sieve: one opening per stretch. It fills as
 * the threads read, and then tells where the rows that a filter keeps are.
 */

import { colour, el, paper } from "./dom.js";
import * as format from "./format.js";
import { words } from "./words.js";

const LINE = 9;
const NARROWEST = 4;
const MOST_LINES = 4;
const UNREAD = 255;

export class Mesh {
  /** @param {(stretch: number) => void} go */
  constructor(session, go) {
    this.session = session;
    this.canvas = el("canvas", { role: "img" });
    this.element = el("div.mesh", {}, this.canvas);
    this.canvas.addEventListener("click", ({ offsetX, offsetY }) => {
      const { columns, step } = this.shape;
      const stretch = Math.floor(offsetY / LINE) * columns + Math.floor(offsetX / step);
      if (stretch < this.count && !session.wanted.sort) go(stretch);
    });
    new ResizeObserver(() => this.draw()).observe(this.element);
  }

  get count() {
    return this.session.file?.stretches ?? 0;
  }

  update() {
    const { mesh, meshHint } = words();
    this.canvas.setAttribute("aria-label", mesh(format.count(this.count)));
    this.canvas.title = `${mesh(format.count(this.count))}. ${this.session.wanted.sort ? "" : meshHint}`;
    this.canvas.classList.toggle("still", Boolean(this.session.wanted.sort));
    this.draw();
  }

  draw() {
    const width = this.element.clientWidth;
    if (!width) return;
    const lines = Math.min(MOST_LINES, Math.max(1, Math.ceil((this.count * NARROWEST) / width)));
    const columns = Math.max(1, Math.ceil(this.count / lines));
    const step = width / columns;
    this.shape = { columns, step };
    const context = paper(this.canvas, width, lines * LINE);
    const gap = step > 6 ? 1.5 : 0.8;
    const { mesh, busy } = this.session;
    const filtered = this.session.wanted.conditions.length > 0;
    for (let stretch = 0; stretch < this.count; stretch++) {
      const share = mesh[stretch] ?? UNREAD;
      const x = (stretch % columns) * step;
      const y = Math.floor(stretch / columns) * LINE;
      context.globalAlpha = 1;
      if (busy.includes(stretch)) context.fillStyle = colour("brass");
      else if (share === UNREAD || share === 0) context.fillStyle = colour("hole");
      else {
        context.fillStyle = colour(filtered ? "brass" : "grain-2");
        // Even one row in a stretch must be seen.
        context.globalAlpha = filtered ? 0.3 + (0.7 * share) / 254 : 1;
      }
      context.fillRect(x, y, step - gap, LINE - gap);
    }
    context.globalAlpha = 1;
    if (this.here < this.count) {
      const [x, y] = [(this.here % columns) * step, Math.floor(this.here / columns) * LINE];
      context.strokeStyle = colour("ink");
      context.lineWidth = 2;
      context.strokeRect(x, y + 1, Math.max(3, step - gap), LINE - gap - 1);
    }
  }

  /** Marks the stretch of the rows on screen. */
  show(stretch) {
    if (stretch === this.here) return;
    this.here = stretch;
    this.draw();
  }
}
