// Goes through the page in a real browser: files of every kind, the keyboard,
// filters, order, rules, both ways to export, tens of millions of rows, a phone,
// and what the page says when a file cannot be read.
//
// BROWSER is chromium (by default), firefox or webkit. BROWSER_PATH may give the
// path of its program, otherwise the one that Playwright installs is used.
import assert from "node:assert/strict";
import { appendFileSync, mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

import axe from "axe-core";
import * as playwright from "playwright-core";

import { serve } from "../scripts/serve.mjs";

const name = process.env.BROWSER ?? "chromium";
const CORPUS = new URL("corpus/", import.meta.url);
let server;
let browser;
let address;

before(async () => {
  server = await serve(0);
  address = `http://localhost:${server.address().port}/tamis/`;
  browser = await playwright[name].launch({ executablePath: process.env.BROWSER_PATH || undefined });
});

after(async () => {
  await browser?.close();
  server?.close();
});

/** Opens the page, and fails the test on any error that it lets through. */
async function visit(t, { width = 1440, height = 900, locale = "en-GB", prepare, errors = [] } = {}) {
  const context = await browser.newContext({ viewport: { width, height }, locale, acceptDownloads: true, reducedMotion: "reduce" });
  const page = await context.newPage();
  page.on("pageerror", (error) => errors.push(error.stack ?? error.message));
  page.on("console", (message) => message.type() === "error" && errors.push(message.text()));
  if (prepare) await page.addInitScript(prepare);
  t.after(async () => {
    await context.close();
    assert.deepEqual(errors, []);
  });
  await page.goto(address);
  return page;
}

/** Waits until the engine has answered everything, and the rows are there. */
async function settled(page) {
  // The page draws in the frame that follows a click.
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await page.waitForFunction(
    () => {
      const grid = document.querySelector("[role=grid]");
      const rows = document.querySelector(".row") || document.getElementById("rows").textContent.startsWith("0 ");
      return grid.getAttribute("aria-busy") === "false" && rows;
    },
    null,
    { timeout: 60_000, polling: 50 },
  );
}

const upload = (page, file, content) =>
  page.setInputFiles("#file", content === undefined ? file : { name: file, mimeType: "text/csv", buffer: Buffer.from(content) });

const rows = (page) => page.locator("#rows").innerText();
const cell = (page, row, column) => page.locator(`#cell-${row}-${column}`).innerText();
const texts = (page, column, count) => Promise.all(Array.from({ length: count }, (_, row) => cell(page, row, column)));

async function audit(page) {
  await page.evaluate(axe.source);
  const { violations } = await page.evaluate(() => axe.run(document, { runOnly: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] }));
  assert.deepEqual(
    violations.map(({ id, nodes }) => [id, nodes.slice(0, 3).map(({ html, failureSummary }) => [html, failureSummary])]),
    [],
  );
}

const PANELS = ["samples", "clean", "export", "how"];

for (const [locale, width, height] of [
  ["en-GB", 1440, 900],
  ["fr-FR", 390, 844],
]) {
  test(`the ledger, every panel and their accessibility, ${locale}, ${width} px`, async (t) => {
    const page = await visit(t, { locale, width, height });
    await settled(page);
    assert.equal(await page.locator("html").getAttribute("lang"), locale.slice(0, 2));
    assert.match(await rows(page), width > 700 ? /^[\d,]{7,9} rows$/ : /^[\d\s]{7,9} lignes$/);
    const fits = () => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth && document.documentElement.scrollHeight <= innerHeight);
    assert.ok(await fits());
    await audit(page);
    for (const panel of PANELS) {
      await page.click(`#${panel}`);
      await settled(page);
      assert.equal(await page.locator("#panel-title").evaluate((title) => title === document.activeElement), true);
      assert.ok(await fits(), panel);
      await audit(page);
      await page.keyboard.press("Escape");
      assert.equal(await page.locator(`#${panel}`).evaluate((button) => button === document.activeElement), true);
    }
    for (const column of [0, 1]) {
      await page.click(`#head-${column} .head-open`);
      await page.waitForSelector("canvas.histogram");
      await audit(page);
      await page.click("#panel-close");
    }
  });
}

test("every file of the corpus opens, or says why not", async (t) => {
  const page = await visit(t);
  await settled(page);
  const corpus = JSON.parse(readFileSync(new URL("corpus.json", CORPUS), "utf8"));
  assert.deepEqual(readdirSync(CORPUS).sort(), [...Object.keys(corpus), "corpus.json"].sort());
  for (const [file, { records, refusal, header }] of Object.entries(corpus)) {
    await upload(page, fileURLToPath(new URL(file, CORPUS)));
    if (refusal) {
      await page.locator("#problem strong", { hasText: file }).waitFor();
      assert.equal(await rows(page), "", file);
      assert.equal(await page.locator("#clean").isDisabled(), true, file);
    } else {
      await page.waitForFunction((title) => document.querySelector(".file-name dd")?.firstChild.textContent === title, file);
      await settled(page);
      assert.equal(await rows(page), `${records - (header ? 1 : 0)} rows`, file);
      assert.equal(await page.locator("#problem").isHidden(), true, file);
    }
  }
});

const ORDERS = `name;when;amount;mail
 Zoé ;03/12/2024;1 234,50 €;ZOE@Example.org
Ada;25/12/2024;12,00 €;ada@example.org
"Bob; Jr";2024-01-31;7,25 €;bob.example.org
Ada;25/12/2024;12,00 €;ada@example.org
Élie;31/01/2024;1 000,00 €;
`;

test("a cell of several lines shows where they break", async (t) => {
  const page = await visit(t);
  await settled(page);
  await upload(page, "lines.csv", 'name,note\nAda,"one\r\ntwo\nthree"\nBob,four\n');
  await page.waitForSelector("text=lines.csv");
  await settled(page);
  assert.deepEqual(await texts(page, 1, 2), ["one↵two↵three", "four"]);
});

test("filters, order, rules and duplicates change the table", async (t) => {
  const page = await visit(t);
  await settled(page);
  await upload(page, "orders.csv", ORDERS);
  await page.waitForSelector("text=orders.csv");
  await settled(page);
  assert.equal(await rows(page), "5 rows");
  assert.deepEqual(await texts(page, 0, 5), [" Zoé ", "Ada", "Bob; Jr", "Ada", "Élie"]);

  // Order: up, down, and back to the file.
  const sort = page.locator("#head-2 .head-sort");
  const amounts = ["1 234,50 €", "12,00 €", "7,25 €", "12,00 €", "1 000,00 €"];
  for (const order of [[2, 1, 3, 4, 0], [0, 4, 1, 3, 2], [0, 1, 2, 3, 4]]) {
    await sort.click();
    await settled(page);
    assert.deepEqual(await texts(page, 2, 5), order.map((row) => amounts[row]));
  }

  // The search does not mind accents nor capitals, nor being left at once.
  await page.fill("#search", "ELI");
  await page.locator("#search").blur();
  await page.waitForFunction(() => document.getElementById("rows").textContent.startsWith("1 row out of"));
  await settled(page);
  assert.equal(await cell(page, 0, 0), "Élie");
  await page.fill("#search", "");
  await page.waitForFunction(() => document.getElementById("rows").textContent === "5 rows");

  // A rule on trial changes nothing until it is applied.
  await page.click("#clean");
  const proposal = (rule) => page.locator(".proposals li", { hasText: rule }).getByRole("button");
  await proposal("Write amounts as 1234.56").click();
  await page.waitForSelector("text=5 cells would change");
  assert.equal(await cell(page, 0, 2), "1 234,50 €");
  await page.click("[data-key=apply]");
  await settled(page);
  assert.deepEqual(await texts(page, 2, 5), ["1234.50", "12.00", "7.25", "12.00", "1000.00"]);
  await proposal("Write dates as YYYY-MM-DD").click();
  await page.waitForSelector("text=4 cells would change");
  await page.click("[data-key=apply]");
  await settled(page);
  assert.deepEqual(await texts(page, 1, 5), ["2024-12-03", "2024-12-25", "2024-01-31", "2024-12-25", "2024-01-31"]);
  // This one is not proposed, since a quarter of the column is not made of them.
  await page.click("[data-key=other]");
  await page.selectOption("#choice-rule", "emails");
  for (const column of [0, 1, 2]) await page.click(`[data-key=draft-${column}]`);
  await page.waitForSelector("text=1 would stay as it is");
  await page.click("[data-key=apply]");
  await settled(page);
  assert.deepEqual(await texts(page, 3, 5), ["zoe@example.org", "ada@example.org", "bob.example.org", "ada@example.org", ""]);
  await page.click("[data-key=unique]");
  await page.waitForSelector("text=1 duplicate row is left out.");
  await settled(page);
  assert.equal(await rows(page), "4 rows out of 5");
  assert.deepEqual(await texts(page, 0, 4), [" Zoé ", "Ada", "Bob; Jr", "Élie"]);

  // The bottom of the page tells what the cell was.
  await page.click("#cell-0-2");
  assert.match(await page.locator("#cell").innerText(), /amount, row 1\s*1234\.50\s*Before\s*1 234,50 €/);

  // A value, a range, and the opposite of a filter.
  await page.click("#head-2 .head-open");
  await page.fill("#bound-from", "10");
  await page.fill("#bound-to", "1000");
  await page.click("form.range button");
  await settled(page);
  assert.deepEqual(await texts(page, 2, 2), ["12.00", "1000.00"]);
  await page.click("[data-key=invert-0]");
  await settled(page);
  assert.deepEqual(await texts(page, 2, 2), ["1234.50", "7.25"]);
  assert.equal(await rows(page), "2 rows out of 5");
});

/** What `orders.csv` becomes once cleaned, sorted by date and written. */
const CLEANED = `name,when,amount,mail\r
Bob; Jr,2024-01-31,7.25,bob.example.org\r
Élie,2024-01-31,1000.00,\r
 Zoé ,2024-12-03,1234.50,ZOE@Example.org\r
Ada,2024-12-25,12.00,ada@example.org\r
Ada,2024-12-25,12.00,ada@example.org\r
`;

async function cleanAndWrite(page) {
  await settled(page);
  await upload(page, "orders.csv", ORDERS);
  await page.waitForSelector("text=orders.csv");
  await settled(page);
  await page.click("#clean");
  for (const rule of ["Write amounts", "Write dates"]) {
    await page.locator(".proposals li", { hasText: rule }).getByRole("button").click();
    await page.waitForSelector("text=cells would change");
    await page.click("[data-key=apply]");
    await settled(page);
  }
  await page.locator("#head-1 .head-sort").click();
  await settled(page);
  await page.click("#export");
  await page.selectOption("#export-delimiter", ",");
  await page.selectOption("#export-lineEnds", "windows");
}

async function saved(page, action) {
  const [download] = await Promise.all([page.waitForEvent("download"), action()]);
  return [download.suggestedFilename(), readFileSync(await download.path(), "utf8")];
}

test("the export is downloaded where pages cannot write files", async (t) => {
  const page = await visit(t, { prepare: () => delete window.showSaveFilePicker });
  await cleanAndWrite(page);
  assert.deepEqual(await saved(page, () => page.click("[data-key=write]")), ["orders-tamis.csv", CLEANED]);
  const [, journal] = await saved(page, () => page.locator(".downloads button", { hasText: "journal" }).click());
  assert.equal(journal.split(/\r?\n/).filter(Boolean).length, 1 + 5 + 4);
  const [, report] = await saved(page, () => page.locator(".downloads button", { hasText: "report" }).click());
  const { rules, order, result, source } = JSON.parse(report);
  assert.deepEqual(rules.map(({ rule, columns, cellsChanged }) => [rule, columns, cellsChanged]), [["amounts", ["amount"], 5], ["dates", ["when"], 4]]);
  assert.deepEqual([order, result.bytes, result.rows, source.rows], [{ column: "when", descending: false }, Buffer.byteLength(CLEANED), 5, 5]);
});

test("the export goes straight to the file that was chosen", { skip: name !== "chromium" && "only Chromium has this window" }, async (t) => {
  // The window of the system is out of reach: the file is one of the browser.
  const page = await visit(t, {
    prepare: () => {
      window.showSaveFilePicker = async () => (await navigator.storage.getDirectory()).getFileHandle("chosen.csv", { create: true });
    },
  });
  const size = () => page.evaluate(async () => (await (await (await navigator.storage.getDirectory()).getFileHandle("chosen.csv")).getFile()).size);
  // The ledger is long enough for the writing to wait on the disk many times.
  await settled(page);
  const total = await rows(page);
  await page.click("#export");
  await page.click("[data-key=write]");
  const told = await page.locator(".outcome").innerText({ timeout: 60_000 });
  assert.ok(told.startsWith(`${total}, `), told);
  assert.ok((await size()) > 49e6);

  await cleanAndWrite(page);
  await page.click("[data-key=write]");
  await page.waitForSelector(".outcome");
  const written = await page.evaluate(async () => (await (await (await navigator.storage.getDirectory()).getFileHandle("chosen.csv")).getFile()).text());
  assert.equal(written, CLEANED);
});

test("the keyboard goes everywhere in the table", async (t) => {
  const page = await visit(t);
  await settled(page);
  await upload(page, "orders.csv", ORDERS);
  await page.waitForSelector("text=orders.csv");
  await settled(page);
  const grid = page.getByRole("grid");
  await grid.focus();
  const active = () => grid.getAttribute("aria-activedescendant");
  assert.equal(await active(), "head-0");
  for (const [key, expected] of [
    ["ArrowDown", "cell-0-0"],
    ["ArrowRight", "cell-0-1"],
    ["End", "cell-0-3"],
    ["Control+End", "cell-4-3"],
    ["Home", "cell-4-0"],
    ["Control+Home", "cell-0-0"],
    ["PageDown", "cell-4-0"],
    ["ArrowDown", "cell-4-0"],
    ["Control+ArrowUp", "cell-0-0"],
    ["ArrowUp", "head-0"],
  ]) {
    await page.keyboard.press(key);
    assert.equal(await active(), expected, key);
  }
  await page.keyboard.press("Enter");
  assert.equal(await page.locator("#panel-title").innerText(), "name");
  await page.keyboard.press("Escape");
  assert.equal(await grid.evaluate((element) => element === document.activeElement), true);
});

test("a cell is copied whole, even when the table shows its beginning", async (t) => {
  // The clipboard of the computer is left alone.
  const page = await visit(t, {
    prepare: () => Object.defineProperty(navigator, "clipboard", { value: { writeText: async (text) => (window.copied = text) } }),
  });
  await settled(page);
  await upload(page, fileURLToPath(new URL("long-cell.csv", CORPUS)));
  await page.locator(".file-name dd", { hasText: "long-cell.csv" }).waitFor();
  await settled(page);
  const columns = await page.locator(".head").count();
  const lengths = [];
  for (let column = 0; column < columns; column++) {
    await page.click(`#cell-0-${column}`);
    await page.keyboard.press("Control+c");
    await page.waitForFunction(() => window.copied !== undefined);
    lengths.push(await page.evaluate(() => [copied.length, delete window.copied][0]));
  }
  assert.ok(Math.max(...lengths) > 60_000, String(lengths));
});

test("twelve million rows scroll from one end to the other", async (t) => {
  const page = await visit(t);
  await settled(page);
  const count = 12_000_000;
  // Each row holds its own number. The file is dropped on the page.
  await page.evaluate((count) => {
    const parts = [];
    for (let from = 1; from <= count; from += 1_000_000) {
      const bytes = new Uint8Array(9_000_000).fill(48);
      for (let row = 0; row < 1_000_000; row++) {
        let at = row * 9 + 8;
        bytes[at] = 10;
        for (let left = from + row; left; left = Math.floor(left / 10)) bytes[--at] = 48 + (left % 10);
      }
      parts.push(bytes);
    }
    const dataTransfer = new DataTransfer();
    dataTransfer.items.add(new File(parts, "numbers.csv"));
    document.body.dispatchEvent(new DragEvent("drop", { dataTransfer, bubbles: true, cancelable: true }));
  }, count);
  await page.waitForSelector("text=numbers.csv");
  await settled(page);
  assert.equal(await rows(page), "12,000,000 rows");

  /** The rows on screen, which must follow one another and match their number. */
  const shown = async () => {
    await page.waitForTimeout(100);
    await page.waitForFunction(() => [...document.querySelectorAll(".row .cell")].every((cell) => cell.textContent));
    return page.evaluate(() => {
      const { top, bottom } = document.querySelector(".body").parentElement.getBoundingClientRect();
      const head = document.querySelector(".heads").getBoundingClientRect().bottom;
      return [...document.querySelectorAll(".row")]
        .map((row) => ({ y: row.getBoundingClientRect(), number: row.children[0].textContent, text: row.children[1].textContent }))
        .filter(({ y }) => y.bottom > Math.max(top, head) + 1 && y.top < bottom - 1)
        .sort((a, b) => a.y.top - b.y.top)
        .map(({ number, text }) => [Number(number.replaceAll(",", "")), Number(text)]);
    });
  };
  const consistent = (rows) => rows.forEach(([number, text], index) => assert.deepEqual([number, text], [rows[0][0] + index, rows[0][0] + index]));

  let on = await shown();
  consistent(on);
  assert.equal(on[0][0], 1);
  for (const row of [6_543_210, 11_999_999, 2]) {
    await page.fill("#go", String(row));
    await page.press("#go", "Enter");
    on = await shown();
    consistent(on);
    assert.ok(on.some(([number]) => number === row), String(row));
  }
  // The wheel moves by the same number of rows wherever it is.
  const grid = page.getByRole("grid");
  await grid.hover();
  // On the way from row 7,000,000 the offset of the table changes, and WebKit
  // then forgets the end of the movement.
  for (const [row, least] of [[100, 10], [7_000_500, 10], [7_000_000, 1]]) {
    await page.fill("#go", String(row));
    await page.press("#go", "Enter");
    const [[before]] = await shown();
    await page.mouse.wheel(0, 280);
    await page.waitForTimeout(400);
    on = await shown();
    consistent(on);
    const moved = on[0][0] - before;
    assert.ok(moved >= least && moved <= 10, `${moved} rows from ${row}`);
  }
  // Dragging the bar to the end shows the last row, and back the first.
  await grid.evaluate((element) => (element.scrollTop = element.scrollHeight));
  on = await shown();
  consistent(on);
  assert.equal(on.at(-1)[0], count);
  await grid.evaluate((element) => (element.scrollTop = 0));
  assert.equal((await shown())[0][0], 1);
});

// Chrome 158 stopped reading in the middle of a sort, see `web/engine/source.js`.
test("a large file on the disk is sorted, more than once", async (t) => {
  const folder = mkdtempSync(join(tmpdir(), "tamis-"));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const file = join(folder, "large.csv");
  const lines = Array.from({ length: 20_000 }, (_, line) => `${line},${(line * 7919) % 20_000} ${"sieve ".repeat(8)}\n`).join("");
  for (let part = 0; part < 100; part++) appendFileSync(file, lines);
  const page = await visit(t);
  await settled(page);
  await upload(page, file);
  await page.waitForSelector("text=large.csv");
  await settled(page);
  for (const first of ["0 sieve", "9999 sieve", "0 sieve", "0 sieve", "9999 sieve"]) {
    await page.click("#head-1 .head-sort");
    await settled(page);
    assert.ok((await cell(page, 0, 1)).startsWith(first), await cell(page, 0, 1));
  }
});

test("another file can be opened while one is read", async (t) => {
  const page = await visit(t);
  await page.waitForSelector("#plate:not([hidden])");
  await upload(page, "orders.csv", ORDERS);
  await page.waitForSelector("text=orders.csv");
  await settled(page);
  assert.equal(await rows(page), "5 rows");
  await page.click("#samples");
  await page.locator(".samples button").last().click();
  await page.waitForSelector("text=019HexaSmal.csv");
  await settled(page);
  assert.equal(await rows(page), "39,192 rows");
  assert.match(await page.locator("#plate").innerText(), /semicolons, Windows-1252/);
});

test("a dialect can be corrected, and the language changed", async (t) => {
  const page = await visit(t);
  await settled(page);
  await upload(page, "orders.csv", ORDERS);
  await page.waitForSelector("text=orders.csv");
  await settled(page);
  await page.click("[data-key=dialect]");
  await page.uncheck("[name=header]");
  await page.click("form.fields button[type=submit]");
  await page.waitForFunction(() => document.getElementById("rows").textContent === "6 rows");
  await settled(page);
  assert.equal(await cell(page, 0, 0), "name");
  assert.equal(await page.locator("#head-0 .head-name").innerText(), "Column 1");
  await page.click("[data-language=fr]");
  await settled(page);
  assert.equal(await page.locator("#head-0 .head-name").innerText(), "Colonne 1");
  assert.equal(await rows(page), "6 lignes");
});
