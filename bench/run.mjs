/**
 * Times Tamis and other tools in a browser, on the same file, and watches the
 * memory of the tab. The file is the ledger of the generator:
 *
 *     cargo run --release --package tamis-cli -- generate 1000000000 bench/files/ledger.csv
 *     npm run build && npm ci --prefix bench
 *     node bench/run.mjs bench/files/ledger.csv [--runs 3] [--tools tamis,duckdb] [--questions read,sort] [--write name]
 *
 * BROWSER_PATH may give the path of a Chromium. `--write` keeps the results in
 * bench/results, and `node bench/report.mjs` puts them in the README files.
 */
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs";
import { cpus, tmpdir, totalmem } from "node:os";
import { dirname, join, resolve } from "node:path";
import { setTimeout } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import { chromium } from "playwright-core";

import { serve } from "../scripts/serve.mjs";
import { watch } from "./memory.mjs";

const QUESTIONS = ["read", "count", "filter", "sort", "clean"];
const TOOLS = ["tamis", "duckdb", "duckdb-threads", "papaparse"];
/** Without an answer after this long, a tool is stopped. */
const PATIENCE = 20 * 60_000;

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    runs: { type: "string", default: "3" },
    tools: { type: "string", default: TOOLS.join() },
    questions: { type: "string", default: QUESTIONS.join() },
    write: { type: "string" },
  },
});
const [file] = positionals;
const folder = dirname(fileURLToPath(import.meta.url));
const plain = await serve(0, { folder });
// Threads that share their memory need these headers, which GitHub Pages does not send.
const isolated = await serve(0, {
  folder,
  headers: { "cross-origin-opener-policy": "same-origin", "cross-origin-embedder-policy": "require-corp" },
});

async function attempt(tool) {
  const { browser, close } = await openBrowser();
  let memory;
  try {
    const page = await browser.contexts()[0].newPage();
    page.setDefaultTimeout(PATIENCE);
    const server = tool === "duckdb-threads" ? isolated : plain;
    await page.goto(`http://localhost:${server.address().port}/files/page.html`);
    await page.waitForFunction(() => window.begin);
    memory = watch(await processOf(browser, page));
    await memory.first;
    await giveFile(page);
    const dead = page.waitForEvent("crash", { timeout: 0 }).then(() => ({ error: "the tab ran out of memory" }), () => new Promise(() => {}));
    const patiently = (work) =>
      Promise.race([work, dead, setTimeout(PATIENCE, { error: "no answer after twenty minutes" }, { ref: false })]).catch(({ message }) => ({ error: message }));
    const answers = {};
    const questions = await patiently(page.evaluate((name) => begin(name), tool));
    if (questions.error) return { read: { ...questions, peak: memory.take() } };
    for (const question of values.questions.split(",").filter((name) => questions.includes(name))) {
      memory.take();
      const answer = await patiently(page.evaluate((name) => ask(name), question));
      answers[question] = { ...answer, peak: memory.take() };
      console.log(tool, question, answer.error ?? `${Math.round(answer.ms)} ms`, `${Math.round(answers[question].peak / 1e6)} MB`);
      if (answer.error) break;
    }
    return answers;
  } finally {
    memory?.stop();
    await close();
  }
}

/**
 * A browser with a new profile. Those that Playwright opens by itself are
 * private windows, whose files stay in memory instead of going to the disk.
 */
async function openBrowser() {
  const profile = mkdtempSync(join(tmpdir(), "tamis-bench-"));
  const program = process.env.BROWSER_PATH ?? chromium.executablePath();
  const child = spawn(program, ["--headless=new", "--no-first-run", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank"]);
  const address = await new Promise((found, reject) => {
    child.on("error", reject);
    child.stderr.on("data", (data) => {
      const line = /listening on (ws:\S+)/.exec(data);
      if (line) found(line[1]);
    });
  });
  const browser = await chromium.connectOverCDP(address);
  const close = async () => {
    const gone = once(child, "exit");
    child.kill("SIGKILL");
    await gone;
    // Its other processes may still be writing there.
    for (let tries = 20; ; tries--) {
      try {
        rmSync(profile, { recursive: true, force: true });
        return;
      } catch (error) {
        if (tries === 0) throw error;
        await setTimeout(500);
      }
    }
  };
  return { browser, close };
}

/** The path of the file, not its content, which Playwright limits to 50 MB. */
async function giveFile(page) {
  const session = await page.context().newCDPSession(page);
  const { root } = await session.send("DOM.getDocument");
  const { nodeId } = await session.send("DOM.querySelector", { nodeId: root.nodeId, selector: "input" });
  await session.send("DOM.setFileInputFiles", { nodeId, files: [resolve(file)] });
}

/** The process that draws the page, and holds the memory of its workers. */
async function processOf(browser, page) {
  const session = await browser.newBrowserCDPSession();
  // It works for a moment, so that the time it has used tells it from the others.
  const { processInfo: before } = await session.send("SystemInfo.getProcessInfo");
  await page.evaluate(() => {
    for (const end = performance.now() + 300; performance.now() < end; );
  });
  const { processInfo: after } = await session.send("SystemInfo.getProcessInfo");
  const spent = ({ id, cpuTime }) => cpuTime - (before.find((other) => other.id === id)?.cpuTime ?? 0);
  return after.filter(({ type }) => type === "renderer").sort((a, b) => spent(b) - spent(a))[0].id;
}

/** Fails if two tools do not give the same answer. */
function agree(results) {
  const told = (answer) => (Array.isArray(answer) ? answer.map((text) => text.trim().toLowerCase()).join("\n") : String(answer));
  for (const question of QUESTIONS) {
    const answers = results.flatMap(([tool, runs]) => runs.filter((run) => run[question]?.ms).map((run) => [tool, told(run[question].answer)]));
    const other = answers.find(([, answer]) => answer !== answers[0][1]);
    if (other) throw new Error(`${question}: ${answers[0].join(" says ")}\n${other.join(" says ")}`);
  }
}

const median = (numbers) => numbers.sort((a, b) => a - b)[numbers.length >> 1];

const results = [];
for (const tool of values.tools.split(",")) {
  const runs = [];
  const failed = () => runs.some((run) => Object.values(run).some(({ error }) => error));
  while (runs.length < Number(values.runs) && !failed()) runs.push(await attempt(tool));
  results.push([tool, runs]);
}
plain.close();
isolated.close();
agree(results);

const report = {
  machine: { processor: cpus()[0].model.trim(), threads: cpus().length, memory: totalmem(), system: process.platform },
  file: { bytes: statSync(file).size, rows: results[0][1][0].read.answer },
  runs: Number(values.runs),
  tools: Object.fromEntries(
    results.map(([tool, runs]) => [
      tool,
      Object.fromEntries(
        QUESTIONS.filter((question) => runs[0][question]).map((question) => {
          const answers = runs.flatMap((run) => run[question] ?? []);
          const { error } = answers.find((answer) => answer.error) ?? {};
          const peak = Math.max(...answers.map((answer) => answer.peak));
          return [question, error ? { error, peak } : { ms: Math.round(median(answers.map(({ ms }) => ms))), peak }];
        }),
      ),
    ]),
  ),
};
console.log(JSON.stringify(report, null, 2));
if (values.write) writeFileSync(new URL(`results/${values.write}.json`, import.meta.url), `${JSON.stringify(report, null, 2)}\n`);
