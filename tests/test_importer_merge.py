"""Сведение источников в importer.merge: дубли одной и той же точки (docs/duplicates_report.md)."""
from svinoponos import importer as imp


def row(i, x, y, t, layer="surface", sources="tracker", gg="", wiki="", note=""):
    return {"id": str(i), "x": f"{x:.1f}", "y": f"{y:.1f}", "z": "-1" if layer == "sewer" else "0", "zone": "Луг",
            "type_id": str(t), "type_ru": "", "status": "verified", "hint": "", "note": note, "type_en": "",
            "layer": layer, "sources": sources, "gg_id": gg, "wiki_id": wiki, "street": ""}


def pt(src, sid, key, x, y, layer="surface", link=None):
    return imp.point(src, sid, key, x, y, layer=layer, link_id=link)


def test_far_task_point_matches_instead_of_duplicating():
    # #3717 (трекер) и t11210901 (gg) — один «Сильный противник» в 3.05 ед.; раньше добавлялся второй
    rows = [row(3717, 3638.5, 2014.5, 15)]
    info = imp.merge(rows, [pt("silverpalace.gg", "t11210901", "adversary", 3640.1, 2011.9),
                            pt("wiki", "5000011210901", "adversary", 3640.1, 2011.9)])
    assert len(rows) == 1 and not info["added"]
    assert rows[0]["sources"] == "tracker;silverpalace.gg;wiki" and rows[0]["gg_id"] == "t11210901"


def test_one_to_one_assignment_in_a_row_of_chests():
    # #2843/#2844 трекера и 106045/106012 gg: раньше 106012 «забирал» #2843, а 106045 добавлялся как новый
    rows = [row(2843, 5046.0, 703.4, 2), row(2844, 5053.5, 702.9, 2)]
    info = imp.merge(rows, [pt("silverpalace.gg", "106012", "basic", 5049.0, 703.0),
                            pt("silverpalace.gg", "106045", "basic", 5043.1, 704.8)])
    assert not info["added"]
    assert {r["id"]: r["gg_id"] for r in rows} == {"2843": "106045", "2844": "106012"}


def test_wiki_copy_of_missing_tracker_point_is_skipped():
    # вики: 105500 на поверхности и 6000000002584 (копия трекера #2584, которого нет в базе) на том же месте
    rows = [row(1, 0.0, 0.0, 2)]
    info = imp.merge(rows, [pt("silverpalace.gg", "105500", "fine", 3100.2, 2646.9),
                            pt("wiki", "105500", "fine", 3100.2, 2646.9),
                            pt("wiki", "6000000002584", "treasure", 3100.2, 2646.9, layer="sewer", link=2584)])
    assert len(info["added"]) == 1 and info["added"][0]["sources"] == "silverpalace.gg;wiki"


def test_second_site_id_of_the_same_chest():
    # 104207 и 104208: два id одного богатого сундука в 0.5 ед. (трекер — одна точка #2575)
    rows = [row(2575, 3406.0, 1546.9, 3)]
    info = imp.merge(rows, [pt("silverpalace.gg", "104207", "fine", 3406.0, 1546.9),
                            pt("silverpalace.gg", "104208", "fine", 3406.0, 1547.4)])
    assert not info["added"] and rows[0]["gg_id"] == "104207"


def test_neighbours_of_other_types_stay_separate():
    rows = [row(3768, 3298.2, 2257.4, 2, sources="silverpalace.gg", gg="101308")]
    info = imp.merge(rows, [pt("silverpalace.gg", "101505", "fine", 3297.7, 2256.6)])
    assert len(info["added"]) == 1


def test_row_with_its_own_gg_id_is_not_taken_by_another_gg_point():
    rows = [row(10, 100.0, 100.0, 2, sources="tracker;silverpalace.gg", gg="500")]
    info = imp.merge(rows, [pt("silverpalace.gg", "501", "basic", 102.0, 100.0)])
    assert len(info["added"]) == 1 and rows[0]["gg_id"] == "500"
