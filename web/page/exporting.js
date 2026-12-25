/** Writes the table to the disk, with a report of everything that was done. */

import { button, el } from "./dom.js";
import * as format from "./format.js";
import { words } from "./words.js";

export class Exporter {
  constructor(session) {
    this.session = session;
    this.options = { delimiter: null, windowsLineEnds: false, mark: false, journal: true };
    this.result = null;
  }

  /** A result belongs to the state it was written from. */
  forget() {
    this.result = null;
  }

  panel() {
    const text = words();
    const { session, options } = this;
    const { dialect } = session.file;
    const set = (part) => {
      Object.assign(options, part);
      session.onChange();
    };
    const tick = (name, label) =>
      el("label.tick", {}, el("input", { type: "checkbox", checked: options[name], "data-key": name, onchange: ({ target }) => set({ [name]: target.checked }) }), label);
    const pick = (name, label, choices, value, onChange) => {
      const select = el(
        "select",
        { id: `export-${name}`, "data-key": name, onchange: () => onChange(select.value) },
        choices.map(([key, title]) => el("option", { value: key, selected: key === value }, title)),
      );
      return el("p.field", {}, el("label", { htmlFor: `export-${name}` }, label), select);
    };
    const writing = session.step?.name === "export";
    return [
      el("p", {}, text.exportText(format.count(session.rows))),
      el(
        "div.fields",
        {},
        pick("delimiter", text.delimiter, Object.entries(text.delimiters), options.delimiter ?? dialect.delimiter, (delimiter) => set({ delimiter })),
        pick("lineEnds", text.lineEnds, Object.entries(text.lineEndNames), options.windowsLineEnds ? "windows" : "unix", (value) => set({ windowsLineEnds: value === "windows" })),
        tick("mark", text.mark),
        tick("journal", text.journal),
      ),
      el(
        "div.actions",
        {},
        writing || this.starting
          ? button(text.stop, () => session.engine.cancelExport(), { "data-key": "stop" })
          : button(text.write, () => this.write(), { className: "main", "data-key": "write", disabled: !session.reading }),
      ),
      this.result && this.outcome(this.result),
    ];
  }

  async write() {
    const { session, options } = this;
    const { file, wanted } = session;
    const name = `${file.name.replace(/\.[^.]+$/, "")}-tamis.csv`;
    let handle;
    if (window.showSaveFilePicker) {
      try {
        handle = await showSaveFilePicker({ suggestedName: name, types: [{ accept: { "text/csv": [".csv"] } }] });
      } catch {
        // The user closed the window.
        return;
      }
    }
    this.result = null;
    this.starting = true;
    session.onChange();
    const start = performance.now();
    const names = file.names.map((_, column) => session.nameOf(column));
    const asked = { ...options, delimiter: options.delimiter ?? file.dialect.delimiter, name, names };
    const rows = session.rows;
    try {
      const done = await session.engine.export(asked, handle);
      if (!done.cancelled) {
        const ms = performance.now() - start;
        this.result = { ...done, ms, rows, name, report: reportOf(session, wanted, asked, done, rows) };
        if (done.file) save(done.file, name);
      }
    } catch (error) {
      console.error(error);
      this.result = { failed: true };
    }
    this.starting = false;
    session.step = null;
    session.onChange();
  }

  outcome(result) {
    const text = words();
    if (result.failed) return el("p", { role: "alert" }, text.exportFailed);
    const { rows, bytes, ms, file, journal, copied, name, report } = result;
    const line = (label, blob, as) => el("li", {}, button(label, () => save(blob, as), { "data-key": as }));
    return el(
      "div.outcome",
      { role: "status" },
      el("p", {}, text.exported(format.count(rows), format.size(bytes), format.duration(ms))),
      copied > 0 && el("p", {}, text.exportCopied(format.count(copied))),
      el(
        "ul.downloads",
        {},
        file && line(text.download, file, name),
        journal && line(text.downloadJournal(format.size(journal.size)), journal, name.replace(/\.csv$/, "-journal.csv")),
        line(text.downloadReport, new Blob([JSON.stringify(report, null, 2)], { type: "application/json" }), name.replace(/\.csv$/, "-report.json")),
      ),
    );
  }
}

/** What was done to the file, for whoever receives the new one. */
function reportOf({ file, records, duplicates }, wanted, options, done, rows) {
  const names = (columns) => columns.map((column) => options.names[column]);
  return {
    tool: "Tamis, https://github.com/Imtoocompedidiv/tamis",
    written: new Date().toISOString(),
    source: { name: file.name, bytes: file.size, rows: records, ...file.dialect },
    rules: wanted.rules.map(({ name, columns, settings }, index) => ({
      rule: name,
      columns: names(columns),
      settings,
      cellsChanged: done.rules[index].changed,
      cellsLeftBecauseUnreadable: done.rules[index].unreadable,
      examples: done.rules[index].examples.map(({ before, after }) => ({ before, after })),
    })),
    duplicates: wanted.unique.length ? { comparedColumns: names(wanted.unique), rowsRemoved: duplicates } : null,
    filters: wanted.conditions.map(({ column, not, test, operands }) => ({
      column: column === null ? "any" : options.names[column],
      test,
      operands,
      inverted: Boolean(not),
    })),
    order: wanted.sort ? { column: options.names[wanted.sort.column], descending: Boolean(wanted.sort.down) } : "as in the source",
    result: { name: options.name, bytes: done.bytes, rows, delimiter: options.delimiter, lineEnds: options.windowsLineEnds ? "CRLF" : "LF", encoding: "utf-8" },
  };
}

function save(blob, name) {
  const link = el("a", { href: URL.createObjectURL(blob), download: name });
  link.click();
  // The browser needs the address until it has started to copy.
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}
