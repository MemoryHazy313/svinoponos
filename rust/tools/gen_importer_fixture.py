"""Синтетический набор для проверки Rust-импортёра против Python (без сети)."""
import csv, json, random, sys, io, tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
import svinoponos.importer as imp  # noqa: E402

OUT = ROOT / "rust/tests/data/importer"
OUT.mkdir(parents=True, exist_ok=True)
rnd = random.Random(7)

with open(ROOT / "markers_cleaned.csv", encoding="utf-8-sig", newline="") as fh:
    allrows = list(csv.DictReader(fh))
rows = rnd.sample(allrows, 260)
rows.sort(key=lambda r: int(r["id"]))
# лишние колонки прошлых версий: sources, gg_id, wiki_id, street, site_id
cols = list(allrows[0].keys()) + ["sources", "gg_id", "wiki_id", "street", "site_id"]
for i, r in enumerate(rows):
    r.update(sources="", gg_id="", wiki_id="", street="", site_id="")
    if i % 17 == 3:
        r["sources"] = "tracker;silverpalace.gg"
    if i % 23 == 5:
        r["site_id"] = f"t9{i:07d}"          # старый формат: site_id -> gg_id
    if i % 29 == 7:
        r["wiki_id"] = f"77{i:05d}"
    if i % 31 == 11:
        r["street"] = "Old street, 1"
# сейфы без кода и с кодом, точка без района
safes = [r for r in rows if r["type_id"] == "5"]
rows.append({**rows[0], "id": "200001", "x": "100.5", "y": "200.5", "zone": "", "layer": "surface",
             "type_id": "2", "hint": "user hint, with comma", "sources": "", "gg_id": "", "wiki_id": "", "street": "", "site_id": ""})
# случаи дублей (docs/duplicates_report.md)
def extra_row(i, x, y, t, gg=""):
    src = next(r for r in allrows if r["type_id"] == str(t))
    return {**src, "id": str(i), "x": str(x), "y": str(y), "zone": "Луг", "layer": "surface", "hint": "",
            "sources": "", "gg_id": gg, "wiki_id": "", "street": "", "site_id": ""}
rows += [extra_row(200010, 5000, 3900, 15), extra_row(200011, 5200, 3900, 48), extra_row(200012, 5216, 3900, 48),
         extra_row(200013, 5600, 3900, 2, gg="tOWN")]
with open(OUT / "base.csv", "w", encoding="utf-8-sig", newline="") as fh:
    w = csv.DictWriter(fh, fieldnames=cols)
    w.writeheader()
    w.writerows(rows)

GG_OF = {2: "chest1", 3: "chest2", 4: "chest3", 5: "challenger-s-lockbox", 7: "wallborne-maze",
         8: "lighting-recalibration", 9: "streetscape-recreation", 10: "grid-shutdown", 12: "contamination-clearance",
         14: "rescue-hostages", 15: "powerful-adversary", 16: "festive-chest", 17: "pkg", 18: "postbox",
         19: "voltacell-containment", 48: "spinotrode-reactivation", 49: "joint-patrol", 50: "collective-nightmares",
         51: "corrupting-tide", 53: "ruins-restoration", 104: "feline-breakout"}
EN_OF = {v: k for k, v in imp.DISTRICT_EN_CSV.items()}

def js_str(s):
    return "`" + s.replace("\\", "\\\\").replace("`", "\\`") + "`"

objs = []
gg_safe_ids = []
for i, r in enumerate(rows[:-5]):
    t = int(r["type_id"] or 0)
    if t not in GG_OF or rnd.random() < 0.3:
        continue
    jitter = rnd.choice([0.0, 0.5, 1.7, 2.9, 3.2, 5.5, 7.9, 9.0])
    ang = rnd.random() * 6.28
    import math
    x = float(r["x"]) + jitter * math.cos(ang) + 2048
    y = float(r["y"]) + jitter * math.sin(ang) + 2048
    gid = f"t{11110000 + i}"
    if t == 5:
        gg_safe_ids.append((r, gid))
    dist = r["zone"].removeprefix("Канализация · ")
    q = f"{EN_OF.get(dist, dist)}, Street {i}" if i % 3 else EN_OF.get(dist, dist)
    parts = [f"k:{js_str(GG_OF[t])}", f"x:{x:.3f}", f"y:{y:.3f}", f"id:{js_str(gid)}"]
    if i % 4 == 0:
        parts.append(f"n:{js_str('Hidden ' + r['type_en'] + ' it`s')}")
    elif i % 4 == 1:
        parts.append(f"n:{js_str(r['type_en'])}")
    parts.append(f"q:{js_str(q)}")
    if i % 5 == 0:
        parts.append("v:!0,w:!1,z:null,u:void 0,a:[1,.5,-2e3,'s'],o:{\"p\":\"\\n\"}")
    objs.append("{" + ",".join(parts) + "}")
# новые точки, предметы, незнакомые, сломанные, числовой id
objs.append("{k:`chest2`,x:3000.25,y:2500.75,id:`tNEW1`,q:`Meadow, New st`}")
objs.append("{k:`pkg`,x:3100,y:2600,id:`tNEW2`,n:`Some package`,q:``}")
objs.append("{k:`item:<i>Bolt</>`,x:3100,y:2600,id:`tI1`}")
objs.append("{k:`conch`,x:3100,y:2600,id:`tC1`}")
objs.append("{k:`mystery`,x:3100,y:2600,id:`tM1`}")
objs.append("{k:`shop`,x:4100,y:3600,id:12345,n:`Shops`}")
objs.append("{k:`chest1`,x:")   # ошибка разбора
objs.append("{k:`chest1`,y:1,id:`nox`}")   # нет x
objs += ["{k:`powerful-adversary`,x:7058,y:5948,id:`tD1`}",          # к #200010 за 10 ед.
         "{k:`spinotrode-reactivation`,x:7249,y:5948,id:`tD2`}",      # к #200011
         "{k:`spinotrode-reactivation`,x:7265,y:5948,id:`tD3`}",      # к #200012
         "{k:`spinotrode-reactivation`,x:7148,y:5848,id:`tD4`}",      # два разных спинотрода в 16 ед.
         "{k:`spinotrode-reactivation`,x:7164,y:5848,id:`tD5`}",
         "{k:`contamination-clearance`,x:7354,y:5948,id:`tD6`}",      # и точка трекера 90003 в 6 ед.
         "{k:`chest1`,x:7548,y:5948,id:`tS1`}", "{k:`chest1`,x:7548.4,y:5948.3,id:`tS2`}",  # два id одного сундука
         "{k:`chest1`,x:7650,y:5948,id:`tOTHER`}"]                    # у #200013 свой gg_id
gg_js = "const a=1;export const M=[" + ",".join(objs) + "];function f(){return {k:`x`}}"
(OUT / "gg_chunk.js").write_text(gg_js, encoding="utf-8")

# вики
cats = imp.WIKI_CATS
WIKI_CAT_OF = {1: "chest", 2: "chest", 3: "chest", 4: "chest", 16: "festive-chest", 17: "lost-package", 18: "postbox",
               21: "document", 5: "puzzle", 6: "puzzle", 7: "puzzle", 8: "puzzle", 10: "puzzle", 15: "powerful-adversary",
               12: "contamination-clearance", 14: "rescue-hostages", 26: "commission", 19: "commission", 51: "boss"}
floors = [[], []]
for i, r in enumerate(rows[:-5]):
    t = int(r["type_id"] or 0)
    if t not in WIKI_CAT_OF or rnd.random() < 0.35:
        continue
    jitter = rnd.choice([0.0, 1.0, 2.5, 4.0, 7.0])
    x = float(r["x"]) + jitter
    y = float(r["y"]) - jitter / 2
    sewer = r["layer"] == "sewer" or i % 19 == 0
    pid = imp.TRACKER_ID_BASE + int(r["id"]) if i % 3 == 0 else 5000 + i
    floors[1 if sewer else 0].append([pid, cats.index(WIKI_CAT_OF[t]), round(x / 6144, 6), round(y / 4096, 6)])
floors[0].append([imp.TRACKER_ID_BASE + 99990, 5, 5400 / 6144, 3900 / 4096])   # копия точки трекера
floors[0].append([77001, 5, 5400.5 / 6144, 3900 / 4096])
floors[0].append([77002, 15, 5004 / 6144, 3903 / 4096])                         # ещё к #200010
floors[0].append([99999, 5, 0.5, 0.5])
floors[1].append(["99996", 7, 0.25, 0.25])
floors[0].append([99998, 99, 0.1, 0.1])
floors[0].append([99997, 0, 0.1, 0.1])        # BULK
floors.append([[88888, 23, 0.3, 0.3]])        # третий этаж = канализация
(OUT / "city.json").write_text(json.dumps({"floors": floors}), encoding="utf-8")

# трекер
markers = []
for i, r in enumerate(rows[:-5]):
    if i % 7:
        continue
    t = int(r["type_id"] or 0)
    m = {"id": int(r["id"]), "category": t, "x": float(r["x"]), "y": float(r["y"]),
         "status": rnd.choice(["verified", "community", "disputed", None, r["status"]])}
    if i % 2:
        m["description"] = {"en": "desc en", "ru": "описание" if i % 3 else ""}
    else:
        m["name"] = {"en": "Name EN"}
    markers.append(m)
markers.append({"id": 90001, "category": 2, "x": 1234.5, "y": 2345.5, "status": "community", "description": "plain"})
markers.append({"id": 90003, "category": 12, "x": 5300, "y": 3900, "status": "verified"})
markers.append({"id": 90002, "category": 777, "x": 1, "y": 1})
(OUT / "tracker.json").write_text(json.dumps({"categories": [{"id": 2, "name": {"en": "Basic Chest (tracker)"}},
                                                              {"id": 777, "name": "Weird"}], "markers": markers}),
                                  encoding="utf-8")

# silverpalace.life: коды и задания исследования
dists = list(imp.DISTRICT_EN_CSV)
html = ['<html><body><section class="kinds"><ul>']
for k in range(22):
    html.append(f'<li class="kind x" id="kind-{k}" data-x="1" data-facet="facet{k % 4}"><span>× {1000 + k * 37:,}</span>')
    for d in range(3):
        html.append(f'<a href="?district={d}" class="d">{dists[(k + d) % 12]} <b class="n">{k + d}</b></a>')
    html.append("</li>")
html.append('</ul></section><section><ul class="vaults">')
for d in range(5):
    html.append(f'<h3 class="d"><a href="#">{dists[d].replace("First", "First&#39;s") if d == 4 else dists[d]}</a></h3>')
    mine = [(r, g) for r, g in gg_safe_ids if r["zone"].removeprefix("Канализация · ") == imp.DISTRICT_EN_CSV[dists[d]]]
    for r, g in mine:
        html.append(f'<li><b>{rnd.randint(1000, 9999)}</b> <a href="/map?marker=lockbox-{g[1:]}">map</a></li>')
    html.append(f"<li><b>{1111 * (d + 1)}</b></li>")
    safes_d = [r for r in rows if r["type_id"] == "5" and r["zone"].endswith(imp.DISTRICT_EN_CSV[dists[d]])]
    for r in safes_d[:2]:
        c = imp.hint_code(r)
        if c:
            html.append(f"<li><b>{c}</b></li>")
html.append("</ul></section></body></html>")
(OUT / "life.html").write_text("\n".join(html), encoding="utf-8")

# ---- ожидаемый результат: Python main() с подменой сети
life_text = (OUT / "life.html").read_text(encoding="utf-8")
def fake_get(url):
    if url == imp.LIFE_URL:
        return life_text
    raise RuntimeError("нет сети: " + url)
imp.http_get = fake_get
import svinoponos.exploration as ex
saved = {}
ex.save = lambda data: saved.update(data=data)
imp.PROGRESS = lambda *a: None
for name, extra in [("expected", []), ("expected_items", ["--items"])]:
    imp.main(["--base", str(OUT / "base.csv"), "--out", str(OUT / f"{name}.csv"), "--report", str(Path(tempfile.gettempdir()) / f"{name}_report.txt"),
              "--gg-bundle", str(OUT / "gg_chunk.js"), "--wiki-json", str(OUT / "city.json"),
              "--tracker", str(OUT / "tracker.json")] + extra)
(OUT / "expected_exploration.json").write_text(json.dumps(saved["data"], ensure_ascii=False, indent=1), encoding="utf-8")
print(open(Path(tempfile.gettempdir()) / "expected_report.txt", encoding="utf-8").read())
