/**
 * Browsers cannot make an element of more than a few million pixels, and 80
 * million rows would need two billion. The element is thus made of a height
 * that they accept, and moves over the real one.
 *
 * A small movement moves the rows by as much. A large one, made by dragging the
 * bar, goes to the same share of the real height. Between the two, an offset is
 * changed each time the scroll enters another page of the element, so that the
 * bar and the rows reach both ends together. The idea comes from SlickGrid.
 */

/** Well below the limit of every browser. */
const TALLEST = 4_000_000;
/** The element is divided into this many pages. */
const PAGES = 100;

export class TallScroll {
  /**
   * @param {HTMLElement} scroller
   * @param {HTMLElement} filler Element whose height makes the scroll bar.
   */
  constructor(scroller, filler) {
    Object.assign(this, { scroller, filler });
    [this.total, this.view, this.height] = [0, 0, 0];
    /** Pixels between a place in the real height and in the element. */
    this.offset = 0;
    this.physical = 0;
  }

  /** @param {number} total Real height. @param {number} view Height that is visible. */
  resize(total, view) {
    const { top } = this;
    this.total = total;
    this.view = view;
    this.height = Math.min(total, TALLEST);
    this.page = this.height / PAGES;
    this.pages = Math.ceil(total / this.page);
    this.filler.style.height = `${this.height}px`;
    this.top = top;
  }

  get top() {
    return this.physical + this.offset;
  }

  set top(place) {
    const top = Math.max(0, Math.min(place, this.total - this.view));
    this.enter(this.total > this.height ? Math.floor(top / this.page) : 0);
    this.physical = Math.round(top - this.offset);
    if (this.scroller.scrollTop !== this.physical) this.scroller.scrollTop = this.physical;
  }

  enter(page) {
    const excess = this.total - this.height;
    this.offset = excess > 0 ? Math.round((Math.min(page, this.pages - 1) * excess) / (this.pages - 1)) : 0;
  }

  /** To call when the element has scrolled. */
  moved() {
    const { scrollTop } = this.scroller;
    if (Math.abs(scrollTop - this.physical) < this.view || this.total === this.height) {
      this.top = scrollTop + this.offset;
    } else {
      this.top = (scrollTop * (this.total - this.view)) / (this.height - this.view);
    }
  }
}
