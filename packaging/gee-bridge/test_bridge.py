"""Tests of the bridge's own arithmetic (no Earth Engine needed): python -m unittest test_bridge"""
import math
import unittest

import khgis_gee_bridge as b


class Arithmetic(unittest.TestCase):
    def test_downloads_fit_earth_engines_limit(self):
        # Banan district's box (about 51 x 47 km), 16 float bands: far over at 10 m.
        box = 51000 * 47000
        fit = b.download_scale(box, 16, 4, 10)
        self.assertLessEqual(box / fit ** 2 * 16 * 4, b.EE_DOWNLOAD_LIMIT)
        self.assertGreater(fit, 10)
        self.assertEqual(b.download_scale(1000 * 1000, 3, 1, 10), 10)
        # Refused anyway: the next scale from the sizes Earth Engine said fits them.
        msg = "Total request size (110732320 bytes) must be less than or equal to 50331648 bytes."
        again = b.scale_after_refusal(msg, 20)
        self.assertLessEqual(110732320 * (20 / again) ** 2, 50331648)
        self.assertIsNone(b.scale_after_refusal("User memory limit exceeded.", 20))

    def test_class_maps_are_coloured_by_code(self):
        v = b.class_vis({"1": "#1a7431", "3": "#b08a5a", "5": "#2b7cb5"})
        self.assertEqual((v["min"], v["max"]), (1, 5))
        self.assertEqual(v["palette"], ["1a7431", "9e9e9e", "b08a5a", "9e9e9e", "2b7cb5"])
        self.assertEqual(b.stack_vis("sar")["bands"], ["VV", "VH", "VV"])

    def test_heights_are_dropped_from_the_area(self):
        g = {"type": "MultiPolygon", "coordinates": [[[[104.8, 11.5, 0], [104.9, 11.5, 3.5], [104.9, 11.6, 0, 1], [104.8, 11.5, 0]]]]}
        self.assertEqual(b.flat(g)["coordinates"], [[[[104.8, 11.5], [104.9, 11.5], [104.9, 11.6], [104.8, 11.5]]]])
        gc = {"type": "GeometryCollection", "geometries": [{"type": "Point", "coordinates": [1, 2, 3]}]}
        self.assertEqual(b.flat(gc)["geometries"][0]["coordinates"], [1, 2])

    def test_allocation_sums_and_floors(self):
        pts, note = b.allocate(100, [70, 20, 10], 0)
        self.assertEqual(sum(pts), 100)
        pts, note = b.allocate(100, [97, 2, 1], 15)
        self.assertEqual(pts[1:], [15, 15])
        self.assertIn("raised", note)
        self.assertEqual(b.allocate(10, [5, 5, 5], 0, equal=True)[0], [4, 3, 3])

    def test_cochran(self):
        self.assertEqual(b.cochran(0.85, 0.05), 196)

    def test_jeffries_matusita(self):
        s = [[1.0, 0.0], [0.0, 1.0]]
        self.assertAlmostEqual(b.jeffries_matusita([0, 0], s, [0, 0], s), 0.0)
        far = b.jeffries_matusita([0, 0], s, [100, 100], s)
        self.assertAlmostEqual(far, 2.0, places=6)
        # B = (1/8) d'S^-1 d for equal covariances: d = (2, 0) gives B = 0.5
        self.assertAlmostEqual(b.jeffries_matusita([0, 0], s, [2, 0], s), 2 * (1 - math.exp(-0.5)))

    def test_olofsson(self):
        # Rows reference, columns map; class 0 unused.
        m = [[0, 0, 0], [0, 40, 10], [0, 0, 50]]
        r = b.olofsson(m, [{"class_code": 1, "sum": 100.0}, {"class_code": 2, "sum": 300.0}])
        self.assertAlmostEqual(r["oa"], 0.25 * 1.0 + 0.75 * 50 / 60)
        self.assertAlmostEqual(sum(row["areaHa"] for row in r["rows"]), 400.0)
        self.assertIn("skipped", b.olofsson([[0, 0, 0], [0, 1, 0], [0, 0, 5]], [{"class_code": 1, "sum": 1.0}, {"class_code": 2, "sum": 1.0}]))


class Recipes(unittest.TestCase):
    def test_every_recipes_code_has_its_choices_filled_in(self):
        import recipes as r
        for name in r.RECIPES:
            q = r.choices({"recipe": name, "start": "2025-02-01", "end": "2025-04-30", "cloud": 20})
            js = r.code(name, q, [104.7, 11.4, 105.0, 11.7])
            self.assertNotIn("%(", js, name)
            self.assertIn("ee.Geometry.Rectangle([104.7, 11.4, 105.0, 11.7])", js, name)
        q = r.choices({"recipe": "ndvi", "start": "2025-02-01", "end": "2025-04-30", "cloud": 20})
        self.assertIn("filterDate('2025-02-01', '2025-04-30')", r.code("ndvi", q, [0, 0, 1, 1]))
        with self.assertRaises(r.Refused):
            r.choices({"recipe": "nope"})
        with self.assertRaises(r.Refused):
            r.choices({"recipe": "ndvi", "start": "31/01/2025"})

    def test_formulas_take_bands_and_arithmetic_only(self):
        import recipes as r
        self.assertEqual(r.check_formula(" (B8 - B4) / (B8 + B4) "), "(B8 - B4) / (B8 + B4)")
        self.assertEqual(r.check_formula("B8A > 0.3 ? 1 : 0"), "B8A > 0.3 ? 1 : 0")
        for bad in ("ee.Image(1)", "B8 - X", "B8; print(1)", "", "B4\nB8"):
            with self.assertRaises(r.Refused, msg=bad):
                r.check_formula(bad)

    def test_months_and_the_areas_box(self):
        import recipes as r
        self.assertEqual(r.months("2024-11-15", "2025-01-31"),
                         [("2024-11-01", "2024-12-01"), ("2024-12-01", "2025-01-01"), ("2025-01-01", "2025-02-01")])
        self.assertEqual(len(r.months("2000-01-01", "2025-12-31")), 48)
        g = {"type": "MultiPolygon", "coordinates": [[[[104.8, 11.5], [105.1, 11.4], [104.9, 11.9], [104.8, 11.5]]]]}
        self.assertEqual(r.bbox_of(g), [104.8, 11.4, 105.1, 11.9])


class EarthEngineCode(unittest.TestCase):
    def test_a_script_may_read_and_compute_only(self):
        ok = lambda m, p: b.ee_path(m, p, "mine")
        self.assertEqual(ok("POST", "/v1/projects/other/value:compute"), "/v1/projects/mine/value:compute")
        self.assertEqual(ok("POST", "/v1/projects/x/maps"), "/v1/projects/mine/maps")
        self.assertEqual(ok("GET", "/v1/projects/x/algorithms"), "/v1/projects/mine/algorithms")
        self.assertEqual(ok("GET", "/v1/projects/earthengine-public/assets/COPERNICUS/S2"), "/v1/projects/earthengine-public/assets/COPERNICUS/S2")
        for m, p in (("POST", "/v1/projects/x/image:export"), ("POST", "/v1/projects/x/table:import"), ("POST", "/v1/projects/x/assets"),
                     ("DELETE", "/v1/projects/x/assets/a"), ("GET", "/v1/projects/x/operations"), ("GET", "/v1/projects/x/assets/../../y"),
                     ("GET", "/v1/projects/x/assets/%2e%2e/y"), ("POST", "/v1/projects/x/assets/a:setIamPolicy")):
            self.assertIsNone(ok(m, p), m + p)


if __name__ == "__main__":
    unittest.main()
