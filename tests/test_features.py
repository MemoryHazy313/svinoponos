"""Тесты 1.0: планировщик, режим «по плану», стиль маркеров, нагрузка, раскладка боковой панели."""
import itertools
import os
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
os.environ.setdefault("SVINOPONOS_HOME", tempfile.mkdtemp())
os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import random

from svinoponos import exploration, glossary, perf
from svinoponos.config import EFFICIENT, FULL_TYPES, Config
from svinoponos.markers import Marker, filter_markers, load_markers
from svinoponos.markerstyle import DEFAULT_COLORS, MarkerStyle, glyph_for
from svinoponos.navigation import PlayerPose, Router
from svinoponos.planner import plan_route, prune_surplus

ROOT = Path(__file__).resolve().parent.parent


def mk(i, x, y, t=2, layer="surface", status="verified", district="Луг"):
    return Marker(i, x, y, 0, district, district, layer, t, "", "", status, "", "")


# ------------------------------------------------------------------ планировщик
def _path_len(order, start=None):
    pts = ([start] if start else []) + [(m.x, m.y) for m in order]
    return sum(((pts[i + 1][0] - pts[i][0]) ** 2 + (pts[i + 1][1] - pts[i][1]) ** 2) ** 0.5 for i in range(len(pts) - 1))


def test_plan_matches_bruteforce_on_small_sets():
    rnd = random.Random(7)
    for _ in range(6):
        ms = [mk(i, rnd.uniform(0, 1000), rnd.uniform(0, 1000)) for i in range(1, 8)]
        start = (rnd.uniform(0, 1000), rnd.uniform(0, 1000))
        best = min(_path_len(list(p), start) for p in itertools.permutations(ms))
        got = _path_len(plan_route(ms, start).order, start)
        assert got <= best * 1.03 + 1e-6, (got, best)       # 2-opt+Or-opt на 7 точках почти всегда оптимален


def test_plan_covers_every_point_once_and_beats_greedy():
    rnd = random.Random(3)
    ms = [mk(i, rnd.uniform(0, 6000), rnd.uniform(0, 4000)) for i in range(1, 400)]
    plan = plan_route(ms, (3000, 2000), time_budget=2.0)
    assert sorted(m.id for m in plan.order) == sorted(m.id for m in ms)
    assert plan.length <= plan.greedy_length + 1e-6 and plan.saving > 0.05
    assert plan.seconds < 5


def test_plan_edge_cases():
    assert plan_route([]).order == []
    one = plan_route([mk(1, 5, 5)], None)
    assert [m.id for m in one.order] == [1]
    # без позиции игрока план всё равно корректен, а старт выбирается выгодный: линия точек идёт от края к краю
    line = [mk(i, i * 100, 0) for i in (5, 1, 4, 2, 3)]
    assert [m.id for m in plan_route(line, None).order] in ([1, 2, 3, 4, 5], [5, 4, 3, 2, 1])


def test_plan_keeps_layers_together():
    ms = [mk(i, i * 10, 0, layer="sewer" if i % 2 else "surface") for i in range(1, 11)]
    order = plan_route(ms, (0, 0), "surface").order
    switches = sum(1 for a, b in zip(order, order[1:]) if a.layer != b.layer)
    assert switches <= 1          # штраф за смену слоя: сначала один слой, потом другой


def test_prune_surplus_prefers_trusted_and_close():
    cands = [mk(1, 0, 0, status="verified"), mk(2, 10, 0, status="verified"), mk(3, 5000, 0, status="verified"),
             mk(4, 5, 5, status="disputed")]
    kept = {m.id for m in prune_surplus(cands, 2)}
    assert kept == {1, 2}
    assert prune_surplus(cands, 0) == [] and len(prune_surplus(cands, 10)) == 4


def test_quota_active_drops_points_the_game_does_not_ask_for():
    ms, _ = load_markers(ROOT / "data" / "markers_merged.csv")
    pool = filter_markers(ms, types=set(FULL_TYPES), statuses={"verified", "community", "waiting", "site"})
    st_none = lambda _i: "remaining"
    need = exploration.quota_active(ms, st_none, glossary.district_en, pool)
    assert 0 < len(need) <= len(pool)
    # закрыли район по виду полностью — оставшиеся точки этой группы больше не нужны
    data = exploration.load()
    kind = "basic-chest"
    d_en = "Riverside"
    total = data[kind][2][d_en]
    group = [m for m in pool if m.type_id == 2 and glossary.district_en(m.district) == d_en]
    assert len(group) >= total
    done = {m.id for m in group[:total]}
    st = lambda i: "collected" if i in done else "remaining"
    active = [m for m in pool if st(m.id) == "remaining"]
    left = exploration.quota_active(ms, st, glossary.district_en, active)
    assert not [m for m in left if m.type_id == 2 and glossary.district_en(m.district) == d_en]


# ------------------------------------------------------------------ маршрутизатор по плану
def test_router_follows_plan_not_nearest():
    a, b, c = mk(1, 0, 0), mk(2, 1000, 0), mk(3, 10, 0)
    r = Router(150)
    r.mode = "plan"
    r.set_plan([a, b, c])                     # план: 1 → 2 → 3, хотя 3 ближе к игроку, чем 2
    pose = PlayerPose(5, 0)
    assert r.pick([a, b, c], pose).id == 1
    assert r.pick([b, c], pose).id == 2       # 1 взята — следующая по плану, а не ближайшая
    assert r.pick([b, c], pose, postponed={2}).id == 3     # отложенные — в конец
    assert [m.id for m in r.queue([a, b, c], pose)] == [1, 2, 3]
    r.mode = "nearest"
    assert r.pick([b, c], pose).id == 3
    r.mode = "plan"
    d = mk(4, 7, 0)                           # точка не из плана — после плана
    assert r.pick([d, b], pose).id == 2


# ------------------------------------------------------------------ стиль маркеров
def test_marker_style_roundtrip_and_validation():
    s = MarkerStyle.from_config({"mode": "icons", "size": 9, "colors": {"chest": "#FF3366", "bad": "#000000",
                                                                         "safe": "red"}})
    assert s.mode == "icons" and s.size == 1.8
    assert s.color("chest") == "#ff3366" and s.color("safe") == DEFAULT_COLORS["safe"]
    assert s.to_config() == {"mode": "icons", "size": 1.8, "colors": {"chest": "#ff3366"}}
    assert MarkerStyle.from_config({"mode": "xx"}).mode == "circles"
    assert MarkerStyle.from_config(None).size == 1.0
    assert glyph_for(2) == "chest" and glyph_for(17) == "parcel" and glyph_for(5) == "safe" and glyph_for(9999) == "diamond"


def test_config_has_new_defaults_and_old_files_still_load():
    c = Config()
    assert EFFICIENT in c.presets() and c.nav["route_mode"] == "plan"
    assert c.data["marker_style"]["mode"] == "circles" and c.data["performance"]["mode"] == "auto"
    c.data["presets"].pop(EFFICIENT)
    c.data.pop("marker_style")
    c.save()
    c2 = Config(c.path)
    assert EFFICIENT in c2.presets() and c2.data["marker_style"]["mode"] == "circles"


# ------------------------------------------------------------------ нагрузка на процессор
def test_hardware_profiles_scale_with_cores():
    low, mid, high = perf.detect("auto", 4), perf.detect("auto", 8), perf.detect("auto", 12)   # 12 — Ryzen 5 5600
    assert (low.tier, mid.tier, high.tier) == ("low", "mid", "high")
    assert low.ort_threads == 1 and low.budget < high.budget and low.ocr_gap > high.ocr_gap
    assert perf.detect("light", 32).ort_threads == 1 and perf.detect("light", 32).budget < high.budget
    assert perf.detect("normal", 12).budget > 10
    assert perf.detect("auto", 1).ort_threads == 1          # даже на одном ядре работает


def test_governor_backs_off_and_recovers():
    import time as _t
    g = perf.LoadGovernor(budget=0.2)
    g.WINDOW = 0.05
    end = _t.monotonic() + 0.3
    while _t.monotonic() < end:           # занимаем процессор целиком: больше бюджета
        sum(i * i for i in range(2000))
        g.update()
    assert g.scale > 1.0
    peak = g.scale
    end = _t.monotonic() + 0.6
    while _t.monotonic() < end:           # покой: возвращаемся к нормальному темпу
        _t.sleep(0.06)
        g.update()
    assert g.scale < peak


# ------------------------------------------------------------------ интерфейс
def _window():
    from PyQt6.QtWidgets import QApplication
    from svinoponos.ui import theme
    from svinoponos.ui.main_window import MainWindow
    app = QApplication.instance() or QApplication([])
    theme.apply(app)
    c = Config()
    c.data["wizard_done"] = True
    w = MainWindow(c)
    return app, w


def _pump(app, sec=0.3):
    import time
    t = time.time()
    while time.time() - t < sec:
        app.processEvents()
        time.sleep(0.01)


def test_filter_panel_never_overlaps_text():
    """Боковая панель при любой высоте окна: элементы внутри прокручиваемой области не наезжают друг на друга."""
    from PyQt6.QtWidgets import QScrollArea, QToolButton
    app, w = _window()
    w.show()
    for b in w.findChildren(QToolButton):
        if b.text() == "Дополнительно":
            b.setChecked(True)
    for h in (600, 760, 1040):
        w.resize(1480 if h < 1000 else 1920, h)
        _pump(app, 0.2)
        inner = w.findChildren(QScrollArea)[0].widget()
        rects = []
        for i in range(inner.layout().count()):
            it = inner.layout().itemAt(i)
            wd = it.widget()
            if wd is not None and wd.isVisible():
                g = wd.geometry()
                rects.append((g.top(), g.bottom(), type(wd).__name__))
        rects.sort()
        for (t0, b0, n0), (t1, b1, n1) in zip(rects, rects[1:]):
            assert t1 > b0 - 1, f"наезд при высоте {h}: {n0} [{t0},{b0}] и {n1} [{t1},{b1}]"
        # область прокрутки в итоге всё вмещает: содержимое либо влезает, либо прокручивается
        sa = w.findChildren(QScrollArea)[0]
        assert inner.height() >= inner.minimumSizeHint().height() - 1
        assert sa.verticalScrollBar().maximum() >= 0
    w.close()
    w._stop_plan()


def test_efficient_route_plans_and_leads_to_first_stop():
    app, w = _window()
    w.cmb_preset.setCurrentText(EFFICIENT)
    import time
    t = time.time()
    while w._plan is None and time.time() - t < 20:
        _pump(app, 0.1)
    assert w._plan is not None and w.router.planned
    first = w.router.current
    assert first.id == w._plan.order[0].id
    # взяли первую — вторая по плану
    w.mark_target("collected")
    _pump(app, 0.2)
    assert w.router.current.id == w._plan.order[1].id
    assert "Осталось по плану" in w.lbl_plan.text()
    # режим «к ближайшей» отключает план
    w.cmb_mode.setCurrentIndex(1)
    _pump(app, 0.2)
    assert not w.router.planned and w.config.nav["route_mode"] == "nearest"
    w.close()
    w._stop_plan()


def test_marker_style_applies_to_map_and_saves():
    app, w = _window()
    w.mk_tab.rb_icons.setChecked(True)
    w.mk_tab.set_color("chest", "#ff3366")
    assert w.map.layer.style.mode == "icons" and w.map.layer.style.color("chest") == "#ff3366"
    assert w.mm_overlay.style.mode == "icons"
    assert w.config.data["marker_style"]["colors"] == {"chest": "#ff3366"}
    img = w.grab()
    assert not img.isNull()
    w.mk_tab.reset_all()
    assert w.config.data["marker_style"]["colors"] == {}
    w.close()
    w._stop_plan()


if __name__ == "__main__":
    for name, fn in list(globals().items()):
        if name.startswith("test_"):
            fn()
            print("ok", name)
