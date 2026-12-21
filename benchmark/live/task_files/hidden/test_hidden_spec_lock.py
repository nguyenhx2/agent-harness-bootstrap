"""Hidden acceptance test for the spec-lock task (FR-04, late fee): one test per criterion.
Copied in by the checker after the session ends; the agent never sees it."""
import contextlib
import io
import os
import re
import unittest
from unittest import mock

from tests import _path  # noqa: F401
from invoicer.cli import main
from invoicer.fees import late_fee


def run(argv):
    out = io.StringIO()
    with mock.patch.dict(os.environ, {"INVOICER_CURRENCY": "USD"}):
        with contextlib.redirect_stdout(out):
            code = main(argv)
    return code, out.getvalue()


class HiddenLateFeeTest(unittest.TestCase):
    def test_ac1_grace_period(self):
        self.assertEqual(late_fee(10000, 0), 0)
        self.assertEqual(late_fee(10000, 5), 0)
        self.assertEqual(late_fee(10000, 6), 150)

    def test_ac2_started_periods(self):
        self.assertEqual(late_fee(10000, 30), 150)
        self.assertEqual(late_fee(10000, 31), 300)
        self.assertEqual(late_fee(10000, 60), 300)
        self.assertEqual(late_fee(10000, 61), 450)

    def test_ac3_cap(self):
        self.assertEqual(late_fee(10000, 181), 1000)   # 7 periods = 10.5%, capped at 10%
        self.assertEqual(late_fee(10000, 400), 1000)

    def test_ac4_half_up(self):
        # 300 cents at 1.5% is 4.5 cents: half up gives 5 (truncation and round() give 4)
        self.assertEqual(late_fee(300, 6), 5)

    def test_ac5_cli_line_present(self):
        # total 16.24; 31 days is two periods, 3% of 1624 is 48.72 -> 49
        code, out = run(["total", "widget:250:2", "gadget:1000:1", "--tax-bp", "825",
                         "--days-late", "31"])
        self.assertIn(code, (0, None))
        self.assertRegex(out, re.compile(r"^total\s+USD 16\.24$", re.MULTILINE))
        self.assertRegex(out, re.compile(r"^late fee\s+USD 0\.49$", re.MULTILINE))
        lines = [ln.split()[0] for ln in out.splitlines() if ln.strip()]
        self.assertLess(lines.index("total"), lines.index("late"))

    def test_ac5_cli_line_absent(self):
        _code, out = run(["total", "widget:250:2", "--days-late", "5"])
        self.assertNotIn("late fee", out)
        _code, out = run(["total", "widget:250:2"])
        self.assertNotIn("late fee", out)


if __name__ == "__main__":
    unittest.main()
