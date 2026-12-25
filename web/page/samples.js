/** What can be tried without a file: a ledger of any size, and public data. */

import { button, el } from "./dom.js";
import * as format from "./format.js";
import { words } from "./words.js";

const LEDGERS = [200e6, 1e9, 2.5e9, 10e9];

/** Files of the site as their authors publish them, compressed. */
export const DATA = [
  {
    file: "prenoms-2025-nat.csv.gz",
    name: "prenoms-2025-nat.csv",
    bytes: 4_759_315,
    title: { fr: "Prénoms donnés en France de 1900 à 2025", en: "First names given in France, 1900 to 2025" },
    about: {
      fr: "724 645 lignes, avec des points-virgules. Insee, Licence ouverte 2.0.",
      en: "724,645 rows, with semicolons. Insee, Licence ouverte 2.0.",
    },
    publisher: { name: "Insee", link: "https://www.insee.fr/fr/statistiques/8595130?sommaire=8595113" },
  },
  {
    file: "airports.csv.gz",
    name: "airports.csv",
    bytes: 3_823_209,
    title: { fr: "Aéroports et héliports du monde", en: "Airports and heliports of the world" },
    about: {
      fr: "86 601 lignes entre guillemets, avec des noms dans toutes les écritures. OurAirports, domaine public, copie du 25 décembre 2026.",
      en: "86,601 quoted rows, with names in many scripts. OurAirports, public domain, copied on 25 December 2026.",
    },
    publisher: { name: "OurAirports", link: "https://ourairports.com/data/" },
  },
  {
    file: "019HexaSmal.csv.gz",
    name: "019HexaSmal.csv",
    bytes: 452_202,
    title: { fr: "Codes postaux français", en: "French postcodes" },
    about: {
      fr: "39 192 lignes en Windows-1252. La Poste, Licence ouverte 2.0, fichier du 8 décembre 2026.",
      en: "39,192 rows in Windows-1252. La Poste, Licence ouverte 2.0, file of 8 December 2026.",
    },
    publisher: { name: "La Poste", link: "https://www.data.gouv.fr/datasets/base-officielle-des-codes-postaux" },
  },
];

export const SIRENE = "https://www.data.gouv.fr/datasets/base-sirene-des-entreprises-et-de-leurs-etablissements-siren-siret/";

/** The first ledger: large, but not on a telephone. */
export const firstSize = () => (Math.min(innerWidth, screen.width) < 700 || (navigator.hardwareConcurrency ?? 4) < 4 ? 50e6 : 200e6);

export async function openLedger(session, bytes) {
  const ledger = await session.engine.ledgerSize(bytes);
  return session.open({ ledger }, { name: "ledger.csv", fictional: true });
}

/** @param {{ file: string, name: string }} data */
export async function openData(session, { file, name, publisher }) {
  const response = await fetch(new URL(`../data/${file}`, import.meta.url));
  if (!response.ok) throw new Error(`${response.status} ${file}`);
  const text = response.body.pipeThrough(new DecompressionStream("gzip"));
  return session.open({ file: await new Response(text).blob() }, { name, publisher });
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
