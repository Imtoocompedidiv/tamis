/** Numbers, sizes and dates as each language writes them. */

import { language } from "./words.js";

const locale = () => (language() === "fr" ? "fr-FR" : "en-GB");
const cache = new Map();

function formatter(options) {
  const key = locale() + JSON.stringify(options);
  if (!cache.has(key)) {
    const { format } = new Intl.NumberFormat(locale(), { useGrouping: "min2", ...options });
    // Four digits stay together, or a year would read 1,900. The narrow space
    // that French asks for is hardly visible in this font.
    cache.set(key, { format: (value) => format(value).replaceAll("\u202f", "\u00a0") });
  }
  return cache.get(key);
}

export const count = (value) => formatter({ maximumFractionDigits: 0 }).format(value);

/** A value of a column: as many digits as it takes, and no more. */
export function value(number) {
  const size = Math.abs(number);
  if (size !== 0 && (size >= 1e15 || size < 1e-4)) return formatter({ notation: "scientific", maximumFractionDigits: 3 }).format(number);
  return formatter({ maximumFractionDigits: size < 1 ? 4 : 2 }).format(number);
}

/** A share: never 0 % or 100 % when some are left on the other side. */
export function share(part, whole) {
  if (!whole) return formatter({ style: "percent" }).format(0);
  const ratio = part / whole;
  const percent = formatter({ style: "percent", maximumFractionDigits: ratio < 0.1 || (ratio > 0.99 && ratio < 1) ? 1 : 0 });
  if (part > 0 && ratio < 0.001) return `< ${percent.format(0.001)}`;
  if (part < whole && ratio > 0.999) return `> ${percent.format(0.999)}`;
  return percent.format(ratio);
}

/** Bytes, counted by thousands as on a disk. */
export function size(bytes) {
  const units = language() === "fr" ? ["octets", "ko", "Mo", "Go"] : ["bytes", "kB", "MB", "GB"];
  let unit = 0;
  let amount = bytes;
  for (; amount >= 999.5 && unit < 3; unit++) amount /= 1000;
  const digits = unit === 0 || amount >= 100 ? 0 : amount >= 10 ? 1 : 2;
  return `${formatter({ maximumFractionDigits: digits }).format(amount)}\u00a0${units[unit]}`;
}

export function duration(ms) {
  if (ms < 1) return "< 1\u00a0ms";
  if (ms < 1000) return `${count(ms)}\u00a0ms`;
  return `${formatter({ minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(ms / 1000)}\u00a0s`;
}

/** Seconds since 1970, as the file writes dates: the hour only if it counts. */
export function date(seconds) {
  const [day, time] = new Date(seconds * 1000).toISOString().split("T");
  return time.startsWith("00:00:00") ? day : `${day} ${time.slice(0, 5)}`;
}
