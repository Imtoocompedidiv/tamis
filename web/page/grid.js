/**
 * The rows on screen. Only those exist as elements; their text is asked to the
 * engine, which reads it again in the file.
 */

import { el, onOneLine } from "./dom.js";
import * as format from "./format.js";
import { Head } from "./header.js";
import { TallScroll } from "./scroll.js";
import { words } from "./words.js";

const ROW = 28;
/** Rows asked at once. */
const BLOCK = 64;
/** Blocks kept, beyond which the oldest go. */
const MOST_BLOCKS = 40;
const [NARROWEST, WIDEST] = [148, 320];
/** Two dates fit in the head. */
const NARROWEST_SCALE = 184;
/** Rows and pixels drawn past the edges. */
const MORE_ROWS = 6;
const MORE_PIXELS = 200;

const NUMBERS = ["integer", "decimal", "amount"];

export class Grid {
  /**
   * @param {import("./session.js").Session} session
   * @param {object} listeners
   * @param {(action: string, column: number) => void} listeners.act
   * @param {(cell: object | null) => void} listeners.onCell The active cell.
   * @param {(stretch: number) => void} listeners.onPlace Where the first row
   *   on screen is in the file.
   */
  constructor(session, listeners) {
    Object.assign(this, { session, ...listeners });
    this.corner = el("div.corner", { role: "columnheader", "aria-colindex": 1 });
    this.heads = el("div.heads", { role: "row", "aria-rowindex": 1 });
    this.body = el("div.body", { role: "rowgroup" });
    this.empty = el("p.no-rows", { hidden: true });
    this.element = el("div.grid", { role: "grid", tabIndex: 0 }, el("div", { role: "rowgroup", className: "heads-group" }, this.heads), this.body);
    this.scroll = new TallScroll(this.element, this.body);
    /** Elements of the rows, by place. */
    this.rows = new Map();
    this.forget();
    this.element.addEventListener("scroll", () => {
      this.scroll.moved();
      this.draw();
    });
    this.element.addEventListener("keydown", (event) => this.key(event));
    this.element.addEventListener("pointerdown", (event) => this.pointed(event));
    new ResizeObserver(() => this.draw()).observe(this.element);
  }

  /** Another file. */
  forget() {
    this.file = null;
    this.widths = [];
    this.measured = false;
    /** Columns whose first cells are numbers. */
    this.figures = [];
    /** Blocks of rows received, by number, for the epoch they were asked in. */
    this.blocks = new Map();
    /** Blocks asked for and still to come. */
    this.pending = 0;
    /** Cell under the keyboard: a row of -1 is the head. */
    this.active = { row: -1, column: 0 };
    this.clearRows();
  }

  clearRows() {
    this.rows.forEach((row) => row.remove());
    this.rows.clear();
  }

  /** Follows the session. */
  update() {
    const { file, rows, epoch, waiting } = this.session;
    if (file !== this.file) {
      this.forget();
      this.file = file;
      this.heads.replaceChildren(this.corner);
      if (!file) return;
      this.columns = Array.from({ length: file.width }, (_, column) => new Head(column, this.act));
      this.widths = Array(file.width).fill(NARROWEST);
      this.place();
      this.scroll.resize(0, 0);
      this.element.scrollTo(0, 0);
    }
    if (!file) return;
    const { table, number, noRows } = words();
    this.element.setAttribute("aria-label", table);
    this.element.setAttribute("aria-rowcount", rows + 1);
    this.element.setAttribute("aria-colcount", file.width + 1);
    this.corner.textContent = number;
    this.epoch = epoch;
    this.empty.textContent = noRows;
    this.empty.hidden = rows > 0 || waiting > 0;
    this.headsDrawn = null;
    this.draw();
  }

  /** Whether what is on screen is about to change. */
  tellBusy() {
    this.element.setAttribute("aria-busy", String(this.session.waiting > 0 || this.pending > 0));
  }

  /** Where each column starts. */
  place() {
    let at = 0;
    this.lefts = this.widths.map((width) => (at += width) - width);
    this.width = at;
    this.element.style.setProperty("--width", `${at}px`);
  }

  /** Widths and sides that suit the first rows. */
  measure(rows) {
    this.figures = this.widths.map((_, column) => looksLikeFigures(rows.map(({ cells }) => textOf(cells[column]))));
    const context = document.createElement("canvas").getContext("2d");
    const { fontFamily } = getComputedStyle(this.element);
    this.widths = this.widths.map((_, column) => {
      context.font = `600 14px ${fontFamily}`;
      const name = context.measureText(this.session.nameOf(column)).width + 54;
      context.font = `14px ${fontFamily}`;
      const texts = rows.slice(0, 40).map(({ cells }) => context.measureText(textOf(cells[column])).width + 26);
      const least = this.file.bars[column] ? NARROWEST_SCALE : NARROWEST;
      return Math.round(Math.min(WIDEST, Math.max(least, name, ...texts)));
    });
    this.place();
    this.measured = true;
    this.clearRows();
  }

  get view() {
    return Math.max(0, this.element.clientHeight - this.heads.offsetHeight);
  }

  /** Places of the rows on screen. */
  get visible() {
    const first = Math.floor(this.scroll.top / ROW);
    return { first, last: Math.min(this.session.rows, Math.ceil((this.scroll.top + this.view) / ROW)) };
  }

  draw() {
    if (!this.file) return;
    this.scroll.resize(this.session.rows * ROW, this.view);
    const { first, last } = this.visible;
    const [from, to] = [Math.max(0, first - MORE_ROWS), Math.min(this.session.rows, last + MORE_ROWS)];
    this.request(from, to);
    this.drawHeads();
    const columns = this.columnsInView();
    for (const [place, row] of this.rows) {
      if (place < from || place >= to) {
        row.remove();
        this.rows.delete(place);
      }
    }
    for (let place = from; place < to; place++) this.drawRow(place, columns);
    this.onPlace(this.rowAt(first)?.stretch);
    this.mark();
  }

  columnsInView() {
    const { scrollLeft, clientWidth } = this.element;
    const shown = [];
    this.lefts.forEach((left, column) => {
      if (left + this.widths[column] > scrollLeft - MORE_PIXELS && left < scrollLeft + clientWidth + MORE_PIXELS) shown.push(column);
    });
    return shown;
  }

  drawHeads() {
    const columns = this.columnsInView();
    const key = columns.join();
    if (key === this.headsDrawn) return;
    this.headsDrawn = key;
    const elements = columns.map((column) => {
      const head = this.columns[column];
      head.element.style.left = `${this.lefts[column]}px`;
      head.element.style.width = `${this.widths[column]}px`;
      head.draw(this.session, this.widths[column]);
      return head.element;
    });
    // Those that stay are not touched, or a click under way would be lost.
    const wanted = [this.corner, ...elements];
    if (wanted.length !== this.heads.children.length || wanted.some((element, index) => element !== this.heads.children[index])) {
      this.heads.replaceChildren(...wanted);
    }
  }

  drawRow(place, columns) {
    let row = this.rows.get(place);
    if (!row) {
      row = el("div.row", { role: "row", "aria-rowindex": place + 2 });
      this.rows.set(place, row);
      this.body.append(row);
    }
    row.style.transform = `translateY(${place * ROW - this.scroll.offset}px)`;
    const data = this.rowAt(place);
    const key = `${columns[0]}-${columns.at(-1)}`;
    if (row.data === data && row.key === key) return;
    Object.assign(row, { data, key });
    const number = el("div.number", { role: "rowheader", "aria-colindex": 1 }, data ? format.count(this.numberOf(data.record)) : "");
    row.replaceChildren(number, ...columns.map((column) => this.cell(place, column, data)));
  }

  cell(place, column, data) {
    const cell = data?.cells[column];
    const text = textOf(cell);
    const element = el("div.cell", { role: "gridcell", id: `cell-${place}-${column}`, "aria-colindex": column + 2 }, onOneLine(text));
    element.style.left = `${this.lefts[column]}px`;
    element.style.width = `${this.widths[column]}px`;
    const { kind } = this.session.columns[column] ?? {};
    if (kind ? NUMBERS.includes(kind) : this.figures[column]) element.classList.add("figures");
    if (cell?.was !== undefined) element.classList.add("changed");
    return element;
  }

  /** Rows are numbered from one, without the line of the names. */
  numberOf = (record) => record + (this.file.dialect.header ? 0 : 1);

  rowAt(place) {
    return this.blocks.get(Math.floor(place / BLOCK))?.rows[place % BLOCK];
  }

  /** Asks for the blocks on screen that are missing or out of date. */
  request(first, last) {
    const { epoch, file } = this;
    for (let block = Math.floor(first / BLOCK); block * BLOCK < last; block++) {
      const known = this.blocks.get(block);
      const size = Math.min(BLOCK, this.session.rows - block * BLOCK);
      if (known && known.epoch === epoch && known.asked >= size) continue;
      this.blocks.delete(block);
      this.blocks.set(block, { epoch, asked: size, rows: known?.rows ?? [] });
      this.pending++;
      this.session.engine.window(block * BLOCK, block * BLOCK + size).then(
        (rows) => {
          if (this.file !== file) return;
          this.pending--;
          this.tellBusy();
          if (this.epoch !== epoch) return;
          const kept = this.blocks.get(block);
          if (kept) kept.rows = rows;
          if (!this.measured && rows.length) this.measure(rows);
          this.draw();
          this.tellCell();
        },
        (error) => {
          if (this.file !== file) return;
          this.pending--;
          this.session.fail(error);
        },
      );
    }
    this.tellBusy();
    while (this.blocks.size > MOST_BLOCKS) this.blocks.delete(this.blocks.keys().next().value);
  }

  // The active cell.

  mark() {
    this.element.querySelector(".active")?.classList.remove("active");
    const { row, column } = this.active;
    const element = document.getElementById(row < 0 ? `head-${column}` : `cell-${row}-${column}`);
    element?.classList.add("active");
    if (element) this.element.setAttribute("aria-activedescendant", element.id);
    else this.element.removeAttribute("aria-activedescendant");
  }

  activate(row, column) {
    this.active = {
      row: Math.max(-1, Math.min(row, this.session.rows - 1)),
      column: Math.max(0, Math.min(column, this.file.width - 1)),
    };
    this.reveal();
    this.draw();
    this.tellCell();
  }

  /** Scrolls just enough to show the active cell. */
  reveal() {
    const { row, column } = this.active;
    const { top } = this.scroll;
    if (row >= 0) {
      if (row * ROW < top) this.scroll.top = row * ROW;
      else if ((row + 1) * ROW > top + this.view) this.scroll.top = (row + 1) * ROW - this.view;
    }
    this.revealColumn(column);
  }

  revealColumn(column) {
    const { scrollLeft, clientWidth } = this.element;
    const room = clientWidth - this.corner.offsetWidth;
    const [left, right] = [this.lefts[column], this.lefts[column] + this.widths[column]];
    if (left < scrollLeft) this.element.scrollLeft = left;
    else if (right > scrollLeft + room) this.element.scrollLeft = Math.min(left, right - room);
  }

  /** Shows a place among the rows, a third of the way down. */
  goTo(place) {
    this.scroll.top = place * ROW - this.view / 3;
    this.activate(place, this.active.column);
  }

  tellCell() {
    const { row, column } = this.active;
    const data = row >= 0 && this.rowAt(row);
    this.onCell(data ? { column, row: this.numberOf(data.record), record: data.record, cell: data.cells[column] } : null);
  }

  key(event) {
    if (!this.file || event.altKey) return;
    const { row, column } = this.active;
    const page = Math.max(1, Math.floor(this.view / ROW) - 1);
    const far = event.ctrlKey || event.metaKey;
    const move = {
      ArrowUp: [far ? 0 : row - 1, column],
      ArrowDown: [far ? Infinity : row + 1, column],
      ArrowLeft: [row, far ? 0 : column - 1],
      ArrowRight: [row, far ? Infinity : column + 1],
      PageUp: [Math.max(0, row - page), column],
      PageDown: [row + page, column],
      Home: [far ? 0 : row, 0],
      End: [far ? Infinity : row, Infinity],
    }[event.key];
    if (move) this.activate(...move);
    else if (event.key === "Enter") this.act("open", column);
    else if (far && event.key === "c" && row >= 0 && !getSelection().toString()) {
      this.copy(this.rowAt(row), column);
    } else return;
    event.preventDefault();
  }

  /** Copies a cell, all of it even when the table only shows its beginning. */
  async copy(data, column) {
    const cell = data?.cells[column];
    const whole = cell?.length ? await this.session.engine.cell(data.record, column) : cell;
    await navigator.clipboard?.writeText(textOf(whole));
  }

  pointed(event) {
    const cell = event.target.closest(".cell");
    if (!cell || event.button !== 0) return;
    const [, row, column] = cell.id.split("-").map(Number);
    this.activate(row, column);
  }
}

/** Digits without words nor the signs of a date, in most cells. */
function looksLikeFigures(texts) {
  const filled = texts.filter((text) => text.trim());
  const figures = filled.filter((text) => /^[^\p{L}\d]*\d[\d\s.,'’]*[^\p{L}\d]*$/u.test(text) && !/^\d+\.\d+\./.test(text));
  return figures.length * 2 > filled.length;
}

/** A cell is a text, or an object when there is more to say about it. */
export const textOf = (cell) => (typeof cell === "string" ? cell : (cell?.text ?? ""));
