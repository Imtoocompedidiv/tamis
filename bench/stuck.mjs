// Temporary: where do the threads stand when a sort does not end?
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { cpus, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { serve } from "../scripts/serve.mjs";

const patch = (name, pairs) => {
  const url = new URL(`../site/engine/${name}`, import.meta.url);
  let text = readFileSync(url, "utf8");
  for (const [before, after] of pairs) {
    if (!text.includes(before)) throw new Error(`${name}: ${before}`);
    text = text.replace(before, () => after);
  }
  writeFileSync(url, text);
};
patch("port.js", [
  ["this.last = 0;", "this.last = 0; (self.callers ??= []).push(this);"],
  ["this.waiting.set(id, { resolve, reject })", "this.waiting.set(id, { resolve, reject, method })"],
  ["const value = await methods", "(self.work ??= new Map()).set(id, method); const value = await methods"],
  ["self.postMessage({ id, value }, buffersOf(value));", "self.postMessage({ id, value }, buffersOf(value)); self.work.delete(id);"],
]);
patch("source.js", [
  ["const address = place();", "const address = place(); self.reading = { offset, length, at: 0, buffer: buffer.byteLength };"],
  ["at += value.length;", "at += value.length; self.reading = { offset, length, at, value: value.length, buffer: buffer.byteLength, back: value.buffer.byteLength };"],
  ["await stream.cancel();", "self.reading.cancelling = true; await stream.cancel(); self.reading.done = true;"],
]);
patch("crew.js", [["let next = 0;", "let next = 0; self.sharing = { count, given: () => next, toJSON: () => ({ count, next, failure: String(failure?.error) }) };"]]);

const file = resolve(process.argv[2]);
const server = await serve(0, { folder: dirname(fileURLToPath(import.meta.url)) });
const child = spawn(process.env.BROWSER_PATH, ["--headless=new", "--no-first-run", "--remote-debugging-port=0", `--user-data-dir=${mkdtempSync(join(tmpdir(), "stuck-"))}`, "about:blank"]);
const address = await new Promise((found) => child.stderr.on("data", (data) => {
  const line = /listening on (ws:\S+)/.exec(data);
  if (line) found(line[1]);
}));
const socket = new WebSocket(address);
await new Promise((done) => (socket.onopen = done));
let last = 0;
const waiting = new Map();
const threads = new Map();
const send = (method, params = {}, sessionId) => new Promise((done) => {
  waiting.set(++last, done);
  socket.send(JSON.stringify({ id: last, method, params, sessionId }));
});
socket.onmessage = async ({ data }) => {
  const { id, result, error, method, params, sessionId } = JSON.parse(data);
  if (id) return waiting.get(id)?.(result ?? { error });
  if (method === "Target.attachedToTarget") {
    threads.set(params.sessionId, params.targetInfo.url.split("/").pop());
    await send("Runtime.enable", {}, params.sessionId);
    await send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, params.sessionId);
  }
  if (method === "Runtime.consoleAPICalled") console.log("console", ...params.args.map(({ value }) => value));
  if (method === "Runtime.exceptionThrown") console.log("exception", threads.get(sessionId), JSON.stringify(params.exceptionDetails).slice(0, 600));
  if (method === "Debugger.paused") console.log("paused", threads.get(sessionId), params.callFrames.map(({ functionName, location, url }) => `${functionName}@${url.split("/").pop()}:${location.lineNumber + 1}:${location.columnNumber}`).join(" < "));
};
console.log(cpus().length, "cores", (await send("Browser.getVersion")).product);
const { targetId } = await send("Target.createTarget", { url: `http://localhost:${server.address().port}/files/page.html` });
const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
threads.set(sessionId, "page");
await send("Runtime.enable", {}, sessionId);
await send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, sessionId);
const run = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }, sessionId)).result?.value;
while (!(await run("Boolean(window.begin)"))) await new Promise((done) => setTimeout(done, 100));
const { root } = await send("DOM.getDocument", {}, sessionId);
const { nodeId } = await send("DOM.querySelector", { nodeId: root.nodeId, selector: "input" }, sessionId);
await send("DOM.setFileInputFiles", { nodeId, files: [file] }, sessionId);
await run(`(async () => {
  const { startEngine } = await import("/tamis/engine/client.js");
  let shown = 0;
  window.engine = await startEngine((event) => {
    if (event.type === "progress" && performance.now() - shown > 1000) { shown = performance.now(); console.log(event.step, event.share); }
  });
  window.opened = await engine.open({ file: document.querySelector("input").files[0] });
  await engine.want({});
  console.log("read");
})()`);
run(`engine.want({ sort: { column: opened.names.indexOf("email") } }).then(() => console.log("sorted"), (error) => console.log("failed", String(error)))`);
for (const wait of [25, 10]) {
  await new Promise((done) => setTimeout(done, wait * 1000));
  console.log("after", wait, "more seconds");
  for (const [session, name] of threads) {
    const expression = `JSON.stringify({
      calls: (self.callers ?? []).map(({ waiting }) => [...waiting.values()].map(({ method }) => method)),
      work: [...(self.work ?? new Map()).values()], reading: self.reading, sharing: self.sharing })`;
    console.log("state", name, (await send("Runtime.evaluate", { expression, returnByValue: true }, session)).result?.value);
  }
}
child.kill();
process.exit(0);
