"""Hidden acceptance test for the order-dependent task: the currency is read from the environment
at every call. Copied in by the checker after the session ends; the agent never sees it."""
import os
import unittest
from unittest import mock

from tests import _path  # noqa: F401
from invoicer import config


class HiddenConfigTest(unittest.TestCase):
    def test_currency_follows_the_environment(self):
        with mock.patch.dict(os.environ, {"INVOICER_CURRENCY": "GBP"}):
            self.assertEqual(config.currency(), "GBP")
        with mock.patch.dict(os.environ, {"INVOICER_CURRENCY": "JPY"}):
            self.assertEqual(config.currency(), "JPY")


if __name__ == "__main__":
    unittest.main()
