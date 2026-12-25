/** Small helpers to build the page. */

/**
 * @param {string} tag Name of the element, with its class after a point.
 * @param {object} [properties] Properties of the element, or attributes when it
 *   has no such property.
 * @param {...(Node | string | null | false | undefined | Array)} children
 */
export function el(tag, properties = {}, ...children) {
  const [name, ...classes] = tag.split(".");
  const element = document.createElement(name);
  element.classList.add(...classes);
  for (const [key, value] of Object.entries(properties)) {
    if (key in element) element[key] = value;
    else if (value !== null && value !== undefined && value !== false) element.setAttribute(key, value);
  }
  element.append(...children.flat(3).filter((child) => child || child === 0));
  return element;
}

/**
 * Replaces what an element contains. The control that has the focus gets it
 * back if the new content has one with the same `data-key`.
 */
export function refill(element, ...children) {
  const { activeElement } = document;
  const key = element.contains(activeElement) && activeElement.dataset.key;
  const { scrollTop } = element;
  element.replaceChildren(...children.flat(3).filter(Boolean));
  element.scrollTop = scrollTop;
  if (key) element.querySelector(`[data-key="${CSS.escape(key)}"]`)?.focus({ preventScroll: true });
}

export const button = (label, onclick, properties = {}) => el("button", { type: "button", onclick, ...properties }, label);

/** A text on one line, with a sign where it breaks. */
export const onOneLine = (text) => text.split(/\r\n|\r|\n/).flatMap((line, index) => (index ? [el("span.break", {}, "↵"), line] : [line]));

/** A canvas as sharp as the screen, cleared, and its context in CSS pixels. */
export function paper(canvas, width, height) {
  const ratio = window.devicePixelRatio || 1;
  const [w, h] = [Math.round(width * ratio), Math.round(height * ratio)];
  if (canvas.width !== w || canvas.height !== h) {
    [canvas.width, canvas.height] = [w, h];
    [canvas.style.width, canvas.style.height] = [`${width}px`, `${height}px`];
  }
  const context = canvas.getContext("2d");
  context.setTransform(ratio, 0, 0, ratio, 0, 0);
  context.clearRect(0, 0, width, height);
  return context;
}

const colours = new Map();

/** A colour of the style sheet, which has only one theme. */
export function colour(name) {
  if (!colours.has(name)) colours.set(name, getComputedStyle(document.documentElement).getPropertyValue(`--${name}`).trim());
  return colours.get(name);
}
