"""Compares Tamis with the reference written in Python, on the files of the
corpus and on random ones: cells, profiles, filters, orders, rules, repetitions
and exports. The files are read in stretches of a few bytes, and sorted with
room for a few keys, so that every seam of the engine is met.

    python tests/compare.py [--seed 1] [--rounds 300]
"""

import argparse
import base64
import bisect
import collections
import csv
import io
import json
import math
import pathlib
import random
import subprocess
import sys
import time

from reference.table import Table, parse
from reference.values import KINDS, NUMBERS, REMARKS, Reading, kind_of_column

HERE = pathlib.Path(__file__).parent


class Engine:
    def __init__(self):
        command = ["node", "--no-warnings", HERE / "reference/answers.mjs"]
        self.process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8")

    def ask(self, **question):
        self.process.stdin.write(json.dumps(question) + "\n")
        self.process.stdin.flush()
        # Every number of JavaScript is a double, whole or not.
        answer = json.loads(self.process.stdout.readline(), parse_int=float)
        assert "error" not in answer, answer["error"]
        return answer


def same(found, expected, what):
    if found != expected:
        raise AssertionError(f"{what}\n  Tamis:     {str(found)[:600]}\n  reference: {str(expected)[:600]}")


def compare_overview(found, expected, column):
    where = f"column {column}: "
    same(found["kind"], expected.kind, where + "kind")
    same(found["kinds"], {kind: expected.counts[kind] for kind in KINDS}, where + "kinds")
    same(found["remarks"], {remark: expected.remarks[remark] for remark in REMARKS}, where + "remarks")
    same(found["exceptions"], expected.exceptions, where + "exceptions")
    same(found["longest"], expected.longest, where + "longest")
    # The table of values is far from full in these files.
    same((found["distinct"], found["exact"]), (len(expected.values), True), where + "distinct values")
    top = sorted(expected.values.values(), reverse=True)[:12]
    same([value["seen"] for value in found["top"]], top, where + "most frequent values")
    of_numbers = found["kind"] in NUMBERS
    values = expected.numbers if of_numbers else expected.dates if found["kind"] == "date" else []
    ends = [found["lowest"] and found["lowest"]["value"], found["highest"] and found["highest"]["value"]]
    same(ends, [min(values), max(values)] if values else [None, None], where + "extremes")
    if of_numbers:
        mean = math.fsum(values) / len(values)
        close = math.isclose(found["mean"], mean, rel_tol=1e-9, abs_tol=1e-6 * max(map(abs, values)))
        assert close, f"{where}mean {found['mean']}, {mean}"
    if found["histogram"]:
        bounds = found["histogram"]["bounds"]
        tally = collections.Counter(bisect.bisect_right(bounds, value) for value in expected.numbers + expected.dates)
        same(found["histogram"]["counts"], [tally[place] for place in range(len(bounds) + 1)], where + "histogram")


def compare_step(found, table, change):
    table.want(change, [(column["decimalComma"], column["monthFirst"]) for column in found["columns"]])
    same(found["duplicates"], len(table.original) - len(table.kept), "repetitions")
    same(found["rows"], table.rows, "rows")
    same(found["places"], list(range(len(table.rows))), "places")
    expected = [[text for _, text in table.records[number]] for number in table.rows]
    same(found["cells"], expected, "cells")
    for column, (theirs, ours) in enumerate(zip(found["columns"], table.columns, strict=True)):
        compare_overview(theirs, ours, column)
    if table.wanted["conditions"]:
        for column, (theirs, ours) in enumerate(zip(found["selection"], table.selection, strict=True)):
            compare_overview(theirs, ours, column)


def names_of(table):
    """The names of the columns, of which the page keeps the first 200 bytes."""
    return [name.encode()[:200].decode(errors="ignore") for name in table.header or [""] * table.width]


def compare_export(found, table, options):
    data = base64.b64decode(found["text"])
    assert data.startswith(b"\xef\xbb\xbf") == options.get("mark", False)
    if options.get("windowsLineEnds"):
        assert data.count(b"\r\n") >= len(table.rows)
    records = [[text for _, text in record] for record in parse(data, options["delimiter"], "utf-8")]
    expected = [table.header] if table.header else []
    expected += [[text for _, text in table.records[number]] for number in table.rows]
    same(records, expected, "exported cells")
    journal = list(csv.reader(io.StringIO(base64.b64decode(found["journal"]).decode(), newline="")))
    names = names_of(table)
    shown = set(table.rows)
    changes = [
        [str(number + 1 - table.first), names[column] if column < len(names) else "", before, after]
        for number, column, before, after in table.changes
        if number in shown
    ]
    same(sorted(journal[1:] if table.header else journal), sorted(changes), "journal")


# Random files.

WORDS = ["fer", "Crible", "TAMIS", "évier", "Évreux", "L'Haÿ", "Œuvre", "straße", "東京", "a", "zz", "N/A", "null"]
AWKWARD = ["", " ", "\u00a0", "x\ny", "x\r\ny", 'say "no"', '"', '6" pipe', "a,b", "a;b", "a\tb", "a|b", "=1+1", "@x"]


def random_number(draw):
    size = draw.choice([1, 10, 1000, 10**6, 10**17])
    value = draw.randrange(size) * draw.choice([1, 1, 1, -1])
    group = lambda sign: f"{value:,}".replace(",", sign)
    cents = f"{draw.randrange(100):02}"
    return draw.choice([
        lambda: str(value), lambda: str(value), lambda: f"{value}.{cents}", lambda: f"{value},{cents}",
        lambda: group("\u202f") + f",{cents} €", lambda: group(" "), lambda: "$" + group(",") + f".{cents}",
        lambda: group("."), lambda: group("'") + ".5", lambda: f"({abs(value)}.{cents})", lambda: f"0{abs(value)}",
        lambda: f"{value}e{draw.randrange(5)}", lambda: f"CHF {value}", lambda: f"{abs(value) % 1000},{draw.randrange(1000):03}",
        lambda: f" {value} ", lambda: str(2**53 + draw.randrange(5)), lambda: f".{cents}", lambda: f"+{abs(value)}",
    ])()  # fmt: skip


def random_date(draw):
    year, month, day = draw.randrange(1950, 2060), draw.randrange(1, 14), draw.randrange(1, 33)
    name = draw.choice(["mars", "April", "déc.", "JUIN", "sept", "Sunday"])
    date = draw.choice([
        f"{year}-{month:02}-{day:02}", f"{day:02}/{month:02}/{year}", f"{month}/{day}/{year}", f"{day}.{month}.{year % 100:02}",
        f"{day} {name} {year}", f"{name} {day}, {year}", f"{day:02}-{name}-{year}", f"{year}/{month}/{day}",
    ])  # fmt: skip
    return date + draw.choice(["", "", "", " 10:30", "T23:59:60Z", " 1:05 pm", " 24:00", "T07:08:09.123+02:00", " 9h"])


def random_text(draw):
    return draw.choice([
        lambda: draw.choice(WORDS), lambda: draw.choice(AWKWARD), lambda: " ".join(draw.choices(WORDS, k=3)),
        # A column with a very long cell is sorted by its texts, piece after piece.
        lambda: "the same beginning, then " + "x" * draw.choice([draw.randrange(40), 100, 300]) + draw.choice("ab"),
        lambda: draw.choice(["Yes", "no", "vrai", "FALSE", "oui"]),
        lambda: draw.choice(["Ann@Example.org", "mailto:bo@x.fr", "<c.d@e.co.uk>", "a@b", "a..b@c.fr", "é@x.fr"]),
    ])()  # fmt: skip


def random_file(draw):
    """A file whose columns have a kind most of the time, written with care or not."""
    kinds = [draw.choice([random_number, random_number, random_date, random_text, random_text]) for _ in range(draw.randrange(1, 6))]
    pools = [[kind(draw) for _ in range(draw.choice([2, 5, 60]))] for kind in kinds]
    delimiter = draw.choice(",,;\t|")
    line_end = draw.choice(["\n", "\n", "\r\n", "\r"])
    encoding = draw.choice(["utf-8", "utf-8", "cp1252"])
    ragged = draw.random() < 0.3
    lines = []
    for number in range(draw.randrange(1, draw.choice([3, 30, 200]))):
        cells = [draw.choice(pool) if draw.random() < 0.95 else random_text(draw) for pool in pools]
        if number == 0:
            cells = [f"name {column}" for column in range(len(pools))]
        elif ragged and draw.random() < 0.1:
            cells = cells[: draw.randrange(1, 7)] + [""] * draw.randrange(3)
        lines.append(delimiter.join(write(cell, delimiter, draw) for cell in cells))
        if draw.random() < 0.02:
            lines.append("")
    if draw.random() < 0.3:
        # Quotes that nobody meant as such, alone or next to one another.
        for _ in range(draw.randrange(1, 5)):
            line = draw.randrange(len(lines))
            place = draw.randrange(len(lines[line]) + 1)
            lines[line] = lines[line][:place] + draw.choice(['"', '""']) + lines[line][place:]
    data = line_end.join(lines).encode(encoding, "replace") + draw.choice([b"", line_end.encode()])
    if encoding == "utf-8" and draw.random() < 0.2:
        data = b"\xef\xbb\xbf" + data
    return data, {"delimiter": delimiter, "encoding": "windows-1252" if encoding == "cp1252" else encoding}


def write(cell, delimiter, draw):
    needed = any(sign in cell for sign in [delimiter, "\n", "\r"]) or cell.startswith('"') or cell == ""
    if needed or draw.random() < 0.2:
        return '"' + cell.replace('"', '""') + '"'
    return cell


def random_steps(draw, data, dialect):
    """What a user could ask, one thing after the other."""
    table = Table(data, dialect)
    columns = range(table.width)
    cells = [record[column][1] for record in table.original.values() for column in columns if column < len(record)] or [""]
    some = lambda: sorted(draw.sample(columns, draw.randrange(1, table.width + 1)))
    numbers = sorted(reading.number for reading in map(Reading, cells) if reading.number is not None) or [0.0]

    def condition():
        test, operands = draw.choice([
            lambda: ("contains", [draw.choice([draw.choice(cells)[:4], "e", '"', "é", ",", "1"])]),
            lambda: ("is", [draw.choice(cells)]), lambda: ("empty", []),
            lambda: ("numbers", [draw.choice(["", repr(draw.choice(numbers))]), draw.choice(["", repr(draw.choice(numbers))])]),
            lambda: ("dates", [draw.choice(["", repr(draw.choice(numbers))]), ""]),
            lambda: ("not-of", [draw.choice(KINDS[1:])]), lambda: ("remark", [draw.choice(REMARKS[:9])]),
            lambda: ("irregular", [table.width]),
        ])()  # fmt: skip
        anywhere = test in {"contains", "is", "empty"} and draw.random() < 0.3
        return {"column": None if anywhere else draw.choice(columns), "not": draw.random() < 0.2, "test": test, "operands": operands}

    def rule():
        name = draw.choice(["spaces", "lower", "upper", "words", "blanks", "emails", "amounts", "dates", "formulas"])
        settings = {
            "blanks": ["N/A", "null"],
            "amounts": [draw.choice(["", "decimal", "grouping"]), draw.choice(["", "euro", "dollar"])],
            "dates": [draw.choice(["", "day", "month"])],
        }.get(name, [])
        return {"columns": some(), "name": name, "settings": settings}

    def change():
        return draw.choice([
            lambda: {"conditions": [condition() for _ in range(draw.randrange(3))]},
            lambda: {"sort": {"column": draw.choice(columns), "down": draw.random() < 0.5}},
            lambda: {"sort": None}, lambda: {"unique": some()}, lambda: {"unique": []},
            lambda: {"rules": [rule() for _ in range(draw.randrange(4))]},
            lambda: {"rules": [rule()], "unique": some(), "conditions": [condition()], "sort": {"column": draw.choice(columns)}},
        ])()  # fmt: skip

    return [{}] + [change() for _ in range(draw.randrange(1, 5))]


def compare(engine, draw, data, chosen, steps, stretch):
    options = {"delimiter": draw.choice(",;\t|"), "windowsLineEnds": draw.random() < 0.3, "mark": draw.random() < 0.3}
    question = {
        "base64": base64.b64encode(data).decode(),
        "chosen": chosen,
        "stretch": stretch,
        "budget": draw.choice([200, 2000, 1 << 26]),
        "hands": draw.choice([1, 3]),
        "steps": [{"want": step} for step in steps] + [{"exported": options}],
    }
    answer = engine.ask(**question)
    table = Table(data, answer["dialect"])
    same(answer["names"], names_of(table), "names")
    *shown, exported = answer["steps"]
    for step, found in zip(steps, shown, strict=True):
        compare_step(found, table, step)
    compare_export(exported, table, options)
    return answer["dialect"], len(table.original) + table.first


def check_corpus(engine, seed):
    """Files with a quirk each: how they are written is for Tamis to find."""
    corpus = json.loads((HERE / "corpus/corpus.json").read_text(encoding="utf-8"))
    for name, expected in corpus.items():
        data = (HERE / "corpus" / name).read_bytes()
        if "refusal" in expected:
            answer = engine.ask(base64=base64.b64encode(data).decode(), stretch=1 << 22, steps=[])
            same(answer, {"refusal": expected["refusal"]}, name)
            continue
        dialect = {key: expected[key] for key in ["delimiter", "encoding", "header"]}
        stretches = range(1, len(data) + 2) if len(data) < 1000 else [500, 4096, 40_000, 1 << 22]
        for stretch in stretches:
            draw = random.Random(f"{seed} {name} {stretch}")
            steps = random_steps(draw, data, dialect)
            try:
                found = compare(engine, draw, data, {}, steps, stretch)
                same(found, (dialect, expected["records"]), "dialect and number of records")
            except AssertionError as error:
                sys.exit(f"{name}, stretches of {stretch}, seed {seed}\n{json.dumps(steps, ensure_ascii=False)}\n{error}")
    print(f"{len(corpus)} files of the corpus, in stretches of every size: same answers")


def main():
    arguments = argparse.ArgumentParser()
    arguments.add_argument("--seed", type=int, default=time.time_ns() % 10**9)
    arguments.add_argument("--rounds", type=int, default=300)
    options = arguments.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    engine = Engine()
    check_corpus(engine, options.seed)
    for number in range(options.rounds):
        # Each file has its own seed, so that one failure can be replayed alone.
        seed = options.seed + number
        draw = random.Random(seed)
        data, dialect = random_file(draw)
        dialect["header"] = True
        steps = random_steps(draw, data, dialect)
        try:
            compare(engine, draw, data, dialect, steps, draw.choice([1, 2, 7, 64, 100, 1000, 1 << 22]))
        except AssertionError as error:
            sys.exit(f"--seed {seed} --rounds 1\n{data!r}\n{json.dumps(steps, ensure_ascii=False)}\n{error}")
    print(f"{options.rounds} random files, seeds {options.seed} to {options.seed + options.rounds - 1}: same answers")


if __name__ == "__main__":
    main()
