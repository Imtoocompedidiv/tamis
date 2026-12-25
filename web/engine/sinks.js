/**
 * Where an export goes: the file that the user chose, or a private file of the
 * site that the browser then downloads, or memory when it has neither.
 */

const FOLDER = "exports";

/**
 * @param {{ name: string, journal: boolean }} options
 * @param {FileSystemFileHandle} [handle] Chosen by the user.
 */
export async function openSinks({ name, journal }, handle) {
  const folder = await privateFolder();
  const text = handle ? await ChosenFile.open(handle) : await temporary(folder, name);
  const log = journal ? await temporary(folder, "journal.csv") : null;
  return {
    text,
    journal: log,
    /** @returns {Promise<{ bytes: number, file?: Blob, journal?: Blob }>} */
    close: async () => ({ bytes: text.written, file: await text.close(), journal: await log?.close() }),
    discard: async () => {
      await text.discard();
      await log?.discard();
    },
  };
}

/** Empties the folder left by earlier exports. Some private windows have none. */
async function privateFolder() {
  try {
    const root = await navigator.storage.getDirectory();
    await root.removeEntry(FOLDER, { recursive: true }).catch(() => {});
    return await root.getDirectoryHandle(FOLDER, { create: true });
  } catch {
    return null;
  }
}

async function temporary(folder, name) {
  try {
    const handle = await folder.getFileHandle(name, { create: true });
    return new PrivateFile(handle, await handle.createSyncAccessHandle());
  } catch {
    return new InMemory();
  }
}

class ChosenFile {
  static async open(handle) {
    return new ChosenFile(await handle.createWritable());
  }

  constructor(stream) {
    this.stream = stream;
    this.written = 0;
  }

  async write(bytes) {
    this.written += bytes.length;
    await this.stream.write(bytes);
  }

  async close() {
    await this.stream.close();
  }

  discard() {
    return this.stream.abort();
  }
}

class PrivateFile {
  constructor(handle, access) {
    this.handle = handle;
    this.access = access;
    this.written = 0;
  }

  write(bytes) {
    this.access.write(bytes, { at: this.written });
    this.written += bytes.length;
  }

  close() {
    this.access.flush();
    this.access.close();
    return this.handle.getFile();
  }

  discard() {
    this.access.close();
  }
}

class InMemory {
  parts = [];
  written = 0;

  write(bytes) {
    // The bytes may be a view on a larger buffer that will be used again.
    this.parts.push(bytes.slice());
    this.written += bytes.length;
  }

  close() {
    return new Blob(this.parts, { type: "text/csv" });
  }

  discard() {
    this.parts = [];
  }
}
