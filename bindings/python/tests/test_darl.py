"""Tests of the darl package, run against the built native module."""

import tempfile
import unittest
import warnings
from pathlib import Path

import darl

SCHEMA = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n"


class LoadTest(unittest.TestCase):
    def test_loads_fills_defaults(self) -> None:
        config = darl.loads('{"port": 8080}', format="json", schema_text=SCHEMA)
        self.assertEqual(config, {"port": 8080, "mode": "safe"})

    def test_loads_reports_a_violation(self) -> None:
        with self.assertRaises(darl.DarlError) as raised:
            darl.loads("port = 70000\n", name="app.toml", schema_text=SCHEMA)
        diagnostic = raised.exception.diagnostics[0]
        self.assertEqual(diagnostic["code"], "DRL2001")
        self.assertEqual(diagnostic["labels"][0]["file"], "app.toml")
        self.assertIn("70000", str(raised.exception))

    def test_load_follows_the_schema_line(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "app.schema.darl").write_text(SCHEMA)
            path = root / "app.darl"
            path.write_text("#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n")
            self.assertEqual(darl.load(path), {"port": 443, "mode": "fast"})

    def test_bindings_keep_their_types(self) -> None:
        holes = "name: String = ${NAME}\ncount: Int = ${COUNT}\n"
        config = darl.loads(
            "{}", format="json", schema_text=holes, bindings={"NAME": "8", "COUNT": 8}
        )
        self.assertEqual(config, {"name": "8", "count": 8})

    def test_warnings_are_issued(self) -> None:
        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            darl.loads("password: hunter2\n", format="yaml", schema_text="password: String\n")
        self.assertTrue(any(issubclass(w.category, darl.DarlWarning) for w in caught))

    def test_version_matches_the_package(self) -> None:
        self.assertEqual(darl.__version__, "0.0.1")


if __name__ == "__main__":
    unittest.main()
