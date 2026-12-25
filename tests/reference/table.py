"""The table that Tamis should show, computed in the most direct way: the whole
file in memory, one list per record, `csv` to read it and `sorted` to sort it.
"""

import collections
import csv
import io
import sys

from . import values

csv.field_size_limit(sys.maxsize)

CP1252 = {byte: bytes([byte]).decode("cp1252", "replace").replace("\ufffd", chr(byte)) for byte in range(256)}


def decode_1252(data):
    return "".join(CP1252[byte] for byte in data)


def parse(data, delimiter, encoding):
    """Records of a file, with the bytes of each cell and its text."""
    # One character per byte, so that `csv` cannot stumble on the encoding.
    text = data.removeprefix(b"\xef\xbb\xbf").decode("latin-1")
    rows = csv.reader(io.StringIO(text, newline=""), delimiter=delimiter)
    records = [[cell.encode("latin-1") for cell in row] for row in rows if row]
    return [[(cell, decode(cell, encoding)) for cell in record] for record in records]


def decode(cell, encoding):
    if encoding == "utf-8":
        try:
            return cell.decode()
        except UnicodeDecodeError:
            pass
    return decode_1252(cell)


class Overview:
    def __init__(self, cells, encoding, decimal, month_first):
        """`cells` holds the bytes and the text of each cell of a column."""
        self.counts = collections.Counter()
        self.remarks = collections.Counter()
        self.values = collections.Counter()
        self.numbers, self.dates = [], []
        self.longest = 0
        known = {}
        for data, text in cells:
            if data not in known:
                known[data] = values.Reading(text, decimal, month_first)
            reading = known[data]
            self.counts[reading.kind] += 1
            self.remarks.update(reading.remarks)
            if not data.isascii():
                try:
                    data.decode()
                    self.remarks["utf8"] += 1
                except UnicodeDecodeError:
                    self.remarks["notUtf8"] += 1
            self.longest = max(self.longest, len(data))
            if reading.kind != "empty":
                self.values[data] += 1
            if reading.kind in values.NUMBERS:
                self.numbers.append(reading.number)
            elif reading.kind == "date":
                self.dates.append(reading.number)
        self.kind = values.kind_of_column(self.counts)
        self.exceptions = sum(
            count for kind, count in self.counts.items() if not values.includes(self.kind, kind)
        )


class Table:
    def __init__(self, data, dialect):
        self.encoding = dialect["encoding"]
        records = parse(data, dialect["delimiter"], self.encoding)
        self.width = len(records[0])
        self.header = [text for _, text in records[0]] if dialect["header"] else None
        self.first = 1 if dialect["header"] else 0
        self.original = dict(enumerate(records[self.first :], self.first))
        self.wanted = {"rules": [], "unique": [], "conditions": [], "sort": None}

    def want(self, change, habits):
        """`habits` tells how the page reads the ambiguous cells of each column."""
        self.wanted |= change
        self.habits = habits
        self.tallies = [collections.Counter() for _ in self.wanted["rules"]]
        self.changes = []
        self.records = {number: self.cleaned(number, record) for number, record in self.original.items()}
        self.remove_repetitions()
        self.columns = [self.overview(column, self.kept) for column in range(self.width)]
        rows = [number for number in self.kept if self.meets_all(number)]
        self.selection = [self.overview(column, rows) for column in range(self.width)]
        self.rows = self.sorted(rows) if self.wanted["sort"] else rows

    def cleaned(self, number, record):
        out = []
        for column, (data, text) in enumerate(record):
            before = text
            touched = False
            for index, rule in enumerate(self.wanted["rules"]):
                if column not in rule["columns"]:
                    continue
                touched = True
                after, readable = values.clean(rule["name"], rule.get("settings", []), text)
                self.tallies[index]["unreadable"] += not readable
                self.tallies[index]["changed"] += after != text
                text = after
            if text != before:
                self.changes.append((number, column, before, text))
            out.append((text.encode() if touched else data, text))
        return out

    def remove_repetitions(self):
        seen = set()
        self.kept = []
        for number, record in self.records.items():
            key = tuple(self.text(number, column) for column in self.wanted["unique"])
            if any(text.strip(values.SPACES) for text in key):
                if key in seen:
                    continue
                seen.add(key)
            self.kept.append(number)

    def text(self, number, column):
        record = self.records[number]
        return record[column][1] if column < len(record) else ""

    def overview(self, column, rows):
        cells = [self.records[number][column] for number in rows if column < len(self.records[number])]
        return Overview(cells, self.encoding, *self.habits[column])

    def meets_all(self, number):
        return all(self.meets(number, condition) for condition in self.wanted["conditions"])

    def meets(self, number, condition):
        record, column = self.records[number], condition.get("column")
        test, operands = condition["test"], condition.get("operands", [])
        if test == "irregular":
            found = len(record) != operands[0]
        elif column is None:
            found = any(holds(test, operands, text, (False, False)) for _, text in record)
        else:
            found = holds(test, operands, self.text(number, column), self.habits[column])
        return found != condition.get("not", False)

    def sorted(self, rows):
        column, down = self.wanted["sort"]["column"], self.wanted["sort"].get("down", False)
        kind = self.columns[column].kind
        first, others, empty = [], [], []
        for number in rows:
            text = self.text(number, column)
            reading = values.Reading(text, *self.habits[column])
            if reading.kind == "empty":
                empty.append(number)
            elif kind in values.NUMBERS | {"date"}:
                in_place = reading.kind in values.NUMBERS if kind != "date" else reading.kind == "date"
                if not in_place:
                    others.append(number)
                elif kind == "integer" and reading.kind == "integer":
                    first.append((int(text.strip(values.SPACES)), number))
                else:
                    first.append((reading.number, number))
            else:
                first.append((values.fold(text), number))
        # Sorting keeps the order of the file between equals, both ways.
        first.sort(key=lambda pair: pair[0], reverse=down)
        return [number for _, number in first] + others + empty


def holds(test, operands, text, habits):
    if test == "contains":
        return values.fold(operands[0]) in values.fold(text)
    if test == "is":
        return text == operands[0]
    if test == "empty":
        return not text.strip(values.SPACES)
    reading = values.Reading(text, *habits)
    if test in {"numbers", "dates"}:
        kinds = values.NUMBERS if test == "numbers" else {"date"}
        low, high = (float(bound) if bound != "" else None for bound in operands)
        return (
            reading.kind in kinds
            and (low is None or low <= reading.number)
            and (high is None or reading.number <= high)
        )
    if test == "not-of":
        return not values.includes(operands[0], reading.kind)
    assert test == "remark"
    return operands[0] in reading.remarks
