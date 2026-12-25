"""What a cell holds, written again from the rules and not from the Rust code:
regular expressions, `datetime` and `unicodedata` instead of hand-made scanners.
"""

import datetime
import re
import unicodedata

SPACES = " \t\n\r\u00a0\u2009\u202f\ufeff\u200b"
KINDS = ["empty", "integer", "decimal", "amount", "code", "date", "boolean", "email", "text"]
NUMBERS = {"integer", "decimal", "amount"}
REMARKS = [
    "padded", "english", "french", "eitherNumber", "otherDate", "dayFirst", "monthFirst", "eitherDate",
    "capitals", "utf8", "notUtf8",
]  # fmt: skip

SPACE = f"[{SPACES}]"
CURRENCIES = {"€": "euro", "EUR": "euro", "$": "dollar", "USD": "dollar", "£": "pound", "GBP": "pound", "CHF": "franc"}
CURRENCY = "|".join(map(re.escape, CURRENCIES))

INTEGER = re.compile(r"-?(?:0|[1-9][0-9]{0,17})")
CODE = re.compile(r"-?(?:0[0-9]+|[0-9]{19,})")
DECIMAL = re.compile(r"-?(?:(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]{1,3})?|\.[0-9]+)")
AMOUNT = re.compile(
    rf"(?P<open>\({SPACE}*)?"
    rf"(?:(?P<sign1>[-−+]){SPACE}*)?(?:(?P<before>{CURRENCY}){SPACE}*)?(?:(?P<sign2>[-−+]){SPACE}*)?"
    rf"(?P<digits>[0-9](?:.*[0-9])?)"
    rf"(?:{SPACE}*(?P<after>{CURRENCY}))?(?P<close>{SPACE}*\))?",
    re.DOTALL,
)
GROUPS = {" ": f"{SPACE}", "'": "['\u2019]", ".": r"\.", ",": ","}


def fold(text):
    """Lower case without accents, for the letters of the Latin alphabet."""
    special = {"æ": "ae", "œ": "oe", "ß": "ss", "ø": "o", "đ": "d", "ð": "d", "ħ": "h", "ı": "i", "ĳ": "ij"}
    special |= {"ł": "l", "ŀ": "l", "ŧ": "t", "þ": "th"}
    out = []
    for c in "".join(c.lower() for c in text):
        if c in special:
            out.append(special[c])
        elif "\u0300" <= c <= "\u036f":
            continue
        elif c < "\u0250":
            out.append(unicodedata.normalize("NFD", c)[0])
        else:
            out.append(c)
    return "".join(out).encode()


class Amount:
    """`decimal` tells what a comma before three digits means in the column."""

    def __init__(self, text, decimal):
        self.plain = self.evidence = self.currency = None
        match = AMOUNT.fullmatch(text.strip(SPACES))
        if not match or bool(match["open"]) != bool(match["close"]) or (match["before"] and match["after"]):
            return
        minuses = [match["sign1"], match["sign2"]].count("-") + [match["sign1"], match["sign2"]].count("−")
        if minuses + bool(match["open"]) > 1:
            return
        # Every way to read the digits, as (group sign, decimal sign).
        readings = {}
        for group in [None, *GROUPS]:
            for point in [None, ".", ","]:
                if group is not None and group == point:
                    continue
                whole = "[0-9]+" if group is None else "[0-9]{1,3}(?:%s[0-9]{3})+" % GROUPS[group]
                found = re.fullmatch(f"({whole})" + (f"{re.escape(point)}([0-9]+)" if point else ""), match["digits"])
                if found:
                    kept = re.sub("[^0-9]", "", found[1])
                    readings[group, point] = kept + (f".{found[2]}" if point else "")
        if (",", None) in readings and (None, ",") in readings and not match["digits"].startswith("0"):
            reading, self.evidence = (None, ",") if decimal else (",", None), "eitherNumber"
        else:
            # A sign that comes once separates decimals.
            order = sorted(readings, key=lambda reading: (reading[1] is None, reading[0] is not None))
            if not order:
                return
            reading = order[0]
            if reading[1] == "," or reading[0] == ".":
                self.evidence = "french"
            elif reading[1] == "." or reading[0] == ",":
                self.evidence = "english"
        plain = ("-" if minuses or match["open"] else "") + readings[reading]
        if len(plain) <= 40:
            self.plain = plain
            self.currency = CURRENCIES.get(match["before"] or match["after"])


MONTHS = [
    "january janvier janv jan", "february février fevrier févr fevr feb", "march mars mar", "april avril apr avr",
    "may mai", "june juin jun", "july juillet juil jul", "august août aout aug", "september septembre sept sep",
    "october octobre oct", "november novembre nov", "december décembre decembre déc dec",
]  # fmt: skip
MONTH_OF = {name: number + 1 for number, names in enumerate(MONTHS) for name in names.split()}
NAME = "|".join(sorted(MONTH_OF, key=len, reverse=True))
YEAR = "(?P<year>[0-9]{4}|[0-9]{2})"
TIME = (
    r"(?:[ T](?P<hour>[0-9]{1,2}):(?P<minute>[0-9]{2})(?::(?P<second>[0-9]{1,2})(?:[.,][0-9]{1,9})?)?"
    r"(?: ?(?P<half>[aApP])[mM])?(?:Z|[+-][0-9]{1,2}:?[0-9]{1,2})?)?"
)
DATES = [
    re.compile(r"(?P<year>[0-9]{4})(?P<sep>[-/. ])(?P<month>[0-9]{1,2})(?P=sep)(?P<day>[0-9]{1,2})" + TIME),
    re.compile(r"(?P<first>[0-9]{1,2})(?P<sep>[-/.])(?P<second_>[0-9]{1,2})(?P=sep)" + YEAR + TIME),
    re.compile(rf"(?P<day>[0-9]{{1,2}})(?P<sep>[-/. ])(?P<name>(?i:{NAME}))\.?(?P=sep){YEAR}{TIME}"),
    re.compile(rf"(?P<name>(?i:{NAME}))\.? (?P<day>[0-9]{{1,2}}),? ?{YEAR}{TIME}"),
]


class Date:
    def __init__(self, text, month_first):
        self.seconds = self.evidence = self.written = None
        self.iso = False
        if not 6 <= len(text.encode()) <= 40:
            return
        for pattern in DATES:
            match = pattern.fullmatch(text)
            if match and self.take(match.groupdict(), month_first):
                return

    def take(self, parts, month_first):
        year = int(parts["year"])
        if len(parts["year"]) == 2:
            year += 2000 if year < 69 else 1900
        if "first" in parts:
            first, second = int(parts["first"]), int(parts["second_"])
            if first > 12 >= second:
                self.evidence, month_first = "dayFirst", False
            elif second > 12 >= first:
                self.evidence, month_first = "monthFirst", True
            elif first != second:
                self.evidence = "eitherDate"
            month, day = (first, second) if month_first else (second, first)
        else:
            month = MONTH_OF[parts["name"].lower()] if "name" in parts else int(parts["month"])
            day = int(parts["day"])
        try:
            date = datetime.date(year, month, day)
        except ValueError:
            return False
        self.written = date.isoformat()
        self.seconds = (date.toordinal() - 719_163) * 86_400.0
        self.iso = "month" in parts and parts["sep"] == "-" and len(parts["month"]) == len(parts["day"]) == 2
        if parts["hour"] is not None:
            hour, minute, second = int(parts["hour"]), int(parts["minute"]), int(parts["second"] or 0)
            if parts["half"]:
                if not 1 <= hour <= 12:
                    return self.nothing()
                hour = hour % 12 + (12 if parts["half"] in "pP" else 0)
                self.iso = False
            if hour > 23 or minute > 59 or second > 60:
                return self.nothing()
            self.iso &= len(parts["hour"]) == 2 and len(parts["second"] or "00") == 2
            time = hour * 3600 + minute * 60 + second
            self.seconds += time
            self.written += f" {time // 3600:02}:{time // 60 % 60:02}:{time % 60:02}"
        return True

    def nothing(self):
        self.seconds = self.evidence = self.written = None
        return False


LABEL = r'[^\s",;<>\x00-\x20\x7f@.]+'
EMAIL = re.compile(rf"{LABEL}(?:\.{LABEL})*@{LABEL}(?:\.{LABEL})+")


class Reading:
    """Kind of a cell, its value and its remarks."""

    def __init__(self, text, decimal=False, month_first=False):
        inside = text.strip(SPACES)
        self.number = None
        self.remarks = {"padded"} if inside != text else set()
        self.kind = self.recognise(inside, decimal, month_first)

    def recognise(self, text, decimal, month_first):
        if not text:
            return "empty"
        if INTEGER.fullmatch(text):
            self.number = float(int(text))
            return "integer"
        if CODE.fullmatch(text):
            return "code"
        if DECIMAL.fullmatch(text):
            self.number = float(text)
            self.remarks |= {"english"} if "." in text else set()
            return "decimal"
        amount = Amount(text, decimal)
        if amount.plain:
            self.number = float(amount.plain)
            self.remarks |= {amount.evidence} - {None}
            return "amount"
        date = Date(text, month_first)
        if date.seconds is not None:
            self.number = date.seconds
            self.remarks |= {date.evidence} - {None} | (set() if date.iso else {"otherDate"})
            return "date"
        if text.lower() in {"true", "false", "yes", "no", "oui", "non", "vrai", "faux"}:
            return "boolean"
        if EMAIL.fullmatch(text):
            self.remarks |= {"capitals"} if re.search("[A-Z]", text) else set()
            return "email"
        return "text"


def includes(column, cell):
    """Whether a cell is in its place in a column of some kind."""
    if cell == "empty" or column == "text" or column == cell:
        return True
    if column == "amount":
        return cell in NUMBERS
    return column in {"decimal", "code"} and cell == "integer"


def kind_of_column(counts):
    """The narrowest kind that covers nine filled cells out of ten."""
    filled = sum(counts.values()) - counts["empty"]
    if not filled:
        return "empty"
    if counts["code"] * 1000 >= filled and (counts["code"] + counts["integer"]) * 10 >= filled * 9:
        return "code"
    for kind in ["integer", "decimal", "amount", "date", "boolean", "email"]:
        accepted = NUMBERS if kind == "amount" else {"integer", "decimal"} if kind == "decimal" else {kind}
        if sum(counts[other] for other in accepted) * 10 >= filled * 9:
            return kind
    return "text"


def clean(name, settings, text):
    """Text after a rule, and whether the rule could read the cell."""
    inside = text.strip(SPACES)
    result = None
    if name == "spaces":
        result = re.sub("[ \t\u00a0\u2009\u202f\ufeff\u200b]+", " ", inside)
    elif name == "lower":
        result = "".join(c.lower() for c in text)
    elif name == "upper":
        result = text.upper()
    elif name == "words":
        result = re.sub(r"[^\W_]+", lambda word: word[0][0].upper() + "".join(c.lower() for c in word[0][1:]), text)
    elif name == "blanks":
        result = "" if inside.lower() in [marker.lower() for marker in settings] else text
    elif name == "formulas":
        start = text.lstrip()
        runs = start[:1] in {"=", "+", "-", "@"} and Reading(text).kind not in NUMBERS | {"code"}
        result = "'" + text if runs else text
    elif name == "emails":
        address = inside[1:-1] if inside.startswith("<") and inside.endswith(">") and len(inside) > 1 else inside
        address = address[7:] if address[:7].lower() == "mailto:" else address
        address = "".join(c.lower() for c in address.strip(SPACES))
        result = address if EMAIL.fullmatch(address) else None
    elif name == "amounts":
        comma, currency = [*settings, "", ""][:2]
        if INTEGER.fullmatch(text) or DECIMAL.fullmatch(text):
            result = text
        elif not CODE.fullmatch(text):
            amount = Amount(text, comma == "decimal")
            ambiguous = amount.evidence == "eitherNumber" and not comma
            foreign = amount.currency and amount.currency != currency
            result = None if ambiguous or foreign else amount.plain
    elif name == "dates":
        date = Date(inside, settings[:1] == ["month"])
        result = None if date.evidence == "eitherDate" and settings[:1] in ([], [""]) else date.written
    if result is None:
        return text, not inside
    return result, True
