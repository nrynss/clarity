#!/usr/bin/env python3
"""Clarity's corpus generator (T1.7): synthetic messages from Featherless.

Run it with the standard library only, isolated from the environment's Python
path, after sourcing the environment (which loads FEATHERLESS_API_KEY from the
keyring):

    source tools/env.sh
    python3 -I tools/generate/generate.py --scratch DIR kyc_block courier_fee
    python3 -I tools/generate/generate.py --scratch DIR all
    python3 -I tools/generate/generate.py --dry-run kyc_block   # print the prompt, send nothing

Each recipe (tools/generate/recipes/<name>.json, rendered with _common.json)
is a family's prompt, model, temperature, seed and batch size. A run sends the
recipe's batches, parses and validates every answer, substitutes the
placeholders ({PHONE}, {URL}, {UPI}, {BANK}, {ORG}, and {HEADER} as a sender)
with undiallable numbers, `.example` URLs, invented UPI ids, invented
organisation names and SMS headers built from those names, applies the corpus hygiene rules, drops near-duplicates
(within the family and against testset/), and writes corpus/<family>.jsonl and
tools/generate/runs/<name>.json (the counts and drop reasons). Lines that fail
are dropped, never edited.

The guard (request cap, credit ceiling, wall time) is kept in a ledger in the
scratch directory, outside the repository, across runs; the client stops
sending at 90% of any limit. Raw responses go to the scratch directory too.

The API key is read from the environment and sent only in the Authorization
header. It is never printed, logged or written: a remote error body is scrubbed
of it before its first 300 characters are logged.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import http.client
import json
import os
import random
import re
import sys
import tempfile
import threading
import time
import unicodedata
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
RECIPES = HERE / "recipes"
RUNS = HERE / "runs"
CORPUS = ROOT / "corpus"
TESTSET = ROOT / "testset" / "messages.jsonl"
BRANDS_RS = ROOT / "core" / "src" / "brands.rs"

API = "https://api.featherless.ai/v1/chat/completions"
CHANNELS = ("sms", "whatsapp", "call")

CORPUS_RS = ROOT / "core" / "tests" / "corpus.rs"

# The real marks brands.rs does not block yet (payment and remittance marks,
# more banks, couriers, public bodies and apps), and the near-duplicate
# threshold, are read from core/tests/corpus.rs so that this filter and the
# test that checks the corpus cannot drift apart.

GUARD_FRACTION = 0.9


# --- text helpers (mirror clarity_core::normalize and core/tests/corpus.rs) ---

INVISIBLE = {"\u200b", "\u200c", "\u200d", "\u2060", "\ufeff", "\u00ad"}
QUOTES = {"\u2018": "'", "\u2019": "'", "\u02bc": "'", "\u201c": '"', "\u201d": '"'}

# core/src/normalize.rs: OCR noise and deliberate obfuscation write digits
# inside words ("acc0unt", "c1sef"). A digit that sits between two ASCII
# letters is read as the letter it stands for; a digit at a word edge or next
# to another digit or punctuation is a real digit. `1` keeps its single `i`
# reading ("detai1s" reads "detaiis"), as the pinned contract says.
DIGIT_AS_LETTER = {"0": "o", "1": "i", "3": "e", "4": "a", "5": "s", "7": "t", "8": "b"}


def fold_digits(s: str) -> str:
    chars = list(s)
    out = []
    for i, c in enumerate(chars):
        letter = None
        if c in DIGIT_AS_LETTER and i > 0:
            prev = chars[i - 1]
            nxt = chars[i + 1] if i + 1 < len(chars) else " "
            if "a" <= prev <= "z" and "a" <= nxt <= "z":
                letter = DIGIT_AS_LETTER[c]
        out.append(letter if letter else c)
    return "".join(out)


def normalize(s: str) -> str:
    s = unicodedata.normalize("NFC", s)
    s = "".join(QUOTES.get(c, c) for c in s if c not in INVISIBLE)
    return " ".join(fold_digits(s.lower()).split())


URL_TOKEN = re.compile(r"https?://\S+|(?:[a-z0-9-]+\.)+example\S*")


def dedup_key(s: str) -> str:
    s = normalize(s)
    s = URL_TOKEN.sub(" url ", s)
    s = re.sub(r"\d+", "0", s)
    s = re.sub(r"[\W_]+", " ", s)
    return " ".join(s.split())


def trigrams(key: str) -> set:
    w = key.split()
    if len(w) < 3:
        return {tuple(w)}
    return {tuple(w[i : i + 3]) for i in range(len(w) - 2)}


def jaccard(a: set, b: set) -> float:
    if not a and not b:
        return 1.0
    return len(a & b) / len(a | b)


def rust_str_list(path: Path, name: str) -> list[str]:
    """The strings of a `const NAME: &[&str]` in a Rust source file, in order.

    Line comments are stripped first, outside a string: a quoted word in a
    comment beside an entry ("wise", "500USDT") is not a list entry, and
    reading it as one made this filter flag texts core's matcher passes.
    """
    body = path.read_text(encoding="utf-8")
    m = re.search(rf"const {name}: &\[&str\] = &\[(.*?)\];", body, re.S)
    if not m:
        sys.exit(f"generate: cannot read {name} from {path.relative_to(ROOT)}")
    src = m.group(1)
    out: list[str] = []
    cur: list[str] = []
    in_str = escaped = False
    i = 0
    while i < len(src):
        c = src[i]
        if in_str:
            if escaped:
                cur.append(c)
                escaped = False
            elif c == "\\":
                cur.append(c)
                escaped = True
            elif c == '"':
                out.append("".join(cur))
                cur = []
                in_str = False
            else:
                cur.append(c)
            i += 1
        elif src.startswith("//", i):
            nl = src.find("\n", i)
            i = len(src) if nl < 0 else nl + 1
        elif c == '"':
            in_str = True
            i += 1
        else:
            i += 1
    return out


def near_dup_threshold() -> float:
    m = re.search(r"const NEAR_DUP_JACCARD: f64 = ([0-9.]+);", CORPUS_RS.read_text(encoding="utf-8"))
    if not m:
        sys.exit("generate: cannot read NEAR_DUP_JACCARD from core/tests/corpus.rs")
    return float(m.group(1))


NEAR_DUP_JACCARD = near_dup_threshold()


# --- the brand tripwire (mirror of core/src/brands.rs) ------------------------
#
# core/tests/corpus.rs re-checks every committed line through
# clarity_core::brands::find, find_embedded and find_header; this filter
# applies the same rules before a line is written, so a dropped line is never
# one the test would have kept. The mark lists are read from core/src/brands.rs
# and never copied; the three functions below are a direct mirror of that
# file's rule (the module doc's "Near-misses" and "Two readings"): `one_edit`
# is `one_edit`, `strip_escapes` is `strip_escapes`, and `each_reading` reads
# the raw text and then its escape-stripped reading. A change there is a
# change here; if the two ever disagree, the corpus test is the authority and
# the gate fails on it.

def strip_escapes(text: str) -> str:
    """`text` with every backslash escape of an ASCII letter (`\\b`, `\\s`,
    `\\d` and the like) read as a space, so a definitions regex such as
    `\\bsebi` cannot hide a mark inside the token "bsebi". An escaped
    backslash (`\\\\`) is kept as it is and never starts an escape."""
    out = []
    i = 0
    while i < len(text):
        c = text[i]
        nxt = text[i + 1] if i + 1 < len(text) else ""
        if c == "\\" and nxt == "\\":
            out.append("\\\\")
            i += 2
        elif c == "\\" and nxt.isascii() and nxt.isalpha():
            out.append(" ")
            i += 2
        else:
            out.append(c)
            i += 1
    return "".join(out)


def one_edit(mark: str, word: str) -> bool:
    """`word` is one edit from `mark` under the near-miss rule: for a mark of
    four letters or fewer, one inserted letter; for a longer mark, one
    insertion, deletion, substitution or swap of adjacent letters. Equal
    strings are not a near-miss (the exact matcher owns them)."""
    def inserted(short: str, long: str) -> bool:
        if len(long) != len(short) + 1:
            return False
        i = 0
        while i < len(short) and short[i] == long[i]:
            i += 1
        return short[i:] == long[i + 1:]

    if len(mark) <= 4:
        return inserted(mark, word)
    if inserted(mark, word) or inserted(word, mark):
        return True
    if len(mark) != len(word):
        return False
    diff = [i for i in range(len(mark)) if mark[i] != word[i]]
    if len(diff) == 1:
        return True
    if len(diff) == 2:
        i, j = diff
        return j == i + 1 and mark[i] == word[j] and mark[j] == word[i]
    return False


def each_reading(text: str) -> list[str]:
    """The raw `text` and then, when a backslash escape of a letter makes it a
    different text, its escape-stripped reading. The raw text comes first: it
    is what a phrase or a path says. Without an escape the two readings are
    the same text, which is read once."""
    readings = [text]
    stripped = strip_escapes(text)
    if stripped != text:
        readings.append(stripped)
    return readings


def word_alternatives(words) -> list[re.Pattern]:
    """One compiled pattern per normalized word, tried in order: the
    alternatives of brands::matcher. The word boundaries are not in the
    pattern, because Python's `\\b` sees no word character in a combining
    mark (a Devanagari vowel sign would end the word `फोनपे` there), while
    the regex crate's `\\w` includes them and brands.rs's whole-word matching
    relies on that. search_word_bounded applies the boundary instead."""
    return [re.compile(re.escape(normalize(w))) for w in words]


def is_word_char(c: str) -> bool:
    """A word character as the regex crate's `\\w` defines one for `\\b`:
    alphabetic (letters and letter-numbers), a combining mark, a decimal
    digit, or connector punctuation. The other numbers (`No`: superscripts,
    vulgar fractions, circled numerals) are not word characters there, and
    the mirror leaves them out too, or a mark before one loses its end
    boundary (`sbi²` would stop matching). The join controls are normalized
    away before matching."""
    cat = unicodedata.category(c)
    return cat[0] in "LM" or cat in ("Nd", "Nl", "Pc")


def word_tokens(n: str) -> list[str]:
    """The words of the normalized `n` — nearest_in's words. core splits on
    every character that is not alphanumeric (char::is_alphanumeric:
    Alphabetic or a number), which glues letters, numbers and the marks that
    are themselves alphabetic, and separates every other surviving mark.
    Python's unicodedata cannot see which marks are alphabetic (the
    Other_Alphabetic property), so every surviving mark is kept inside the
    word here: "sebiiि" is one non-ASCII word on both sides (a Devanagari
    vowel sign is alphabetic), but a mark core separates ("irada" plus a
    generic diacritic) is glued here. That one difference is stated in
    tools/generate/README.md, and core/tests/corpus.rs is the authority. An
    underscore is a separator on both sides."""
    toks: list[str] = []
    cur: list[str] = []
    for c in n:
        if unicodedata.category(c)[0] in "LNM":
            cur.append(c)
        elif cur:
            toks.append("".join(cur))
            cur = []
    if cur:
        toks.append("".join(cur))
    return toks


def search_word_bounded(alternatives: list[re.Pattern], n: str) -> str | None:
    """The first whole-word match of `alternatives` in the normalized `n`,
    returned as matched, or None: the leftmost start, then the alternatives
    in their order, each with a word boundary on both sides — the same
    leftmost-first reading brands::matcher's `\\b(?:...)\\b` gives."""
    for start in range(len(n) + 1):
        for alt in alternatives:
            m = alt.match(n, start)
            if m is None:
                continue
            s, e = m.span()
            if (s == 0 or not is_word_char(n[s - 1])) and (
                e == len(n) or not is_word_char(n[e])
            ):
                return m.group(0)
    return None


URL_RE = re.compile(r"https?://([^/\s]+)")
NUM_RE = re.compile(r"\+?\d(?:[\s-]?\d){9,}")
INDIC_RE = re.compile(r"[ऀ-ॿഀ-ൿ]")
RAW_URL_RE = re.compile(
    r"https?://|www\.|\b[a-z0-9-]+\.(?:com|in|net|org|co|io|ly|me|info|xyz|link|app|site|online|gov|nic)\b",
    re.I,
)
PLACEHOLDER_RE = re.compile(r"\{(PHONE|URL|UPI|BANK|ORG|HEADER)\}")
BRACKETED_RE = re.compile(r"[{}]|\[(?:PHONE|URL|UPI|LINK|NUMBER|BANK|ORG|NAME)[^\]]*\]|<(?:PHONE|URL|UPI|LINK|BANK|ORG)>", re.I)
HEADER_RE = re.compile(r"^[A-Z]{2}-[A-Z0-9]{3,8}(?:-[A-Z])?$")

# Romanised Hindi function words. A line with two or more distinct ones is
# Hinglish, not English, and is dropped (the corpus is English only until P9).
HINGLISH = {
    "hai", "hain", "nahi", "nahin", "aapka", "aapki", "aapke", "aap", "karein", "karo", "kijiye", "bhejo",
    "jaldi", "abhi", "hoga", "hogi", "kya", "mera", "meri", "mujhe", "rahe", "raha", "rahi", "wala", "wali",
    "turant", "aaj", "kal", "se", "ke", "ki", "ko", "ka", "yeh", "woh", "toh", "lekin", "aur", "karna", "dena",
}


class Hygiene:
    def __init__(self) -> None:
        self.brand = word_alternatives(rust_str_list(BRANDS_RS, "BLOCKED"))
        self.brand_embedded = [normalize(m) for m in rust_str_list(BRANDS_RS, "BLOCKED_EMBEDDED")]
        self.brand_header = [normalize(m) for m in rust_str_list(BRANDS_RS, "BLOCKED_HEADER")]
        self.fuzzy = rust_str_list(BRANDS_RS, "BLOCKED_FUZZY")
        self.exceptions = rust_str_list(BRANDS_RS, "NEAR_MISS_ORDINARY")
        self.extra = word_alternatives(rust_str_list(CORPUS_RS, "EXTRA_MARKS"))
        self.embedded = [normalize(m) for m in rust_str_list(CORPUS_RS, "EMBEDDED_MARKS")] + self.brand_embedded
        self.header = [normalize(m) for m in rust_str_list(CORPUS_RS, "HEADER_MARKS")] + self.brand_header

    def brand_find(self, text: str) -> str | None:
        """The first mark brands.rs blocks in `text`, or None: the mirror of
        brands::find. First the exact whole-word pass over BLOCKED, then the
        near-miss pass, `"<word> (near <mark>)"` for a word one edit from a
        BLOCKED_FUZZY mark that NEAR_MISS_ORDINARY does not except. Each pass
        reads the raw text and then its escape-stripped reading; the exact
        pass covers both readings before the near-miss pass starts on either,
        so an exact mark is reported ahead of a near-miss word."""
        for reading in each_reading(text):
            hit = search_word_bounded(self.brand, normalize(reading))
            if hit:
                return hit
        for reading in each_reading(text):
            hit = self._nearest_in(reading)
            if hit:
                return hit
        return None

    def _nearest_in(self, text: str) -> str | None:
        """The mirror of brands::find_near's pass: the normalized text is
        split into words on non-alphanumerics, each ASCII word is compared
        with each fuzzy mark, and the exception list holds the ordinary words
        that are never a near-miss hit."""
        for w in word_tokens(normalize(text)):
            if not w.isascii() or w in self.exceptions:
                continue
            for m in self.fuzzy:
                if one_edit(m, w):
                    return f"{w} (near {m})"
        return None

    def embedded_find(self, text: str) -> str | None:
        """The mirror of brands::find_embedded: the first BLOCKED_EMBEDDED
        mark found as a substring of the normalized text. Exact only: a
        misspelt mark glued inside a word is not caught."""
        n = normalize(text)
        for m in self.brand_embedded:
            if m in n:
                return m
        return None

    def header_find(self, text: str) -> str | None:
        """The mirror of brands::find_header: the first BLOCKED_HEADER mark
        found as a substring of the normalized text."""
        n = normalize(text)
        for m in self.brand_header:
            if m in n:
                return m
        return None

    def check(self, text: str, sender: bool = False) -> str | None:
        """The first rule `text` breaks, or None. Same rules as corpus.rs."""
        n = normalize(text)
        if self.brand_find(text):
            return "brand"
        if search_word_bounded(self.extra, n):
            return "extra_mark"
        if self.embedded_find(text):
            return "embedded_mark"
        if any(m in n for m in self.embedded):
            return "embedded_mark"
        if sender:
            if self.header_find(text):
                return "embedded_mark"
            if any(m in n for m in self.header):
                return "embedded_mark"
        for m in URL_RE.finditer(text):
            if not m.group(1).endswith(".example"):
                return "non_example_url"
        for m in NUM_RE.finditer(text):
            d = "".join(c for c in m.group(0) if c.isdigit())
            if not d[-10:].startswith("0"):
                return "diallable_number"
        if INDIC_RE.search(text):
            return "not_english"
        if len(HINGLISH & set(re.findall(r"[a-z]+", n))) >= 2:
            return "hinglish"
        return None


# --- placeholder substitution ---------------------------------------------

URL_GENERIC = ["online", "portal", "help", "desk", "care", "now", "secure", "india", "in", "24x7", "service", "verify"]
UPI_NAMES = ["help.desk", "refund.cell", "support", "claims", "seva", "ravi.k", "anita88", "mk.traders", "service.in", "officeacct"]
UPI_HANDLES = ["okfinmart", "paynest", "upizen", "kosmo", "rupeeway", "axpay", "nivpay"]


def fake_phone(rng: random.Random) -> str:
    while True:
        d = "0" + "".join(rng.choice("0123456789") for _ in range(9))
        if not d.startswith("01234"):  # the test set's contacts use 01234
            break
    style = rng.randrange(5)
    if style == 0:
        return f"{d[:5]} {d[5:]}"
    if style == 1:
        return d
    if style == 2:
        return f"+91 {d[:5]} {d[5:]}"
    if style == 3:
        return f"+91{d}"
    return f"{d[:4]}-{d[4:7]}-{d[7:]}"


def fake_url(rng: random.Random, words: list[str]) -> str:
    a = rng.choice(words)
    b = rng.choice(URL_GENERIC)
    host = rng.choice([f"{a}-{b}", f"{a}{b}", f"{b}-{a}", f"{a}.{b}", a])
    scheme = rng.choice(["https://", "https://", "http://"])
    alphabet = "abcdefghijkmnpqrstuvwxyz23456789"
    path = rng.choice(
        [
            "/",
            "/" + "".join(rng.choice(alphabet) for _ in range(rng.randint(3, 7))),
            "/" + rng.choice(words),
            f"/{rng.choice(words)}?id=" + "".join(rng.choice(alphabet) for _ in range(5)),
        ]
    )
    return f"{scheme}{host}.example{path}"


HEADER_PREFIXES = ["AX", "VM", "JD", "VK", "AD", "BZ", "TM", "JM", "CP", "BP"]


def fake_header(rng: random.Random, name: str) -> str:
    """An Indian-style SMS header (AX-ABCDEF) built from an invented name."""
    words = [w for w in re.findall(r"[A-Za-z]+", name) if w.lower() not in {"bank", "wallet", "the", "of", "ltd", "co"}]
    first = words[0].upper() if words else "INFO"
    code = first[0] + "".join(c for c in first[1:] if c not in "AEIOU")
    suffix = "BK" if "bank" in name.lower() else (words[1][:2].upper() if len(words) > 1 else "")
    code = (code[: 6 - len(suffix)] + suffix)[:6]
    return f"{rng.choice(HEADER_PREFIXES)}-{code}"


def fake_upi(rng: random.Random) -> str:
    return f"{rng.choice(UPI_NAMES)}@{rng.choice(UPI_HANDLES)}"


def substitute(s: str, values: dict) -> str:
    return PLACEHOLDER_RE.sub(lambda m: values[m.group(1)], s)


# --- recipes ---------------------------------------------------------------


def load_recipe(name: str) -> dict:
    common = json.loads((RECIPES / "_common.json").read_text(encoding="utf-8"))
    r = json.loads((RECIPES / f"{name}.json").read_text(encoding="utf-8"))
    out = dict(common["defaults"])
    out.update(r)
    out["name"] = name
    kind = out.get("kind", "scam")
    out["system"] = common["system"][kind]
    out["user_template"] = common["user"][kind]
    out["schema"] = common["schema"]
    out.setdefault("banks", common["banks"])
    return out


def all_recipes() -> list[str]:
    return sorted(p.stem for p in RECIPES.glob("*.json") if not p.stem.startswith("_"))


def variation(recipe: dict, batch: int) -> dict:
    """The batch's variation: its prompt text and, optionally, its own name pool."""
    variations = recipe.get("variations") or [""]
    v = variations[batch % len(variations)]
    return v if isinstance(v, dict) else {"text": v}


def render(recipe: dict, batch: int) -> list[dict]:
    user = recipe["user_template"]
    for k, v in {
        "n": str(recipe["batch_size"]),
        "family": recipe["family"],
        "description": recipe["description"],
        "variation": variation(recipe, batch)["text"],
    }.items():
        user = user.replace("<<" + k + ">>", v)
    return [
        {"role": "system", "content": recipe["system"]},
        {"role": "user", "content": user},
    ]


# --- guard and ledger --------------------------------------------------------


class GuardStop(Exception):
    pass


class Ledger:
    """Requests, credits and wall time across runs, persisted in scratch."""

    def __init__(self, path: Path, max_requests: int, max_cost: float, max_seconds: float) -> None:
        self.path = path
        self.lock = threading.Lock()
        self.max_requests = max_requests
        self.max_cost = max_cost
        self.max_seconds = max_seconds
        if path.exists():
            self.d = json.loads(path.read_text())
        else:
            self.d = {"requests": 0, "failures": 0, "cost": 0.0, "cost_estimated": 0.0, "first_request": None, "last_request": None}

    def _save(self) -> None:
        tmp = self.path.with_suffix(".tmp")
        tmp.write_text(json.dumps(self.d, indent=1))
        tmp.replace(self.path)

    def reserve(self) -> None:
        with self.lock:
            now = time.time()
            first = self.d["first_request"] or now
            reasons = []
            if self.d["requests"] + 1 > GUARD_FRACTION * self.max_requests:
                reasons.append("request cap")
            if self.d["cost"] + self.d["cost_estimated"] >= GUARD_FRACTION * self.max_cost:
                reasons.append("credit ceiling")
            if now - first >= GUARD_FRACTION * self.max_seconds:
                reasons.append("wall time")
            if reasons:
                raise GuardStop(", ".join(reasons))
            self.d["requests"] += 1
            self.d["first_request"] = first
            self.d["last_request"] = now
            self._save()

    def settle(self, cost: float | None, estimate: float, failed: bool) -> None:
        with self.lock:
            if cost is not None:
                self.d["cost"] += cost
            else:
                self.d["cost_estimated"] += estimate
            if failed:
                self.d["failures"] += 1
            self._save()

    def summary(self) -> str:
        d = self.d
        wall = (d["last_request"] or 0) - (d["first_request"] or 0)
        return (
            f"ledger: {d['requests']} requests ({d['failures']} failed), "
            f"US${d['cost']:.4f} reported + US${d['cost_estimated']:.4f} estimated, "
            f"{wall / 60:.1f} min first to last request"
        )


# --- the API call ----------------------------------------------------------


def scrub(text: str, key: str) -> str:
    """`text` with the API key replaced, before any truncation.

    A remote error body is untrusted text, and the key is the one secret this
    script holds. Replacing first and cutting afterwards keeps a key that
    straddles the cut from being half-printed.
    """
    return text.replace(key, "[redacted]") if key else text


def call(recipe: dict, batch: int, key: str, ledger: Ledger, raw_dir: Path, log) -> dict:
    """One chat completion for one batch.

    Retries 429 and 5xx twice, and treats every transport or decoding failure
    as a failed attempt too: urllib wraps errors from sending the request in
    URLError, but a connection dropped while the response is read raises
    http.client.RemoteDisconnected, IncompleteRead or ConnectionResetError, and
    a body that is not UTF-8 raises UnicodeDecodeError. None of those may end
    the run.
    """
    body = {
        "model": recipe["model"],
        "messages": render(recipe, batch),
        "temperature": recipe["temperature"],
        "max_tokens": recipe["max_tokens"],
        "response_format": {
            "type": "json_schema",
            "json_schema": {"name": "messages", "strict": True, "schema": recipe["schema"]},
        },
    }
    if recipe.get("seed") is not None:
        body["seed"] = recipe["seed"] + batch
    data = json.dumps(body).encode()
    for attempt in range(3):
        ledger.reserve()
        req = urllib.request.Request(
            API,
            data=data,
            method="POST",
            headers={"Content-Type": "application/json", "Authorization": "Bearer " + key},
        )
        t0 = time.time()
        try:
            with urllib.request.urlopen(req, timeout=600) as resp:
                payload = json.loads(resp.read().decode("utf-8"))
        except urllib.error.HTTPError as e:
            detail = scrub(e.read().decode("utf-8", "replace"), key)[:300]
            ledger.settle(None, 0.0, failed=True)
            log(f"{recipe['name']} batch {batch}: HTTP {e.code}: {detail}")
            if e.code == 429 or e.code >= 500:
                time.sleep(5 * (attempt + 1))
                continue
            return {"error": f"http {e.code}"}
        except (OSError, http.client.HTTPException, ValueError) as e:
            ledger.settle(None, 0.0, failed=True)
            log(f"{recipe['name']} batch {batch}: {type(e).__name__}")
            time.sleep(5 * (attempt + 1))
            continue
        secs = time.time() - t0
        usage = payload.get("usage") or {}
        cost = usage.get("cost", payload.get("cost"))
        estimate = (usage.get("prompt_tokens", 0) * 0.14 + usage.get("completion_tokens", 0) * 0.28) / 1e6
        ledger.settle(float(cost) if cost is not None else None, estimate, failed=False)
        stamp = time.strftime("%Y%m%dT%H%M%S")
        (raw_dir / f"{recipe['name']}-b{batch}-{stamp}-{attempt}.json").write_text(
            json.dumps({"seconds": secs, "request": body, "response": payload}, indent=1, ensure_ascii=False)
        )
        return {"payload": payload, "seconds": secs, "cost": cost, "estimate": estimate}
    return {"error": "retries exhausted"}


def parse_items(content: str) -> list | None:
    """Parse the model's JSON array, tolerating DeepSeek's missing '['."""
    s = content.strip()
    s = re.sub(r"^```(?:json)?\s*|\s*```$", "", s).strip()
    if s.startswith("{"):
        s = "[" + s
    try:
        v = json.loads(s)
    except json.JSONDecodeError:
        i, j = s.rfind("[{"), s.rfind("]")
        if i < 0 or j < i:
            return None
        try:
            v = json.loads(s[i : j + 1])
        except json.JSONDecodeError:
            return None
    if isinstance(v, dict):
        v = next((x for x in v.values() if isinstance(x, list)), None)
    return v if isinstance(v, list) else None


# --- validation and filtering ----------------------------------------------


def screen(item, recipe: dict, batch: int, idx: int, hyg: Hygiene) -> tuple[dict | None, str | None]:
    """A corpus line from one generated item, or the reason it is dropped."""
    if not isinstance(item, dict) or not isinstance(item.get("text"), str) or not item["text"].strip():
        return None, "malformed"
    channel = item.get("channel")
    if channel not in CHANNELS:
        return None, "malformed"
    if recipe.get("kind") == "genuine" and channel == "call":
        return None, "genuine_call"  # a call debrief is not a genuine look-alike
    text = item["text"].strip()
    sender = item.get("sender") or ""
    sender = sender.strip() if isinstance(sender, str) else ""
    raw = text + "\n" + sender
    if BRACKETED_RE.search(PLACEHOLDER_RE.sub("", raw)):
        return None, "bad_placeholder"
    if RAW_URL_RE.search(PLACEHOLDER_RE.sub("", raw)):
        return None, "model_wrote_url"
    if "@" in raw:
        return None, "model_wrote_handle"
    if sender == "{HEADER}" and channel != "sms":
        return None, "bad_sender"
    if sender and sender not in ("{PHONE}", "{HEADER}"):
        if channel != "sms" or not HEADER_RE.match(sender):
            return None, "bad_sender"
    rng = random.Random(f"{recipe['name']}:{recipe.get('seed')}:{batch}:{idx}")
    values = {
        "PHONE": fake_phone(rng),
        "URL": fake_url(rng, recipe["url_words"]),
        "UPI": fake_upi(rng),
        "BANK": rng.choice(recipe["banks"]),
        "ORG": rng.choice(variation(recipe, batch).get("orgs") or recipe["orgs"]),
    }
    # The header names whichever organisation the text names, the bank first.
    named = values["BANK"] if "{BANK}" in text or "{ORG}" not in text else values["ORG"]
    values["HEADER"] = fake_header(rng, named)
    text = substitute(text, values)
    sender = substitute(sender, values)
    for part, is_sender in ((text, False), (sender, True)):
        why = hyg.check(part, is_sender)
        if why:
            return None, why
    line = {"family": recipe["family"], "channel": channel}
    if sender:
        line["sender"] = sender
    line["text"] = text
    line["recipe"] = recipe["name"]
    return line, None


def testset_grams() -> list[tuple[str, set]]:
    out = []
    for raw in TESTSET.read_text(encoding="utf-8").splitlines():
        raw = raw.strip()
        if not raw or raw.startswith("//"):
            continue
        k = dedup_key(json.loads(raw)["text"])
        out.append((k, trigrams(k)))
    return out


def run(names: list[str], args) -> int:
    key = os.environ.get("FEATHERLESS_API_KEY", "")
    if not key and not args.dry_run:
        print("generate: FEATHERLESS_API_KEY is not set; run 'source tools/env.sh' first", file=sys.stderr)
        return 2
    recipes = {n: load_recipe(n) for n in names}
    if args.dry_run:
        for n, r in recipes.items():
            for b in range(min(r["batches"], len(r.get("variations") or [""]))):
                print(f"=== {n} batch {b} ({r['model']}, temperature {r['temperature']}, seed {r.get('seed')})")
                for m in render(r, b):
                    print(f"--- {m['role']}\n{m['content']}")
        return 0

    scratch = Path(args.scratch)
    raw_dir = scratch / "raw"
    raw_dir.mkdir(parents=True, exist_ok=True)
    ledger = Ledger(scratch / "ledger.json", args.max_requests, args.max_cost, args.max_hours * 3600)
    hyg = Hygiene()
    tgrams = testset_grams()
    lock = threading.Lock()

    def log(msg: str) -> None:
        with lock:
            print(msg, file=sys.stderr, flush=True)

    state = {
        n: {"batches": 0, "requests_ok": 0, "generated": 0, "dropped": {}, "kept": [], "kept_batch": [], "grams": [], "finish": {}, "seconds": 0.0, "cost": 0.0}
        for n in names
    }

    def absorb(n: str, batch: int, res: dict) -> None:
        st, r = state[n], recipes[n]
        st["batches"] += 1
        if "error" in res:
            st["dropped"]["failed_batch"] = st["dropped"].get("failed_batch", 0) + 1
            return
        st["requests_ok"] += 1
        st["seconds"] += res["seconds"]
        st["cost"] += float(res["cost"] if res["cost"] is not None else res["estimate"])
        choice = (res["payload"].get("choices") or [{}])[0]
        fin = choice.get("finish_reason") or "none"
        st["finish"][fin] = st["finish"].get(fin, 0) + 1
        content = (choice.get("message") or {}).get("content") or ""
        items = parse_items(content) if fin != "length" else None
        if items is None:
            st["dropped"]["unparsable_batch"] = st["dropped"].get("unparsable_batch", 0) + 1
            log(f"{n} batch {batch}: unparsable answer (finish {fin})")
            return
        for idx, item in enumerate(items):
            st["generated"] += 1
            line, why = screen(item, r, batch, idx, hyg)
            if line is not None:
                k = dedup_key(line["text"])
                g = trigrams(k)
                if any(k == tk or jaccard(g, tg) >= NEAR_DUP_JACCARD for tk, tg in tgrams):
                    why = "near_testset"
                elif any(jaccard(g, og) >= NEAR_DUP_JACCARD for og in st["grams"]):
                    why = "near_duplicate"
            if why:
                st["dropped"][why] = st["dropped"].get(why, 0) + 1
                continue
            st["kept"].append(line)
            st["kept_batch"].append(batch)
            st["grams"].append(g)

    stopped = None
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.concurrency) as pool:
        planned = {n: (args.batches if args.batches is not None else r["batches"]) for n, r in recipes.items()}
        round_jobs = [(n, b) for n in names for b in range(planned[n])]
        while round_jobs and not stopped:
            futs = {pool.submit(call, recipes[n], b, key, ledger, raw_dir, log): (n, b) for n, b in round_jobs}
            for f in concurrent.futures.as_completed(futs):
                n, b = futs[f]
                try:
                    res = f.result()
                except GuardStop as e:
                    stopped = str(e)
                    continue
                except Exception as e:
                    # One batch must not end the run: the lines the other
                    # batches produced are still worth writing, and the
                    # failure is counted and named below. The class name is
                    # logged, never the message, which may hold remote text.
                    res = {"error": type(e).__name__}
                with lock:
                    absorb(n, b, res)
                if "error" in res:
                    log(f"{n} batch {b}: failed ({res['error']})")
                log(f"{n} batch {b}: kept so far {len(state[n]['kept'])}")
            if args.batches is not None:
                break
            round_jobs = []
            for n, r in recipes.items():
                st = state[n]
                if len(st["kept"]) < r["min_keep"] and st["batches"] < r["max_batches"]:
                    round_jobs.append((n, st["batches"]))

    if stopped:
        log(f"guard: stopped sending at 90% of the {stopped}")

    for n in names:
        st, r = state[n], recipes[n]
        # Cap at `keep`, taking lines round-robin across batches so every
        # batch (and so every variation) is represented.
        by_batch: dict = {}
        for line, b in zip(st["kept"], st["kept_batch"]):
            by_batch.setdefault(b, []).append(line)
        queues = [by_batch[b] for b in sorted(by_batch)]
        kept = []
        while len(kept) < r["keep"] and any(queues):
            for q in queues:
                if q and len(kept) < r["keep"]:
                    kept.append(q.pop(0))
        dropped = sum(v for k, v in st["dropped"].items() if not k.endswith("_batch"))
        stats = {
            "recipe": n,
            "family": r["family"],
            "model": r["model"],
            "temperature": r["temperature"],
            "seed": r.get("seed"),
            "batch_size": r["batch_size"],
            "batches_sent": st["batches"],
            "batches_ok": st["requests_ok"],
            "finish_reasons": st["finish"],
            "generated": st["generated"],
            "dropped": dict(sorted(st["dropped"].items())),
            "drop_rate": round(dropped / st["generated"], 3) if st["generated"] else None,
            "passed": len(st["kept"]),
            "written": len(kept),
            "seconds": round(st["seconds"], 1),
            "cost_usd": round(st["cost"], 6),
        }
        if args.no_write:
            print(json.dumps(stats, ensure_ascii=False))
            out = scratch / f"{n}.jsonl"
            out.write_text("".join(json.dumps(x, ensure_ascii=False) + "\n" for x in st["kept"]), encoding="utf-8")
            continue
        if len(kept) < r["min_keep"]:
            log(f"{n}: only {len(kept)} lines passed (need {r['min_keep']}); corpus file not written")
            print(json.dumps(stats, ensure_ascii=False))
            continue
        (CORPUS / f"{r['family']}.jsonl").write_text(
            "".join(json.dumps(x, ensure_ascii=False) + "\n" for x in kept), encoding="utf-8"
        )
        (RUNS / f"{n}.json").write_text(json.dumps(stats, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        print(json.dumps(stats, ensure_ascii=False))

    log(ledger.summary())
    return 1 if stopped else 0


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("recipes", nargs="+", help="recipe names (files in tools/generate/recipes/), or 'all'")
    p.add_argument("--scratch", default=os.environ.get("CLARITY_GENERATE_SCRATCH") or str(Path(tempfile.gettempdir()) / "clarity-generate"),
                   help="directory outside the repository for raw responses and the guard ledger")
    p.add_argument("--dry-run", action="store_true", help="print the rendered prompts and send nothing")
    p.add_argument("--no-write", action="store_true", help="write kept lines to the scratch directory, not corpus/")
    p.add_argument("--batches", type=int, help="send exactly this many batches per recipe (no top-up round)")
    p.add_argument("--concurrency", type=int, default=8)
    p.add_argument("--max-requests", type=int, default=600)
    p.add_argument("--max-cost", type=float, default=2.0, help="US$ of Featherless credits")
    p.add_argument("--max-hours", type=float, default=3.0)
    args = p.parse_args()
    if args.concurrency < 1 or args.concurrency > 8:
        p.error("--concurrency must be 1 to 8 (the brief's limit)")
    names = all_recipes() if args.recipes == ["all"] else args.recipes
    for n in names:
        if not (RECIPES / f"{n}.json").exists():
            p.error(f"no recipe {n}")
    scratch = Path(args.scratch).resolve()
    if scratch == ROOT or ROOT in scratch.parents:
        p.error("--scratch must be outside the repository")
    return run(names, args)


if __name__ == "__main__":
    sys.exit(main())
