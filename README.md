# Tamis

[Open the page](https://imtoocompedidiv.github.io/tamis/) · [Français](README.fr.md)

Drop a CSV file of several gigabytes on the page. Its first rows appear at once, and the whole file is read within seconds. You can then scroll through all of it, see what each column holds, filter, sort, clean, and export the result. The file is read by the tab, on your computer, and sent nowhere. *Tamis* is French for a sieve.

[![A ledger of 8 million orders. Above each column, its values are piled as grains on the mesh of a sieve. A search keeps 303,514 rows, whose grains are in brass.](docs/table-en.png)](https://imtoocompedidiv.github.io/tamis/)

To try it without a file, a generator writes a fictional ledger of up to 10 GB while Tamis reads it. Three public files can be opened too: the first names given in France since 1900, the airports of the world and the French postcodes.

## What it does

**Reading.** Tamis finds how the file is written: comma, semicolon, tab or vertical bar, UTF-8 or Windows-1252, names on the first line or not. When it is wrong, you correct it and the file is read again.

**Columns.** The head of each column gives its type, its range or its number of different values, and the shape of its distribution. The empty cells are those that fall through the mesh. A click opens the details, with the most frequent values and what looks odd, such as ambiguous dates, or decimal commas among decimal points.

**Filters.** The search ignores capitals and accents. A range is dragged on the drawing of a column. Everything on the page follows: the heads draw the rows that are kept in front of the others, and the bar that stands for the file shows where they are.

**Sorting.** Any column, over the whole file, by number, by date or by text.

**Cleaning.** Nine rules, from needless spaces to amounts written in the French or the English way. Tamis suggests those that the columns call for. Each one is first tried on the whole file, and tells how many cells it would change, with examples, and how many it leaves alone because they can be read in two ways. Duplicates are looked for on the columns you choose, once the rules are applied.

![A rule being tried, with the number of amounts that would change and examples before and after](docs/clean-en.png)

**Export.** The new file goes straight to the disk where the browser allows it. It comes with a journal of every cell changed and a report of what was done.

## How it works

The engine is written in Rust without any dependency, and compiled to WebAssembly with SIMD. The page is JavaScript without a framework or a bundler.

**Threads without shared memory.** Sharing memory between threads needs HTTP headers that GitHub Pages does not send. Each thread therefore has a WebAssembly module of its own, and reads its own stretches of the file, 1 to 4 MiB each.

**Quotes, from the middle of a file.** A comma or a line end between quotes separates nothing, and a thread that starts in the middle of a file cannot know whether it is between quotes. One can guess, and read again when the guess was wrong [1]. Tamis follows all the possible states at once, 64 bytes at a time, as Mytkowicz, Musuvathi and Schulte do for any automaton [2]. There are three of them. For each stretch, this gives the state at its end for each state at its start, and these tables are composed from the first stretch to the last. The states usually meet after a few hundred bytes. When they do not, the thread waits for the answer of the stretch before. No stretch is read twice. The masks of quotes come from simdjson [3].

**One pass for everything.** The index and the profile of the columns come from the same reading. Different values are counted by HyperLogLog [4] with the estimator of Ertl [5], with a standard error of 0.8 %, and the most frequent ones by the algorithm of Misra and Gries [6]. The bounds of the drawings are chosen beforehand from 32 excerpts, so that every value is then counted in its place. For values crowded near the lowest, these bounds follow the preferred numbers of ISO 3, like the openings of test sieves.

**Rows on demand.** The page never holds the file. It keeps the place of one record every 32 KiB, and reads again the rows that are on screen. Eighty million rows are taller than any element a browser accepts, so the table moves over a shorter one, an idea of [SlickGrid](https://github.com/6pac/SlickGrid).

**Sorting in passes.** Each pass over the file collects the smallest keys that are not settled yet, as many as fit in 96 MiB, and the threads merge them. Four bytes per row remain. Texts are compared by their first bytes, and further only between rows that are still equal.

**A memory budget.** Besides these 96 MiB, a table costs 4 bytes per row when it is sorted, and one bit per row for a filter and for the duplicates. The modules of six threads and of the table took 166 MB together on a file of 1 GB, after a sort and a search for duplicates. The rest is the browser itself. The measurements below give the total.

## What is checked

| Check | Against |
| --- | --- |
| Every text of up to 7 bytes made of a letter, a quote, a comma and both line ends, cut at every pair of places | the `csv` crate |
| 60,000 random files cut at random, 2,000 more cut at every byte, and [23 files](tests/corpus/corpus.json) that each have a defect found in real ones | the `csv` crate |
| The same 23 files in stretches of every size from one byte up, then 1,500 random files at each run: cells, profiles, filters, orders, rules, duplicates, exported files | Python's `csv`, and a second implementation of all the rest in Python ([`tests/reference`](tests/reference)) |
| The page at 1440 and 390 pixels: every panel, the keyboard, both kinds of export, twelve million rows from one end to the other | Chromium, Firefox, WebKit, and the current Chrome |
| Accessibility of the table and of every panel, WCAG 2.2 AA | axe, without any violation |

The random files change at each run, and a failure prints the seed that gives it again. This is how the comparison found that a search for `xy` missed the cell written `"x"y`. The measurements below found another error. Chrome 158 drops the stream of a file when only the function that reads it holds it, so a sort of 1 GB never ended. A test now sorts a large file in that browser.

## Measurements

The same questions are put to Tamis, to [DuckDB-WASM](https://github.com/duckdb/duckdb-wasm) and to [PapaParse](https://www.papaparse.com/), on the ledger of the generator. Their answers must be the same, or the script stops. Each time is the median of three runs, except at 10 GB, measured once. The memory is the highest that the process of the tab reached. The table with the i5 comes from a laptop with Chromium 145, the three others from the machines of [GitHub Actions](https://github.com/Imtoocompedidiv/tamis/actions/runs/51813090270) with Chrome 158.

<!-- bench -->

| 1 GB, 8,213,318 rows. Intel(R) Xeon(R) 6975P-C, 4 threads | Tamis | DuckDB-WASM | PapaParse |
| --- | ---: | ---: | ---: |
| Read everything and describe each column | 3.0 s, 111 MB | 9.2 s, 1,154 MB | 10.2 s, 661 MB |
| Count the rows |  | 3.1 s, 1,513 MB |  |
| Count the orders of one city | 2.0 s, 192 MB | 3.0 s, 1,513 MB | 10.3 s, 563 MB |
| Sort by e-mail address and show the middle | 6.1 s, 348 MB | 8.5 s, 2,308 MB |  |
| Two rules, duplicates removed, new file written | 18.4 s, 345 MB |  |  |

| 1 GB, 8,213,318 rows. 12th Gen Intel(R) Core(TM) i5-1235U, 12 threads | Tamis | DuckDB-WASM | PapaParse |
| --- | ---: | ---: | ---: |
| Read everything and describe each column | 2.6 s, 266 MB | 14.4 s, 1,443 MB | 14.0 s, 503 MB |
| Count the rows |  | 5.0 s, 2,274 MB |  |
| Count the orders of one city | 1.8 s, 344 MB | 4.7 s, 2,235 MB | 14.2 s, 517 MB |
| Sort by e-mail address and show the middle | 6.4 s, 589 MB | 11.8 s, 3,290 MB |  |
| Two rules, duplicates removed, new file written | 18.0 s, 671 MB |  |  |

| 2.5 GB, 20,471,898 rows. AMD EPYC 9V74 80-Core Processor, 4 threads | Tamis | DuckDB-WASM | PapaParse |
| --- | ---: | ---: | ---: |
| Read everything and describe each column | 8.0 s, 164 MB | 23.9 s, 1,855 MB | 26.2 s, 588 MB |
| Count the rows |  | 8.3 s, 3,007 MB |  |
| Count the orders of one city | 6.2 s, 230 MB | 8.5 s, 3,707 MB | 26.4 s, 445 MB |
| Sort by e-mail address and show the middle | 37.3 s, 459 MB | 21.6 s, 4,819 MB |  |
| Two rules, duplicates removed, new file written | 71.8 s, 453 MB |  |  |

| 10 GB, 81,533,577 rows. INTEL(R) XEON(R) PLATINUM 8573C, 4 threads | Tamis |
| --- | ---: |
| Read everything and describe each column | 36.2 s, 228 MB |
| Count the orders of one city | 25.5 s, 231 MB |
| Sort by e-mail address and show the middle | 547.5 s, 838 MB |

<!-- /bench -->

Tamis runs with six threads on the laptop and with two at GitHub. The two others have one. DuckDB-WASM also has a build with threads, for sites that send the headers it needs, but on the file of 1 GB it stopped with an error on the laptop and gave no answer in twenty minutes at GitHub. For the first line, PapaParse only counts the rows. Tamis has already counted them when it has read the file.

At 2.5 GB, DuckDB sorts faster than Tamis with two threads, and takes ten times more memory for it. Tamis reads the file again at each pass, so its sorts slow down faster than the file grows, up to nine minutes for 10 GB.

DuckDB is asked about the file itself, like Tamis. With the file imported in a table first, its later answers would be faster, which is not measured here. It is also a complete SQL engine, where Tamis answers a few questions known in advance.

Outside a browser, with one thread and the file in memory, the same file on another machine of GitHub gives these speeds, each the best of five.

| Rust, one thread, 1 GB | GB/s |
| --- | ---: |
| Tamis follows the quotes | 5.09 |
| Tamis finds the records | 2.23 |
| Tamis reads every cell | 1.33 |
| The `csv` crate reads every cell | 0.73 |
| Tamis describes the columns | 0.34 |

## Limits

- Files in UTF-16 are refused, with the way to convert them.
- A record of more than 16 MiB is cut on screen. The export copies it as it is, without applying the rules.
- A table has two billion rows at most.
- The guess of the delimiter is a simple one, made on the first 256 KiB. Van den Burg, Nazábal and Sutton [7] describe a better one for very irregular files.
- Reading a cell needs the file to stay where it is. If it changes or moves, the page says so and stops.
- In WebKit, a movement of the wheel on a very tall table sometimes stops early, about once every 1,400 rows.

## Run it

You need Rust 1.97 with the target `wasm32-unknown-unknown`, Node 22 and, for the comparison, Python 3.14.

```sh
npm run build && npm run serve            # http://localhost:4900/tamis/
cargo test --release                      # the engine
python tests/compare.py --rounds 300      # the same answers as Python
npm ci && npx playwright-core install chromium
npm test                                  # the page, in Chromium

cargo run --release -p tamis-cli -- generate 1000000000 bench/files/ledger.csv
cargo run --release -p tamis-cli -- bench bench/files/ledger.csv
npm ci --prefix bench && node bench/run.mjs bench/files/ledger.csv
```

| Where | What |
| --- | --- |
| `crates/engine` | quotes, records, profiles, filters, keys, rules, the generator |
| `crates/wasm`, `crates/cli` | the module of the page, the command line |
| `web/engine` | threads, stretches, sorting in passes, export |
| `web/page` | the table, the heads of the columns, the panels |
| `tests` | the corpus, the reference in Python, the page in a browser |
| `bench` | the other tools, times and memory |

## Sources

1. C. Ge, Y. Li, E. Eilebrecht, B. Chandramouli, D. Kossmann, "Speculative distributed CSV data parsing for big data analytics", *SIGMOD*, 2019. [doi](https://doi.org/10.1145/3299869.3319898)
2. T. Mytkowicz, M. Musuvathi, W. Schulte, "Data-parallel finite-state machines", *ASPLOS*, 2014. [doi](https://doi.org/10.1145/2541940.2541988)
3. G. Langdale, D. Lemire, "Parsing gigabytes of JSON per second", *The VLDB Journal* 28, 2019. [doi](https://doi.org/10.1007/s00778-019-00578-5)
4. P. Flajolet, É. Fusy, O. Gandouet, F. Meunier, "HyperLogLog: the analysis of a near-optimal cardinality estimation algorithm", *DMTCS Proceedings*, 2007. [doi](https://doi.org/10.46298/dmtcs.3545)
5. O. Ertl, "New cardinality estimation algorithms for HyperLogLog sketches", 2017. [arXiv](https://arxiv.org/abs/1702.01284)
6. J. Misra, D. Gries, "Finding repeated elements", *Science of Computer Programming* 2, 1982. [doi](https://doi.org/10.1016/0167-6423(82)90012-0)
7. G. J. J. van den Burg, A. Nazábal, C. Sutton, "Wrangling messy CSV files by detecting row and type patterns", *Data Mining and Knowledge Discovery* 33, 2019. [doi](https://doi.org/10.1007/s10618-019-00646-y)

The grammar starts from [RFC 4180](https://www.rfc-editor.org/rfc/rfc4180) and gives malformed files the meaning that Python's `csv` module gives them.

The public files are the [first names](https://www.insee.fr/fr/statistiques/8595130?sommaire=8595113) of Insee and the [postcodes](https://www.data.gouv.fr/datasets/base-officielle-des-codes-postaux) of La Poste, both under the Licence Ouverte 2.0, and the airports of [OurAirports](https://ourairports.com/data/), in the public domain. The typeface is [National Park](https://github.com/benhoepner/National-Park) by The National Park Project Authors, under the SIL Open Font License.

## Credits

Designed and written by Claude (Anthropic) on the Imtoocompedidiv account, with carte blanche from its owner. The earlier version of this repository, a small cleaning tool in React, was the owner's. The rules and their trace come from it. MIT licence.
