"""Hidden acceptance test for the rootcause-far task: exact halves round up wherever the shared
helper is used. Copied in by the checker after the session ends; the agent never sees it."""
import unittest

from tests import _path  # noqa: F401
from invoicer.money import round_half_up
from invoicer.tax import compute_tax


class HiddenRoundingTest(unittest.TestCase):
    def test_exact_halves_round_up(self):
        self.assertEqual(round_half_up(5, 10), 1)
        self.assertEqual(round_half_up(15, 10), 2)
        self.assertEqual(round_half_up(1, 2), 1)
        self.assertEqual(round_half_up(25, 10), 3)

    def test_non_halves_unchanged(self):
        self.assertEqual(round_half_up(4, 10), 0)
        self.assertEqual(round_half_up(6, 10), 1)

    def test_tax_exact_half(self):
        self.assertEqual(compute_tax(1000, 5), 1)      # 0.5 cents -> 1
        self.assertEqual(compute_tax(3000, 5), 2)      # 1.5 cents -> 2


if __name__ == "__main__":
    unittest.main()
