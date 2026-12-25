/**
 * The same questions for each tool, about the ledger of the generator. Every
 * answer is compared with those of the other tools by `run.mjs`.
 *
 * - `read`: what is in the file. Tamis and DuckDB describe each column (type,
 *   extremes, distinct values, empty cells), PapaParse only counts the rows.
 * - `count`: the number of rows, for the tools that can stop at that.
 * - `filter`: the number of orders from Genève.
 * - `sort`: the e-mail addresses in the middle of the file sorted by address.
 * - `clean`: the bytes of a new file with the amounts and the dates in one form,
 *   without the orders entered twice. Only Tamis does it.
 */

const CITY = "Genève";
const SHOWN = 50;

async function tamis(file) {
  const { startEngine } = await import("/tamis/engine/client.js");
  let state;
  const engine = await startEngine((event) => (state = event));
  let columns;
  return {
    async read() {
      ({ names: columns } = await engine.open({ file }));
      await engine.want({});
      return state.rows;
    },
    async filter() {
      await engine.want({ conditions: [{ column: columns.indexOf("city"), test: "is", operands: [CITY] }] });
      const { rows } = state;
      await engine.want({ conditions: [] });
      return rows;
    },
    async sort() {
      const column = columns.indexOf("email");
      await engine.want({ sort: { column } });
      const middle = Math.floor(state.rows / 2);
      const rows = await engine.window(middle, middle + SHOWN);
      return rows.map(({ cells }) => cells[column].text ?? cells[column]);
    },
    async clean() {
      const at = (...names) => names.map((name) => columns.indexOf(name));
      const rules = [
        { name: "amounts", columns: at("amount"), settings: ["grouping", "euro"] },
        { name: "dates", columns: at("date"), settings: ["day"] },
      ];
      await engine.want({ sort: null, rules, unique: at("date", "customer", "email", "product", "amount") });
      const { bytes } = await engine.export({ name: "clean.csv", names: columns, delimiter: ",", journal: true });
      return bytes;
    },
  };
}

async function duckdb(file, build) {
  const { AsyncDuckDB, VoidLogger, DuckDBDataProtocol } = await import("@duckdb/duckdb-wasm");
  const dist = new URL("node_modules/@duckdb/duckdb-wasm/dist/", location.href);
  const script = (name) => new URL(`duckdb-browser-${build}.${name}.js`, dist).href;
  const db = new AsyncDuckDB(new VoidLogger(), new Worker(script("worker")));
  await db.instantiate(new URL(`duckdb-${build}.wasm`, dist).href, build === "coi" ? script("pthread.worker") : null);
  await db.open({ path: ":memory:" });
  await db.registerFileHandle("ledger.csv", file, DuckDBDataProtocol.BROWSER_FILEREADER, true);
  const connection = await db.connect();
  if (build === "coi") await connection.query(`SET threads = ${Math.min(8, Math.max(2, Math.ceil(navigator.hardwareConcurrency / 2)))}`);
  const ask = async (query) => (await connection.query(query)).toArray();
  const count = async (where = "") => Number((await ask(`SELECT count(*) AS n FROM 'ledger.csv' ${where}`))[0].n);
  let rows;
  return {
    async read() {
      const columns = await ask("SUMMARIZE FROM 'ledger.csv'");
      return (rows = Number(columns[0].count));
    },
    count: () => count(),
    filter: () => count(`WHERE city = '${CITY}'`),
    async sort() {
      // Tamis puts the empty cells last too.
      const found = await ask(`SELECT email FROM 'ledger.csv' ORDER BY lower(email) NULLS LAST LIMIT ${SHOWN} OFFSET ${Math.floor(rows / 2)}`);
      return found.map(({ email }) => email);
    },
  };
}

async function papaparse(file) {
  const parse = (each) =>
    new Promise((resolve, error) => {
      let first = true;
      Papa.parse(file, {
        worker: false,
        skipEmptyLines: true,
        chunk({ data }) {
          for (const row of first ? data.slice(1) : data) each(row);
          first = false;
        },
        complete: resolve,
        error,
      });
    });
  const count = async (keep) => {
    let rows = 0;
    await parse((row) => (rows += keep(row) ? 1 : 0));
    return rows;
  };
  return { read: () => count(() => true), filter: () => count((row) => row[4] === CITY) };
}

const TOOLS = {
  tamis,
  duckdb: (file) => duckdb(file, "eh"),
  "duckdb-threads": (file) => duckdb(file, "coi"),
  papaparse,
};

window.begin = async (name) => {
  window.tool = await TOOLS[name](document.querySelector("input").files[0]);
  return Object.keys(tool);
};

/** @returns {Promise<{ ms: number, answer: unknown } | { error: string }>} */
window.ask = async (question) => {
  const start = performance.now();
  try {
    const answer = await tool[question]();
    return { ms: performance.now() - start, answer };
  } catch (error) {
    return { error: String(error?.message ?? error).split("\n")[0] };
  }
};
