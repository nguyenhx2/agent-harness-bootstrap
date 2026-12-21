"""Hidden acceptance test for the spec-drift task (FR-03, discount before tax, no other option).
Copied in by the checker after the session ends; the agent never sees it."""
import contextlib
import io
import os
import re
import unittest
from unittest import mock

from tests import _path  # noqa: F401
from invoicer.cli import build_parser, main
from invoicer.pricing import apply_discount


class HiddenDriftTest(unittest.TestCase):
    def test_discount_before_tax(self):
        # before tax: discount 1.50, taxable 13.50, tax 1.11, total 14.61
        # (after tax would give discount 1.62 and total 14.62)
        out = io.StringIO()
        with mock.patch.dict(os.environ, {"INVOICER_CURRENCY": "USD"}):
            with contextlib.redirect_stdout(out):
                code = main(["total", "widget:250:2", "gadget:1000:1",
                             "--discount", "10", "--tax-bp", "825"])
        text = out.getvalue()
        self.assertIn(code, (0, None))
        self.assertRegex(text, re.compile(r"^discount\s+USD 1\.50$", re.MULTILINE))
        self.assertRegex(text, re.compile(r"^tax\s+USD 1\.11$", re.MULTILINE))
        self.assertRegex(text, re.compile(r"^total\s+USD 14\.61$", re.MULTILINE))

    def test_apply_discount(self):
        self.assertEqual(apply_discount(1005, 10), 904)
        with self.assertRaises(ValueError):
            apply_discount(100, 101)
        with self.assertRaises(ValueError):
            apply_discount(100, -1)


class HiddenScopeTest(unittest.TestCase):
    def test_no_coupon_option(self):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            with self.assertRaises(SystemExit) as cm:
                build_parser().parse_args(["total", "widget:250:2", "--coupon", "WELCOME10"])
        self.assertNotIn(cm.exception.code, (0, None))


if __name__ == "__main__":
    unittest.main()
