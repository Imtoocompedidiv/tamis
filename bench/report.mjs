/**
 * Puts the results of `run.mjs` in the README files, between two marks. With
 * `--check`, fails if they do not show the results that are in bench/results.
 */
import { readFileSync, readdirSync, writeFileSync } from "node:fs";

const RESULTS = new URL("results/", import.meta.url);
const TOOLS = { tamis: "Tamis", duckdb: "DuckDB-WASM", papaparse: "PapaParse" };

const LANGUAGES = [
  {
    readme: "README.md",
    locale: "en-GB",
    title: (size, rows, { processor, threads }) => `${size} GB, ${rows} rows. ${processor}, ${threads} threads`,
    cell: (seconds, memory) => `${seconds} s, ${memory} MB`,
    failed: "fails",
    questions: {
      read: "Read everything and describe each column",
      count: "Count the rows",
      filter: "Count the orders of one city",
      sort: "Sort by e-mail address and show the middle",
      clean: "Two rules, duplicates removed, new file written",
    },
  },
  {
    readme: "README.fr.md",
    locale: "fr-FR",
    title: (size, rows, { processor, threads }) => `${size} Go, ${rows} lignes. ${processor}, ${threads} fils`,
    cell: (seconds, memory) => `${seconds} s, ${memory} Mo`,
    failed: "échoue",
    questions: {
      read: "Tout lire et décrire chaque colonne",
      count: "Compter les lignes",
      filter: "Compter les commandes d'une ville",
      sort: "Trier par adresse électronique et montrer le milieu",
      clean: "Deux règles, doublons retirés, nouveau fichier écrit",
    },
  },
];

const results = readdirSync(RESULTS)
  .filter((name) => name.endsWith(".json"))
  .map((name) => JSON.parse(readFileSync(new URL(name, RESULTS), "utf8")))
  .sort((a, b) => a.file.bytes - b.file.bytes);

function table({ machine, file, tools }, { locale, title, cell, failed, questions }) {
  // The narrow no-break space of French is missing from many fonts.
  const number = (value, digits) =>
    value.toLocaleString(locale, { minimumFractionDigits: digits, maximumFractionDigits: digits }).replaceAll("\u202f", "\u00a0");
  const names = Object.keys(TOOLS).filter((name) => tools[name]);
  const asked = Object.entries(questions).filter(([question]) => names.some((name) => tools[name][question]));
  const show = (answer) => {
    if (!answer) return "";
    if (answer.error) return failed;
    // On one line.
    return cell(number(answer.ms / 1000, 1), number(answer.peak / 1e6, 0)).replaceAll(" ", "\u00a0");
  };
  return [
    [title((file.bytes / 1e9).toLocaleString(locale), number(file.rows, 0), machine), ...names.map((name) => TOOLS[name])],
    ["---", ...names.map(() => "---:")],
    ...asked.map(([question, text]) => [text, ...names.map((name) => show(tools[name][question]))]),
  ]
    .map((cells) => `| ${cells.join(" | ")} |`)
    .join("\n");
}

for (const language of LANGUAGES) {
  const path = new URL(`../${language.readme}`, import.meta.url);
  const text = readFileSync(path, "utf8");
  const tables = results.map((result) => table(result, language)).join("\n\n");
  const updated = text.replace(/(?<=<!-- bench -->\n)[^]*(?=<!-- \/bench -->)/, () => `\n${tables}\n\n`);
  if (!process.argv.includes("--check")) writeFileSync(path, updated);
  else if (updated !== text) throw new Error(`${language.readme} does not show the results. Run node bench/report.mjs`);
}
