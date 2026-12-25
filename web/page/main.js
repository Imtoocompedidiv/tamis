/** Puts the page together. */

import { cleaningPanel } from "./cleaning.js";
import { columnPanel } from "./column.js";
import { button, el, refill } from "./dom.js";
import { Exporter } from "./exporting.js";
import { Filters } from "./filters.js";
import * as format from "./format.js";
import { Grid, textOf } from "./grid.js";
import { howPanel } from "./how.js";
import { Mesh } from "./mesh.js";
import { firstSize, openLedger, samplesPanel } from "./samples.js";
import { Session } from "./session.js";
import { language, setLanguage, words } from "./words.js";

const $ = (id) => document.getElementById(id);

const session = new Session(changed);
const exporter = new Exporter(session);
const filters = new Filters(session);
const mesh = new Mesh(session, async (stretch) => grid.goTo(await session.engine.placeOfStretch(stretch)));
const grid = new Grid(session, { act, onCell: showCell, onPlace: (stretch) => mesh.show(stretch) });

/** Panel that is open: its name, and the column it is about. */
let panel = null;
let figures = null;
/** Element that opened the panel, which gets the focus back. */
let opener = null;

// The page is drawn at most once per frame, whatever happens in between.
let scheduled = false;
function changed() {
  if (scheduled) return;
  scheduled = true;
  requestAnimationFrame(() => {
    scheduled = false;
    draw();
  });
}

function draw() {
  const { file } = session;
  if (file !== draw.file) {
    draw.file = file;
    exporter.forget();
    if (panel && panel.name !== "how") closePanel();
    if (!file) showCell(null);
  }
  drawPlate();
  filters.update();
  mesh.update();
  grid.update();
  drawStatus();
  drawPanel();
  const { problem } = session;
  $("problem").hidden = !problem;
  if (problem) {
    const { refusals, failures } = words();
    refill($("problem"), problem.name && el("strong", {}, problem.name), ` ${problem.refusal ? refusals[problem.refusal] : failures[problem.failure]}`);
  }
}

/** The plate of the sieve: what is known of the file. */
function drawPlate() {
  const text = words();
  const { file, records, firstPass, threads } = session;
  const field = (name, value, more) => el("div", {}, el("dt", {}, name), el("dd", {}, value, more));
  $("plate").hidden = !file;
  if (!file) return;
  const { dialect } = file;
  refill(
    $("plate"),
    el("div.file-name", {}, el("dt.visually-hidden", {}, text.source), el("dd", {}, file.name, file.fictional && el("span.tag", {}, text.fictional), file.publisher && el("a.tag", { href: file.publisher.link }, file.publisher.name))),
    field(text.fileSize, format.size(file.size)),
    field(text.rows, format.count(records)),
    field(text.columnsCount, format.count(file.width)),
    field(text.written, button(`${text.delimiters[dialect.delimiter]}, ${text.encodings[dialect.encoding]}`, (event) => openPanel("dialect", event), { className: "plain", "data-key": "dialect" })),
    firstPass && field(text.speed, speedOf(firstPass, threads)),
  );
}

function speedOf(pass, threads) {
  const time = format.duration(pass.ms);
  const rate = session.rateOf(pass);
  return rate ? words().speedText(time, format.size(rate), threads) : time;
}

function drawStatus() {
  const text = words();
  const { file, rows, records, step } = session;
  $("rows").textContent = !file ? "" : rows === records ? text.allRows(format.count(rows)) : text.shownRows(format.count(rows), format.count(records));
  $("step").textContent = step ? `${text.steps[step.name]} ${format.share(step.share, 1)}` : "";
  $("progress").style.transform = `scaleX(${step ? step.share : 0})`;
  for (const name of ["clean", "export", "go"]) $(name).disabled = !file;
}

/** The active cell in full, with what it was before the rules. */
function showCell(shown) {
  const { cellAt, before, emptyCell, shortened } = words();
  const line = $("cell");
  if (!shown) {
    line.replaceChildren();
    return;
  }
  const { column, row, cell } = shown;
  const text = textOf(cell);
  refill(
    line,
    el("span.where", {}, cellAt(session.nameOf(column), format.count(row))),
    text ? el("span.exact", {}, text) : el("i", {}, emptyCell),
    cell?.was !== undefined && [el("span.where", {}, before), el("span.exact.was", {}, cell.was)],
    typeof cell === "object" && cell.length && el("span.where", {}, shortened(format.count(cell.length))),
  );
}

function act(action, column) {
  if (action === "sort") session.sortBy(column);
  else openPanel("column", null, column);
}

// Panels.

function openPanel(name, event, column) {
  opener = event?.currentTarget ?? grid.element;
  if (session.wanted.draft && name !== "clean") session.want({ draft: null });
  panel = { name, column };
  if (name === "how" && session.file) {
    figures = null;
    session.engine.figures().then((known) => {
      figures = known;
      changed();
    });
  }
  drawPanel();
  $("panel-content").scrollTop = 0;
  $("panel").querySelector("h2").focus({ preventScroll: true });
  // The panel takes room from the table.
  if (name === "column") grid.revealColumn(column);
  mark();
}

function closePanel() {
  if (session.wanted.draft) session.want({ draft: null });
  panel = null;
  $("panel").hidden = true;
  mark();
  opener?.focus({ preventScroll: true });
}

const mark = () => {
  for (const name of ["samples", "clean", "export", "how"]) $(name).setAttribute("aria-expanded", String(panel?.name === name));
};

function drawPanel() {
  if (!panel) return;
  const text = words();
  const { name, column } = panel;
  if (!session.file && ["column", "clean", "export", "dialect"].includes(name)) return;
  const [title, content] = {
    samples: () => [text.examples, samplesPanel(session, run)],
    column: () => [session.nameOf(column), columnPanel(session, column)],
    clean: () => [text.cleanTitle, cleaningPanel(session, (column) => grid.revealColumn(column))],
    export: () => [text.exportTitle, exporter.panel()],
    dialect: () => [text.written, dialectPanel()],
    how: () => [text.how, howPanel(session, figures)],
  }[name]();
  $("panel").hidden = false;
  $("panel-title").textContent = title;
  // A field being filled in is not taken away from under the keyboard.
  const typing = name === "column" && $("panel-content").contains(document.activeElement) && document.activeElement.matches("input[type=text]");
  if (typing && panel.drawn === session.columns) return;
  panel.drawn = session.columns;
  refill($("panel-content"), content);
}

/** Runs something that opens a file, and says if it cannot. */
async function run(open) {
  if (panel) closePanel();
  try {
    await open();
  } catch (error) {
    console.error(error);
    session.problem = { failure: "network" };
    changed();
  }
}

function dialectPanel() {
  const text = words();
  const { file } = session;
  const { delimiter, encoding, header } = file.dialect;
  const select = (name, label, options, value) =>
    el("p.field", {}, el("label", { htmlFor: name }, label), el("select", { id: name, name }, Object.entries(options).map(([key, title]) => el("option", { value: key, selected: key === value }, title))));
  const submit = (event) => {
    event.preventDefault();
    const { elements } = event.currentTarget;
    const chosen = { delimiter: elements.delimiter.value, encoding: elements.encoding.value, header: elements.header.checked };
    const { source, name, fictional, publisher } = file;
    run(() => session.open(source, { name, fictional, publisher }, chosen));
  };
  return el(
    "form.fields",
    { onsubmit: submit },
    el("p.note", {}, text.dialectText),
    select("delimiter", text.delimiter, text.delimiters, delimiter),
    select("encoding", text.encoding, text.encodings, encoding),
    el("label.tick", {}, el("input", { type: "checkbox", name: "header", checked: header }), text.header),
    el("div.actions", {}, el("button.main", { type: "submit" }, text.readAgain)),
  );
}

// Files.

const openFile = (file) => run(() => session.open({ file }, { name: file.name }));

function listen() {
  $("choose").addEventListener("click", () => $("file").click());
  $("file").addEventListener("change", ({ target }) => {
    if (target.files[0]) openFile(target.files[0]);
    target.value = "";
  });
  const carriesFile = (event) => event.dataTransfer?.types.includes("Files");
  addEventListener("dragover", (event) => {
    if (!carriesFile(event)) return;
    event.preventDefault();
    $("drop").hidden = false;
  });
  addEventListener("dragleave", (event) => event.relatedTarget === null && ($("drop").hidden = true));
  addEventListener("drop", (event) => {
    if (!carriesFile(event)) return;
    event.preventDefault();
    $("drop").hidden = true;
    const [file] = event.dataTransfer.files;
    if (file) openFile(file);
  });

  for (const name of ["samples", "clean", "export", "how"]) {
    $(name).addEventListener("click", (event) => (panel?.name === name ? closePanel() : openPanel(name, event)));
  }
  $("panel-close").addEventListener("click", closePanel);
  addEventListener("keydown", ({ key }) => key === "Escape" && panel && closePanel());

  $("go-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const row = Number($("go").value.replaceAll(/\D/g, ""));
    if (!row || !session.rows) return;
    const record = Math.min(row, session.records) - (session.file.dialect.header ? 0 : 1);
    grid.goTo(await session.engine.placeOf(record));
  });
  for (const link of document.querySelectorAll("[data-language]")) {
    link.addEventListener("click", () => speak(link.dataset.language));
  }
}

function speak(name) {
  setLanguage(name);
  const text = words();
  document.title = text.title;
  for (const element of document.querySelectorAll("[data-text]")) element.textContent = text[element.dataset.text];
  for (const element of document.querySelectorAll("[data-label]")) element.setAttribute("aria-label", text[element.dataset.label]);
  document.querySelector("meta[name=description]").content = text.description;
  for (const link of document.querySelectorAll("[data-language]")) link.setAttribute("aria-pressed", String(link.dataset.language === language()));
  changed();
}

$("tools").append(filters.element);
$("mesh").append(mesh.element);
$("table").append(grid.element, grid.empty);
listen();
speak(navigator.languages?.some((name) => name.startsWith("fr")) ? "fr" : "en");
try {
  await session.start();
  await openLedger(session, firstSize());
} catch (error) {
  console.error(error);
  session.problem = { failure: "engine" };
  changed();
}
