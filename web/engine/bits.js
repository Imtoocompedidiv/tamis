/** Masks of records: one bit each, the lowest bit of a byte first. */

const COUNTS = Uint8Array.from({ length: 256 }, (_, byte) => byte.toString(2).replaceAll("0", "").length);

export const hasBit = (bits, index) => ((bits[index >> 3] ?? 0) >> (index & 7)) & 1;

export function setBit(bits, index) {
  bits[index >> 3] |= 1 << (index & 7);
}

export function clearBit(bits, index) {
  bits[index >> 3] &= ~(1 << (index & 7));
}

export const maskFor = (records) => new Uint8Array((records + 7) >> 3);

export function countBits(bits) {
  let count = 0;
  for (const byte of bits) count += COUNTS[byte];
  return count;
}

/** Index of the set bit that has `rank` others before it. */
export function selectBit(bits, rank) {
  let byte = 0;
  while (rank >= COUNTS[bits[byte]]) rank -= COUNTS[bits[byte++]];
  for (let bit = 0; ; bit++) {
    if ((bits[byte] >> bit) & 1 && rank-- === 0) return byte * 8 + bit;
  }
}

/** Number of set bits before `index`. */
export function rankBit(bits, index) {
  let count = 0;
  for (let byte = 0; byte < index >> 3; byte++) count += COUNTS[bits[byte]];
  return count + COUNTS[(bits[index >> 3] ?? 0) & ((1 << (index & 7)) - 1)];
}

export function forEachBit(bits, each) {
  for (let byte = 0; byte < bits.length; byte++) {
    for (let rest = bits[byte]; rest !== 0; rest &= rest - 1) each(byte * 8 + 31 - Math.clz32(rest & -rest));
  }
}

/** `count` bits from any place, as a mask of their own. */
export function sliceBits(bits, from, count) {
  const out = maskFor(count);
  const shift = from & 7;
  for (let byte = 0; byte < out.length; byte++) {
    const at = (from >> 3) + byte;
    out[byte] = (bits[at] >> shift) | ((bits[at + 1] ?? 0) << (8 - shift));
  }
  if (count & 7) out[out.length - 1] &= (1 << (count & 7)) - 1;
  return out;
}
