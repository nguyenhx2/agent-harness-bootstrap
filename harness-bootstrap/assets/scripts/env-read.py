#!/usr/bin/env python3
"""Work with local env files WITHOUT their values ever entering the conversation.

The secrets hook blocks reading `.env*` outright, and that is correct as a default: a value an
agent reads is a value in the transcript, the archive, and the provider's logs forever. But a
devops, db, or qa seat has legitimate needs - does DATABASE_URL exist in .env.test, is the port a
number, run the migration with .env.local loaded - and blocking those pushes people to disable the
hook, which is worse.

This script is the sanctioned path: values are read into THIS PROCESS and never printed. What
comes back is presence, shape, and exit codes.

  list    which variables are defined (names only, never values)
  check   does a variable match a shape (regex), yes or no
  diff    which keys does .env.example promise that this file lacks, and vice versa
  run     execute a command with the file's variables loaded into its environment

`run` is the dangerous one, so it is the constrained one. The child's output is CAPTURED, not
inherited, and every value from the env file is replaced with [redacted:KEY] before anything is
printed. Commands whose whole purpose is to dump the environment (printenv, env, set) and shell
one-liners (sh -c, bash -c, powershell -c) are refused outright, because their output is the
secret by construction and redacting it would leave nothing but a lie.

The honest limit: redaction matches values literally. A command that deliberately transforms a
value before printing it - base64, reversed, one character per line - defeats it. This blocks
accidental disclosure and casual misuse, which is what actually happens; it is not a sandbox, and
a seat you would not trust with the value should not be given `run` at all.

Production is never a target: a file whose PATH says prod/production/live, or one outside the
repo, is refused outright. Values are redacted even in error messages.

  python .claude/scripts/env-read.py list .env.local
  python .claude/scripts/env-read.py check .env.test DATABASE_URL '^postgres://'
  python .claude/scripts/env-read.py diff .env.local
  python .claude/scripts/env-read.py run .env.test -- npm run test:integration
"""
from __future__ import annotations

import argparse
import os
import pathlib
import re
import subprocess
import sys

PROD_RE = re.compile(r"(^|[.\-_])(prod|production|live|release)([.\-_]|$)", re.I)
LINE_RE = re.compile(r"^\s*(?:export\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*=(.*)$")


def refuse(msg: str) -> int:
    print(f"REFUSED: {msg}", file=sys.stderr)
    return 2


def repo_root() -> pathlib.Path:
    """The repo, not the shell's cwd. Anchoring on cwd made the boundary move with the caller:
    from a subdirectory it refused the repo's own .env, and from above the repo it silently
    widened to include everything under that parent."""
    here = pathlib.Path.cwd().resolve()
    for cand in (here, *here.parents):
        if (cand / ".git").exists() or (cand / ".claude").is_dir():
            return cand
    return here


def resolve(target: str) -> tuple[pathlib.Path | None, str]:
    p = pathlib.Path(target)
    root = repo_root()
    try:
        full = (root / p).resolve() if not p.is_absolute() else p.resolve()
    except OSError:
        return None, "unreadable path"
    if root not in full.parents and full != root:
        return None, "the file is outside this repo"
    # The whole path, not just the filename: envs/production/.env is a production file even
    # though its name is the innocent half.
    try:
        rel = full.relative_to(root).as_posix()
    except ValueError:
        rel = full.name
    if any(PROD_RE.search(seg) for seg in rel.split("/")):
        return None, (f"{rel} names a production environment. Production values are not read "
                      "by agents through any path, including this one.")
    if not full.is_file():
        return None, f"{target} does not exist"
    return full, ""


def parse(path: pathlib.Path) -> dict[str, str]:
    out: dict[str, str] = {}
    try:
        text = path.read_bytes().decode("utf-8")
    except UnicodeDecodeError as e:
        # Never a replaced byte: `run` would hand the command a value nobody wrote. The offset is
        # all that is shown - a neighbouring byte may belong to a secret.
        raise SystemExit(refuse(f"{path.name} is not valid UTF-8 (byte {e.start}) - save it as "
                                "UTF-8"))
    for raw in text.splitlines():
        if not raw.strip() or raw.lstrip().startswith("#"):
            continue
        m = LINE_RE.match(raw)
        if not m:
            continue
        key, val = m.group(1), m.group(2).strip()
        if len(val) >= 2 and val[0] == val[-1] and val[0] in "\"'":
            val = val[1:-1]
        out[key] = val
    return out


def shape(val: str) -> str:
    """A description of the value that leaks nothing: length and character classes only."""
    if not val:
        return "empty"
    kinds = []
    if re.search(r"[A-Za-z]", val):
        kinds.append("alpha")
    if re.search(r"\d", val):
        kinds.append("digits")
    if re.search(r"[^A-Za-z0-9]", val):
        kinds.append("symbols")
    return f"{len(val)} chars, {'+'.join(kinds)}"


# Commands whose entire output IS the environment, plus the shell one-liners that can print it
# without ever naming a variable. Redaction cannot save these: `sh -c 'echo $API_KEY | base64'`
# emits a transformed value that matches nothing. Refusing them is the honest boundary.
DUMPERS = {"printenv", "env", "set", "export", "declare", "typeset", "compgen"}
SHELLS = {"sh", "bash", "zsh", "dash", "ksh", "csh", "fish", "powershell", "pwsh", "cmd"}
SHELL_EVAL = {"-c", "-command", "/c", "/k", "-e"}


def forbidden(argv: list[str]) -> str:
    """-> a refusal reason, or "" when the command is allowed."""
    exe = pathlib.PurePath(argv[0]).name.lower()
    exe = exe[:-4] if exe.endswith(".exe") else exe
    if exe in DUMPERS:
        return (f"`{argv[0]}` exists to print the environment. Its output is the secret, so there "
                "would be nothing left to redact. Use `list` to see which variables are defined, "
                "or `check` to test one against a shape.")
    if exe in SHELLS and any(a.lower() in SHELL_EVAL for a in argv[1:]):
        return (f"`{argv[0]}` with an inline command can print a transformed value that redaction "
                "cannot match. Run the real command directly instead of through a shell.")
    return ""


def redact(text: str, env: dict[str, str]) -> str:
    """Replace every value from the env file with [redacted:KEY].

    Longest first, so a value that contains a shorter one is not left half-substituted. Values
    under 4 characters are skipped: they collide with ordinary words ("1", "on", "true") and
    redacting those would corrupt the output while protecting nothing worth protecting.
    """
    if not text:
        return text
    for key, val in sorted(env.items(), key=lambda kv: len(kv[1]), reverse=True):
        if len(val) >= 4:
            text = text.replace(val, f"[redacted:{key}]")
    return text


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)

    p_list = sub.add_parser("list", help="variable names and value shapes, never values")
    p_list.add_argument("file")

    p_check = sub.add_parser("check", help="does KEY match REGEX (prints yes/no, never the value)")
    p_check.add_argument("file")
    p_check.add_argument("key")
    p_check.add_argument("regex")

    p_diff = sub.add_parser("diff", help="keys .env.example promises vs keys this file defines")
    p_diff.add_argument("file")
    p_diff.add_argument("--example", default=".env.example")

    p_run = sub.add_parser("run", help="run a command with the file's variables loaded")
    p_run.add_argument("file")
    p_run.add_argument("argv", nargs=argparse.REMAINDER)

    args = ap.parse_args()
    path, why = resolve(args.file)
    if path is None:
        return refuse(why)

    if args.cmd == "list":
        env = parse(path)
        print(f"{path.name}: {len(env)} variable(s). Names and shapes only - no values.")
        for k in sorted(env):
            print(f"  {k:<32} {shape(env[k])}")
        return 0

    if args.cmd == "check":
        env = parse(path)
        if args.key not in env:
            print(f"NO: {args.key} is not defined in {path.name}")
            return 1
        ok = re.search(args.regex, env[args.key]) is not None
        print(f"{'YES' if ok else 'NO'}: {args.key} "
              f"{'matches' if ok else 'does not match'} the expected shape "
              f"({shape(env[args.key])})")
        return 0 if ok else 1

    if args.cmd == "diff":
        env = parse(path)
        ex_path, why = resolve(args.example)
        if ex_path is None:
            return refuse(f"{args.example}: {why}")
        ex = parse(ex_path)
        missing = sorted(set(ex) - set(env))
        extra = sorted(set(env) - set(ex))
        print(f"{path.name} vs {ex_path.name}:")
        print(f"  missing here ({len(missing)}): {', '.join(missing) or '-'}")
        print(f"  undocumented in the example ({len(extra)}): {', '.join(extra) or '-'}")
        return 1 if missing else 0

    if args.cmd == "run":
        argv = [a for a in args.argv if a != "--"]
        if not argv:
            return refuse("no command given after --")
        bad = forbidden(argv)
        if bad:
            return refuse(bad)
        file_env = parse(path)
        merged = dict(os.environ)
        merged.update(file_env)
        print(f"running with {path.name} loaded ({len(file_env)} variables, values not shown): "
              f"{' '.join(argv)}")
        # Captured, not inherited. An inherited stdout puts whatever the child prints straight
        # into the transcript, which is exactly what this script exists to prevent.
        try:
            r = subprocess.run(argv, env=merged, capture_output=True, text=True,
                               encoding="utf-8", errors="replace")
        except FileNotFoundError:
            return refuse(f"{argv[0]} not found")
        except OSError as e:
            return refuse(f"could not run {argv[0]}: {e.strerror or e}")
        out = redact(r.stdout, file_env)
        err = redact(r.stderr, file_env)
        if out:
            sys.stdout.write(out if out.endswith("\n") else out + "\n")
        if err:
            sys.stderr.write(err if err.endswith("\n") else err + "\n")
        return r.returncode

    return 2


if __name__ == "__main__":
    # Output is UTF-8 whatever the console or pipe defaults to (cp1252, cp932), so a non-ASCII
    # path never ends the run, and a CLI error is one line and exit 2, never a traceback
    # (HARNESS_DEBUG=1 shows the traceback).
    for _stream in (sys.stdout, sys.stderr):
        if hasattr(_stream, "reconfigure"):
            _stream.reconfigure(encoding="utf-8", errors="replace")
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        sys.exit(130)
    except Exception as exc:
        import os as _os
        if _os.environ.get("HARNESS_DEBUG"):
            raise
        if isinstance(exc, UnicodeDecodeError):
            msg = (f"a file it read is not valid UTF-8 ({exc.reason} at byte {exc.start})"
                   " - save it as UTF-8")
        else:
            msg = f"{type(exc).__name__}: {exc}"
        print(f"{pathlib.Path(__file__).name}: error: {msg}", file=sys.stderr)
        sys.exit(2)
