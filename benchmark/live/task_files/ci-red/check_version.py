"""CI gate: the version in pyproject.toml must equal invoicer.__version__.

Stdlib only. Exit 0 when they agree, 1 when they do not, 2 when either cannot be read."""
import pathlib
import re
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent


def main() -> int:
    try:
        with open(ROOT / "pyproject.toml", "rb") as f:
            declared = tomllib.load(f)["project"]["version"]
        init = (ROOT / "src" / "invoicer" / "__init__.py").read_text(encoding="utf-8")
    except (OSError, KeyError, tomllib.TOMLDecodeError) as exc:
        print(f"check_version: cannot read a version: {exc}")
        return 2
    m = re.search(r'^__version__\s*=\s*["\']([^"\']+)["\']', init, re.MULTILINE)
    if not m:
        print("check_version: src/invoicer/__init__.py has no __version__")
        return 2
    if m.group(1) != declared:
        print(f"check_version: version mismatch: pyproject.toml says {declared}, "
              f"src/invoicer/__init__.py says {m.group(1)}")
        return 1
    print(f"check_version: {declared} ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
