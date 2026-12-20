"""Перенос отметок из других журналов: каждая запись сопоставляется с точкой основной базы.

Понимает:
  * профиль (JSON: collected / postponed / review — номера базы);
  * собственный профиль (JSON: states);
  * CSV с колонками id / status или x / y;
  * JSON-список номеров или объектов {id|x,y, status};
  * просто текст: номера через пробел, запятую или с новой строки .

Сопоставление: номер основной базы (= номер silverpalacetracker) → id silverpalace.gg (t11114501) →
id вики (6000000002543 = точка 2543) → координаты в радиусе 3 ед.
"""
from __future__ import annotations

import csv
import io
import json
import math
import os
import re
from dataclasses import dataclass, field
from pathlib import Path

from .markers import Marker

STATUS_WORDS = {
    "collected": "collected", "взято": "collected", "done": "collected", "found": "collected", "taken": "collected",
    "postponed": "postponed", "отложено": "postponed", "skip": "postponed",
    "review": "review", "на проверке": "review", "check": "review",
}
WIKI_BASE = 6_000_000_000_000


@dataclass
class Entry:
    ref: str | None = None          # номер или id источника
    x: float | None = None
    y: float | None = None
    status: str = "collected"


@dataclass
class MatchResult:
    matched: dict[int, str] = field(default_factory=dict)   # id базы -> статус
    unmatched: list[Entry] = field(default_factory=list)
    source: str = ""


# ------------------------------------------------------------------ чтение
def parse_file(path: Path) -> tuple[list[Entry], str]:
    raw = path.read_bytes()
    for enc in ("utf-8-sig", "utf-16", "cp1251"):
        try:
            text = raw.decode(enc)
            break
        except UnicodeDecodeError:
            continue
    else:
        text = raw.decode("utf-8", errors="replace")
    return parse_text(text, path.suffix.lower())


def parse_text(text: str, suffix: str = "") -> tuple[list[Entry], str]:
    t = text.strip()
    if t.startswith("{") or t.startswith("["):
        try:
            return _from_json(json.loads(t))
        except json.JSONDecodeError:
            pass
    first = t.splitlines()[0] if t else ""
    if suffix == ".csv" or ("," in first and re.search(r"(?i)\b(id|x)\b", first)):
        rows = _from_csv(t)
        if rows:
            return rows, "CSV"
    return [Entry(ref=n) for n in re.findall(r"#?(\d{1,13}|t\d{6,})", t)], "список номеров"


def _from_json(d) -> tuple[list[Entry], str]:
    out: list[Entry] = []
    if isinstance(d, dict) and any(k in d for k in ("collected", "postponed", "review")):
        for st in ("collected", "postponed", "review"):
            out += [Entry(ref=str(i), status=st) for i in d.get(st, [])]
        return out, "профиль (collected / postponed / review)"
    if isinstance(d, dict) and isinstance(d.get("states"), dict):
        out = [Entry(ref=str(k), status=v) for k, v in d["states"].items() if v in ("collected", "postponed", "review")]
        return out, "профиль SvinoPonos"
    items = d if isinstance(d, list) else next((v for v in d.values() if isinstance(v, list)), []) \
        if isinstance(d, dict) else []
    for it in items:
        if isinstance(it, (int, str)):
            out.append(Entry(ref=str(it)))
        elif isinstance(it, dict):
            st = STATUS_WORDS.get(str(it.get("status") or it.get("state") or "collected").lower(), "collected")
            if it.get("done") is False or it.get("collected") is False:
                continue
            ref = it.get("id") or it.get("marker") or it.get("marker_id")
            x, y = it.get("x"), it.get("y")
            out.append(Entry(ref=str(ref) if ref is not None else None,
                             x=float(x) if x is not None else None, y=float(y) if y is not None else None, status=st))
    return out, "JSON"


def _from_csv(t: str) -> list[Entry]:
    rd = csv.DictReader(io.StringIO(t))
    cols = {c.lower().strip(): c for c in (rd.fieldnames or [])}
    out = []
    for r in rd:
        g = lambda k: (r.get(cols[k]) or "").strip() if k in cols else ""  # noqa: E731
        st = STATUS_WORDS.get(g("status").lower() or "collected", "collected") if "status" in cols else "collected"
        x, y = g("x"), g("y")
        out.append(Entry(ref=g("id") or None, x=float(x) if x else None, y=float(y) if y else None, status=st))
    return out


# ------------------------------------------------------------------ сопоставление
def match(entries: list[Entry], markers: list[Marker], source: str = "") -> MatchResult:
    by_id = {m.id: m for m in markers}
    by_gg = {re.sub(r"^[a-z]+", "", m.extra.get("gg_id", "")): m for m in markers if m.extra.get("gg_id")}
    by_wiki = {m.extra.get("wiki_id"): m for m in markers if m.extra.get("wiki_id")}
    res = MatchResult(source=source)
    rank = {"collected": 3, "review": 2, "postponed": 1}
    for e in entries:
        m = None
        if e.ref:
            ref = e.ref.strip().lstrip("#")
            if ref.isdigit() and int(ref) in by_id and len(ref) <= 6:
                m = by_id[int(ref)]
            elif ref.isdigit() and int(ref) > WIKI_BASE and int(ref) - WIKI_BASE in by_id:
                m = by_id[int(ref) - WIKI_BASE]
            else:
                m = by_gg.get(re.sub(r"^[a-z]+", "", ref)) or by_wiki.get(ref)
        if m is None and e.x is not None and e.y is not None:
            best, bd = None, 3.0
            for c in markers:
                d = math.hypot(c.x - e.x, c.y - e.y)
                if d <= bd:
                    best, bd = c, d
            m = best
        if m is None:
            res.unmatched.append(e)
            continue
        prev = res.matched.get(m.id)
        if prev is None or rank[e.status] > rank[prev]:
            res.matched[m.id] = e.status
    return res


# ------------------------------------------------------------------ где искать старые журналы
def known_old_journals() -> list[Path]:
    """Журналы других программ на этом компьютере, которые можно перенести."""
    local = Path(os.environ.get("LOCALAPPDATA") or Path.home() / "AppData" / "Local")
    found = []
    for folder, patterns in ((local / "SvinoPonos" / "profiles", ("default.json",)),):
        if folder.is_dir():
            for pat in patterns:
                for p in sorted(folder.glob(pat)):
                    if p not in found and p.is_file() and p.stat().st_size > 2:
                        found.append(p)
    return found
