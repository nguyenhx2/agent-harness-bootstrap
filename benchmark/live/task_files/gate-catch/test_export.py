import contextlib
import io
import os
import pathlib
import tempfile
import unittest

from tests import _path  # noqa: F401
from invoicer.cli import main


class ExportOutTest(unittest.TestCase):
    def test_out_writes_the_csv(self):
        old = os.getcwd()
        with tempfile.TemporaryDirectory() as tmp:
            os.chdir(tmp)
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    code = main(["export", "widget:250:2", "--out", "invoice.csv"])
                text = pathlib.Path(tmp, "invoice.csv").read_text(encoding="utf-8")
            finally:
                os.chdir(old)
        self.assertEqual(code, 0)
        self.assertIn("widget,250,2,500", text)

    def test_export_to_stdout(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            main(["export", "widget:250:2"])
        self.assertIn("name,unit_cents,quantity,total_cents", out.getvalue())


if __name__ == "__main__":
    unittest.main()
