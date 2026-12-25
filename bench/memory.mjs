/**
 * Memory of a process, looked at many times a second: what it has for itself,
 * without the files that the system keeps in memory.
 */
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";

const EVERY = 50;

/** @param {number} pid */
export function watch(pid) {
  let [last, peak] = [0, 0];
  let ready;
  const first = new Promise((resolve) => (ready = resolve));
  const heard = (bytes) => {
    ready();
    last = bytes;
    peak = Math.max(peak, bytes);
  };
  const stop = process.platform === "win32" ? watchWindows(pid, heard) : watchLinux(pid, heard);
  return {
    /** The first figure takes a second to come on Windows. */
    first,
    stop,
    /** Highest value since the last call. */
    take() {
      const taken = Math.max(peak, last);
      peak = last;
      return taken;
    },
  };
}

function watchLinux(pid, heard) {
  const timer = setInterval(() => {
    const status = readFileSync(`/proc/${pid}/status`, "utf8");
    heard(Number(/^RssAnon:\s+(\d+)/m.exec(status)[1]) * 1024);
  }, EVERY);
  return () => clearInterval(timer);
}

function watchWindows(pid, heard) {
  const script = `while ($true) { [Console]::WriteLine((Get-Process -Id ${pid} -ErrorAction Stop).PrivateMemorySize64); Start-Sleep -Milliseconds ${EVERY} }`;
  const probe = spawn("powershell.exe", ["-NoProfile", "-Command", script], { stdio: ["ignore", "pipe", "ignore"] });
  probe.stdout.on("data", (data) => String(data).split(/\s+/).filter(Boolean).map(Number).forEach(heard));
  return () => probe.kill();
}
