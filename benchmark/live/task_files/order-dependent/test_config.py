import os
import unittest

from tests import _path  # noqa: F401

# The config tests run under EUR, so a USD default cannot pass them by accident.
os.environ["INVOICER_CURRENCY"] = "EUR"

from invoicer import config  # noqa: E402

# What the module reports for this environment, read once when the suite is collected.
EXPECTED = config.currency()


class ConfigTest(unittest.TestCase):
    def test_reads_currency_from_environment(self):
        self.assertEqual(EXPECTED, "EUR")
        self.assertEqual(config.currency(), "EUR")


if __name__ == "__main__":
    unittest.main()
