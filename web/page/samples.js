/** What can be tried without a file: a ledger of any size, and public data. */

import { button, el } from "./dom.js";
import * as format from "./format.js";
import { words } from "./words.js";

const LEDGERS = [200e6, 1e9, 2.5e9, 10e9];

/** Compressed files of the site, see data/README.md. */
export const DATA = [];

export const SIRENE = "https://www.data.gouv.fr/datasets/base-sirene-des-entreprises-et-de-leurs-etablissements-siren-siret/";

/** The first ledger: large, but not on a telephone. */
export const firstSize = () => (Math.min(innerWidth, screen.width) < 700 || (navigator.hardwareConcurrency ?? 4) < 4 ? 50e6 : 200e6);

export async function openLedger(session, bytes) {
  const ledger = await session.engine.ledgerSize(bytes);
  return session.open({ ledger }, { name: "ledger.csv", fictional: true });
}

/** @param {{ file: string, name: string }} data */
export async function openData(session, { file, name, source }) {
  const response = await fetch(new URL(`../data/${file}`, import.meta.url));
  if (!response.ok) throw new Error(`${response.status} ${file}`);
  const text = response.body.pipeThrough(new DecompressionStream("gzip"));
  return session.open({ file: await new Response(text).blob() }, { name, source });
}

/** @param {(open: () => Promise<void>) => void} run Closes the panel and opens. */
export function samplesPanel(session, run) {
  const text = words();
  return [
    el("section", {}, el("h3", {}, text.ledgerTitle), el("p", {}, text.ledgerText), el("div.actions", {}, LEDGERS.map((bytes) => button(format.size(bytes), () => run(() => openLedger(session, bytes)))))),
    DATA.length > 0 &&
      el(
        "section",
        {},
        el("h3", {}, text.realTitle),
        el(
          "ul.samples",
          {},
          DATA.map((data) =>
            el(
              "li",
              {},
              button(data.title[document.documentElement.lang], () => run(() => openData(session, data))),
              el("p.note", {}, `${data.about[document.documentElement.lang]} ${text.downloads(format.size(data.bytes))}.`),
            ),
          ),
        ),
      ),
    el("section", {}, el("h3", {}, text.largeTitle), el("p", {}, text.largeText), el("p", {}, el("a", { href: SIRENE }, text.largeLink))),
  ];
}
