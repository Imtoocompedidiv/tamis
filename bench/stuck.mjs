// Temporary: where do the threads stand when a sort does not end?
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync } from "node:fs";
import { cpus, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { serve } from "../scripts/serve.mjs";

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
const used = () => [...readFileSync(`/proc/loadavg`, "utf8")].join("").trim();
run(`engine.want({ sort: { column: opened.names.indexOf("email") } }).then(() => console.log("sorted"), (error) => console.log("failed", String(error)))`);
for (const wait of [15, 15, 30]) {
  await new Promise((done) => setTimeout(done, wait * 1000));
  console.log("after", wait, "more seconds, load", used());
  for (const [session] of threads) {
    await send("Debugger.enable", {}, session);
    send("Debugger.pause", {}, session);
  }
  await new Promise((done) => setTimeout(done, 3000));
  for (const [session] of threads) send("Debugger.resume", {}, session);
}
child.kill();
process.exit(0);
