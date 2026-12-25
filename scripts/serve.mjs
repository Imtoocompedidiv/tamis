// Serves site/ under the path it has on GitHub Pages.
import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, normalize, sep } from "node:path";
import { fileURLToPath } from "node:url";

const SITE = fileURLToPath(new URL("../site", import.meta.url));
const BASE = "/tamis/";
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css",
  ".js": "text/javascript",
  ".mjs": "text/javascript",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".wasm": "application/wasm",
  ".woff2": "font/woff2",
};

/**
 * @param {number} port
 * @param {{ folder?: string, headers?: object }} [options] Another folder,
 *   served under /files/, and headers for every answer.
 */
export function serve(port, { folder, headers } = {}) {
  const server = createServer((request, response) => {
    const { pathname } = new URL(request.url, "http://localhost");
    const [base, root] = folder && pathname.startsWith("/files/") ? ["/files/", folder] : [BASE, SITE];
    if (!pathname.startsWith(base)) {
      response.writeHead(302, { location: BASE }).end();
      return;
    }
    const path = normalize(join(root, decodeURIComponent(pathname.slice(base.length)) || "index.html"));
    if (!path.startsWith(root + sep) || !existsSync(path) || !statSync(path).isFile()) {
      response.writeHead(404).end();
      return;
    }
    response.writeHead(200, { ...headers, "content-type": TYPES[extname(path)] ?? "application/octet-stream" });
    createReadStream(path).pipe(response);
  });
  return new Promise((resolve) => server.listen(port, "127.0.0.1", () => resolve(server)));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const port = Number(process.env.PORT ?? 4900);
  await serve(port);
  console.log(`http://localhost:${port}${BASE}`);
}
