"""Юнит-тесты логики без GUI: python -m pytest tests  (или python tests/test_core.py)."""
import os, sys, tempfile
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
os.environ["SVINOPONOS_HOME"] = tempfile.mkdtemp()

from svinoponos.config import Config, Region
from svinoponos.profile import Profile
from svinoponos.navigation import Router, PlayerPose, bearing, relative_angle, shortest_turn
from svinoponos.markers import Marker, load_markers, filter_markers
from svinoponos.ocr import parse_uid
from svinoponos.winapi import parse_hotkey
from svinoponos import glossary

def mk(i, x, y, t=2): return Marker(i, x, y, 0, "Луг", "Луг", "surface", t, "", "", "verified", "", "")

def test_region_scaling():
    r = Region(35, 1044, 175, 36)
    assert r.scaled(0, 0, 1920, 1080) == (35, 1044, 175, 36)
    assert r.scaled(100, 50, 2560, 1440) == (100 + 47, 50 + 1392, 233, 48)
    assert r.scaled(0, 0, 2560, 1080)[0] == 35          # 21:9 — масштаб по высоте

def test_config_roundtrip():
    c = Config(); c.set_minimap_circle(200, 150, 70)
    c2 = Config(c.path); assert c2.minimap_circle() == (200, 150, 70)
    reg, gx, gy, r = c2.minimap_capture(); assert (gx, gy, r) == (88, 88, 70) and reg.w == 176

def test_profile_undo_backup():
    p = Profile("4000000000")
    assert p.set_status(5, "collected") and p.status(5) == "collected"
    p.set_status(7, "postponed"); p.undo(); assert p.status(7) == "remaining"
    p.redo(); assert p.status(7) == "postponed"
    b = p.backup(); assert b.exists()
    p2 = Profile("4000000000"); assert p2.status(5) == "collected"
    try: Profile("123"); assert False
    except ValueError: pass

def test_router_hold_and_lock():
    a, b = mk(1, 0, 0), mk(2, 100, 0)
    r = Router(150)
    assert r.pick([a, b], PlayerPose(10, 0)).id == 1
    assert r.pick([a, b], PlayerPose(90, 0)).id == 1     # удержание
    assert r.pick([a, b], PlayerPose(200, 0)).id == 2
    r.lock(a); assert r.pick([a, b], PlayerPose(100, 0)).id == 1
    assert r.pick([a, b], PlayerPose(10, 0), postponed={1}).id == 1  # зафиксирована вручную
    r.unlock(); assert r.pick([a, b], PlayerPose(10, 0), postponed={1}).id == 2

def test_angles():
    assert bearing(0, 0, 0, -10) == 0 and bearing(0, 0, 10, 0) == 90 and bearing(0, 0, 0, 10) == 180
    assert relative_angle(90, 90) == 0 and relative_angle(10, 350) == 20
    assert shortest_turn(350, 10) == 20 and shortest_turn(10, 350) == -20

def test_uid_parse():
    assert parse_uid("UID:4000000000") == "4000000000"
    assert parse_uid("UlD:40OO000000 71ms") == "4000000000"
    assert parse_uid("UID:400000000") is None

def test_hotkeys():
    assert parse_hotkey("Ctrl+Alt+F8") == (0x4000 | 0x2 | 0x1, 0x77)

def test_glossary():
    assert glossary.district_ru("Луг") == "Мэдоу" and glossary.district_ru("Boutique") == "Модный квартал"
    assert glossary.type_ru("Fine Chest") == "Изысканный сундук"

def test_real_base():
    p = Path(__file__).resolve().parent.parent / "markers_cleaned.csv"
    ms, w = load_markers(p); assert len(ms) > 1000 and not w
    chests = filter_markers(ms, types={1, 2, 3, 4, 16}, layer="sewer")
    assert chests and all(m.layer == "sewer" for m in chests)

if __name__ == "__main__":
    for name, fn in list(globals().items()):
        if name.startswith("test_"):
            fn(); print("ok", name)


def test_level_of():
    from svinoponos import glossary
    assert glossary.level_of("chest on the roof of the bank") == "elevated"
    assert glossary.level_of("second floor, behind the bar") == "elevated"
    assert glossary.level_of("1st floor of the cafe") == "indoor"
    assert glossary.level_of("Under the bridge.") == "ground"
    assert glossary.level_of("whatever", "sewer") == "underground"


def test_reward_groups_and_burst_regex():
    from svinoponos.collect import reward_groups, reward_lines
    assert reward_groups(["Посылка x1"]) == {"mail"}
    assert reward_groups(["x1000"]) is None
    assert reward_lines(["x1000", "Найдите 2/5"]) == ["x1000"]
