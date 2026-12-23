#!/usr/bin/env python3
"""The Windows installer lays down the archive's files, for one user, and takes back only its own.

tools/harness-view/packaging/windows/harness-view.iss (ADR 0010 point 3) is compiled by Inno Setup,
which the Windows runner images carry and most development machines do not. So the check has two
halves.

Read, on every push, on any system - the script must

  1. install per user and say so in one place: PrivilegesRequired=lowest, no override, no
     machine-wide folder or registry root, {localappdata}\\Programs\\harness-view;
  2. lay down exactly the files the updater may replace (hv-core's archive.rs), each with
     ignoreversion, and never the portable marker;
  3. delete nothing but its own files and what the self-update leaves in {app}: no entry names the
     user's data folder, and every delete starts with `{app}\\.`, except the Start menu shortcut
     2.0.0 made under its old name;
  4. offer PATH as an unticked task, and carry each message in English and Japanese;
  5. refuse an Inno Setup it was not written for;
  6. have no `{ }` comment in [Code]: `{app}` inside one ends it early;
  7. show people "Harness View" in Windows' list of apps, the Start menu and the file properties, and
     take away the shortcut 2.0.0 made, so an upgrade leaves one.

Run, in CI on Windows only (it changes the user's PATH, Start menu and installed programs):

    python scripts/check_installer.py --compile --stage DIR --version X.Y.Z --out DIR
    python scripts/check_installer.py --cycle SETUP.EXE --version X.Y.Z

`--cycle` installs, installs again over a self-updated copy, tries a downgrade and an install over
a portable copy, uninstalls while the program runs and once it stopped, and compares PATH and the
user's data folder with what they were. It refuses to start outside GitHub Actions.

    python scripts/check_installer.py [--self-test]
"""
from __future__ import annotations

import argparse
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import time

import gate_prereq
from release_files import INSTALLER

ROOT = pathlib.Path(__file__).resolve().parent.parent
TOOL = ROOT / "tools" / "harness-view"
ISS = TOOL / "packaging" / "windows" / "harness-view.iss"
ARCHIVE_RS = TOOL / "crates" / "hv-core" / "src" / "update" / "archive.rs"
PATHS_RS = TOOL / "crates" / "hv-core" / "src" / "paths.rs"
APP_ID = "9C41E5E9-1055-4781-8A85-0F11CA5D89F6"
EXES = ("harness-view.exe", "harness-view-app.exe")
PRODUCT = "Harness View"
OLD_SHORTCUT = r"{userprograms}\harness-view.lnk"  # what 2.0.0 laid down

SETUP = {
    "AppId": "{{" + APP_ID + "}",
    "PrivilegesRequired": "lowest",
    "DefaultDirName": r"{localappdata}\Programs\harness-view",
    "DisableDirPage": "yes",
    "ChangesEnvironment": "yes",
    "OutputBaseFilename": INSTALLER.removesuffix(".exe"),
    "AppName": PRODUCT,
    "UninstallDisplayName": PRODUCT,
    "VersionInfoProductName": PRODUCT,
}
MACHINE_WIDE = re.compile(r"\{(?:auto|common|commonpf|win|sys)\w*\}|\bHK(?:LM|A|CR|U)\b", re.I)
PARAM = re.compile(r'(\w+):\s*(?:"((?:[^"]|"")*)"|([^;]*))')


def sections(text: str) -> dict[str, list[str]]:
    """-> {section: its lines}, comments (`;` first) and preprocessor lines left out."""
    out: dict[str, list[str]] = {}
    name = ""
    for line in text.splitlines():
        m = re.match(r"^\[(\w+)\]\s*$", line)
        if m:
            name = m.group(1)
            out.setdefault(name, [])
        elif name and line.strip() and not line.lstrip().startswith((";", "#")):
            out[name].append(line)
    return out


def entries(lines: list[str]) -> list[dict[str, str]]:
    return [{k: (q or b).strip() for k, q, b in PARAM.findall(line)} for line in lines]


def updater_files(rust: str) -> set[str]:
    """The files of an app archive for Windows, read from the updater's own list."""
    m = re.search(r"v\.extend\(\[(.*?)\]", rust, re.S)
    return {*EXES, *re.findall(r'"([^"]+)"', m.group(1))} if m else set()


def portable_marker(rust: str) -> str:
    m = re.search(r'PORTABLE_MARKER: &str = "([^"]+)"', rust)
    return m.group(1) if m else ""


def read_script(text: str, files: set[str], marker: str) -> list[str]:
    problems = []
    sec = sections(text)
    setup = dict(line.split("=", 1) for line in sec.get("Setup", []) if "=" in line)
    for key, want in SETUP.items():
        if setup.get(key, "").strip() != want:
            problems.append(f"[Setup] {key} is {setup.get(key)!r}, expected {want!r}")
    if "PrivilegesRequiredOverridesAllowed" in setup:
        problems.append("[Setup] lets the user ask for an install with administrator rights")
    for name, lines in sec.items():
        for line in lines:
            if name != "Code" and MACHINE_WIDE.search(line):
                problems.append(f"[{name}] names a machine-wide place: {line.strip()}")

    laid = entries(sec.get("Files", []))
    names = {e.get("Source", "").rsplit("\\", 1)[-1] for e in laid}
    if not files or names != files:
        problems.append(f"[Files] lays down {sorted(names)}, the updater replaces {sorted(files)}")
    if not marker or marker in names:
        problems.append("[Files] lays down the portable marker (or paths.rs no longer names it)")
    for e in laid:
        if e.get("DestDir") != "{app}" or "ignoreversion" not in e.get("Flags", ""):
            problems.append(f"[Files] {e.get('Source')}: must go to {{app}} with ignoreversion")
    if marker and marker not in "\n".join(sec.get("Code", [])):
        problems.append("[Code] does not refuse to install over a portable copy")

    for name in ("InstallDelete", "UninstallDelete"):
        for e in entries(sec.get(name, [])):
            if name == "InstallDelete" and e == {"Type": "files", "Name": OLD_SHORTCUT}:
                continue
            if not e.get("Name", "").startswith("{app}\\."):
                problems.append(f"[{name}] deletes {e.get('Name')!r}: only what the self-update "
                                f"leaves in {{app}} (names with a leading dot) may go")
    icons = [e.get("Name") for e in entries(sec.get("Icons", []))]
    if icons != ["{userprograms}\\" + PRODUCT]:
        problems.append(f"[Icons] makes {icons}, expected one Start menu shortcut {PRODUCT!r}")
    if OLD_SHORTCUT not in [e.get("Name") for e in entries(sec.get("InstallDelete", []))]:
        problems.append("an upgrade of 2.0.0 would leave its old shortcut beside the new one")
    if re.search(r"\{localappdata\}\\harness-view", text, re.I):
        problems.append("the script names the user's data folder; it must never touch it")
    if re.search(r"\b(?:DelTree|DeleteFile|RemoveDir)\s*\(", "\n".join(sec.get("Code", []))):
        problems.append("[Code] deletes files by itself; use the reviewed delete sections")

    tasks = entries(sec.get("Tasks", []))
    if [e.get("Name") for e in tasks] != ["addtopath"] or \
            "unchecked" not in tasks[0].get("Flags", ""):
        problems.append("[Tasks] must offer PATH as one unticked task")
    said: dict[str, set[str]] = {"en": set(), "ja": set()}
    for line in sec.get("CustomMessages", []):
        lang, _, key = line.split("=", 1)[0].partition(".")
        said.setdefault(lang, set()).add(key)
    if set(said) != {"en", "ja"} or said["en"] != said["ja"] or not said["en"]:
        problems.append(f"[CustomMessages] English and Japanese differ: {said}")
    if not (re.search(r"#if Ver < EncodeVer\(6,3,0\)\s+#error", text)
            and re.search(r"#if Ver >= EncodeVer\(7,0,0\)\s+#error", text)):
        problems.append("the script no longer refuses an Inno Setup outside 6.3 to 6.x")
    for line in sec.get("Code", []):
        if re.match(r"\s*\{(?!#)", line) or "(*" in line:
            problems.append(f"[Code] holds a block comment, which `{{app}}` would end: "
                            f"{line.strip()}")
    return problems


# ------------------------------------------------------------------ self-test
DEFECTS: tuple[tuple[str, str, str, str], ...] = (
    ("an administrator install", "PrivilegesRequired=lowest", "PrivilegesRequired=admin",
     "PrivilegesRequired"),
    ("a way to ask for administrator rights", "PrivilegesRequired=lowest",
     "PrivilegesRequired=lowest\nPrivilegesRequiredOverridesAllowed=dialog", "administrator"),
    ("another AppId", APP_ID, APP_ID.replace("9C41", "0000"), "AppId"),
    ("a machine-wide Start menu entry", "{userprograms}", "{commonprograms}", "machine-wide"),
    ("a file left out", 'Source: "{#Stage}\\VERSION"; DestDir: "{app}"; Flags: ignoreversion\n', "",
     "the updater replaces"),
    ("the portable marker laid down", '"{#Stage}\\VERSION"', '"{#Stage}\\harness-view.portable"',
     "portable marker"),
    ("a file kept back by its version", 'README.md"; DestDir: "{app}"; Flags: ignoreversion',
     'README.md"; DestDir: "{app}"', "ignoreversion"),
    ("an uninstall that empties {app}", '[UninstallDelete]\n',
     '[UninstallDelete]\nType: filesandordirs; Name: "{app}\\*"\n', "[UninstallDelete] deletes"),
    ("an uninstall that deletes the data folder", '[UninstallDelete]\n',
     '[UninstallDelete]\nType: filesandordirs; Name: "{localappdata}\\harness-view"\n',
     "data folder"),
    ("a delete in code", "begin\n  Result := '';\n",
     "begin\n  DelTree(ExpandConstant('{app}'), True, True, True);\n  Result := '';\n",
     "deletes files by itself"),
    ("PATH changed unasked", "; Flags: unchecked", "", "unticked"),
    ("a message without Japanese", "ja.CloseFirst=", "ja.CloseFrist=", "Japanese differ"),
    ("no refusal over a portable copy", "{app}\\harness-view.portable", "{app}\\x", "portable copy"),
    ("no check of the Inno Setup version", "EncodeVer(7,0,0)", "EncodeVer(9,0,0)", "outside 6.3"),
    ("another file name", "OutputBaseFilename=harness-view-", "OutputBaseFilename=hv-",
     "OutputBaseFilename"),
    ("the command's name in the list of apps", "UninstallDisplayName=Harness View",
     "UninstallDisplayName=harness-view", "UninstallDisplayName"),
    ("a shortcut under the old name", '{userprograms}\\Harness View"', '{userprograms}\\harness-view"',
     "[Icons] makes"),
    ("the old shortcut left behind", 'Type: files; Name: "{userprograms}\\harness-view.lnk"\n', "",
     "old shortcut beside"),
    ("another shortcut deleted", 'Name: "{userprograms}\\harness-view.lnk"',
     'Name: "{userprograms}\\*.lnk"', "[InstallDelete] deletes"),
    ("a block comment", "// A program that runs", "{ A program that runs", "block comment"),
)


def self_test(text: str, files: set[str], marker: str) -> list[str]:
    problems = gate_prereq.self_test()
    for label, old, new, phrase in DEFECTS:
        if old not in text:
            problems.append(f"cannot plant {label}: {old!r} is not in the script")
        elif not any(phrase in p for p in read_script(text.replace(old, new), files, marker)):
            problems.append(f"{label} was not reported")
    return problems


# ------------------------------------------------------------------ compile and run (Windows CI)
def find_iscc() -> str | None:
    found = shutil.which("iscc")
    for var in ("ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"):
        base = pathlib.Path(os.environ.get(var, ""))
        for p in (base / "Inno Setup 6", base / "Programs" / "Inno Setup 6"):
            if not found and (p / "ISCC.exe").is_file():
                found = str(p / "ISCC.exe")
    return found


def compile_setup(stage: pathlib.Path, version: str, out: pathlib.Path) -> int:
    iscc = find_iscc()
    if iscc is None:
        return gate_prereq.absent("Inno Setup 6 (ISCC.exe)", "the installer was not compiled",
                                  "The Windows runner images carry it.",
                                  gate_prereq.required(sys.argv))
    r = subprocess.run([iscc, "/Qp", f"/DAppVersion={version}", f"/DStage={stage.resolve()}",
                        f"/O{out.resolve()}", str(ISS)])
    made = out / INSTALLER
    if r.returncode or not made.is_file():
        print(f"FAIL: ISCC exit {r.returncode}, {made.name} {'made' if made.is_file() else 'not made'}")
        return 1
    print(f"  compiled {made} ({made.stat().st_size} bytes) with {iscc}")
    return 0


def user_path() -> tuple[str, int] | None:
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as k:
            return winreg.QueryValueEx(k, "Path")
    except FileNotFoundError:
        return None


class Cycle:
    """One install-to-uninstall run; every `want` that fails is kept and reported at the end."""

    def __init__(self, setup: pathlib.Path, version: str) -> None:
        local = pathlib.Path(os.environ["LOCALAPPDATA"])
        self.setup, self.version = setup, version
        self.app = local / "Programs" / "harness-view"
        self.data = local / "harness-view"
        self.menu = pathlib.Path(os.environ["APPDATA"]) / \
            "Microsoft/Windows/Start Menu/Programs/Harness View.lnk"
        self.old_menu = self.menu.with_name("harness-view.lnk")
        self.problems: list[str] = []

    def want(self, ok: bool, what: str) -> None:
        print(f"  {'ok  ' if ok else 'FAIL'}  {what}")
        if not ok:
            self.problems.append(what)

    def install(self, *more: str) -> int:
        with tempfile.TemporaryDirectory() as td:
            log = pathlib.Path(td) / "setup.log"
            rc = subprocess.run([str(self.setup), "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART",
                                 "/SP-", f"/LOG={log}", *more], timeout=300).returncode
            if rc and log.is_file():
                print(log.read_text(encoding="utf-8-sig", errors="replace")[-1500:])
        return rc

    def uninstall(self) -> int:
        return subprocess.run([str(self.app / "unins000.exe"), "/VERYSILENT", "/SUPPRESSMSGBOXES",
                               "/NORESTART"], timeout=300).returncode

    def listed(self) -> list[str]:
        """The names under which Windows lists this product among the installed apps."""
        import winreg
        found = []
        base = r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, base) as k:
            for n in range(winreg.QueryInfoKey(k)[0]):
                with winreg.OpenKey(k, winreg.EnumKey(k, n)) as one:
                    try:
                        name = winreg.QueryValueEx(one, "DisplayName")[0]
                    except FileNotFoundError:
                        continue
                    if re.match(r"harness.view", name, re.I):
                        found.append(name)
        return found

    def listed_version(self, write: str = "") -> str:
        """The version Windows lists; with `write`, that one from now on, as a self-update sets it."""
        import winreg
        key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall" + "\\{" + APP_ID + "}_is1"
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key, 0, winreg.KEY_READ | winreg.KEY_WRITE) as k:
            if write:
                winreg.SetValueEx(k, "DisplayVersion", 0, winreg.REG_SZ, write)
            where = winreg.QueryValueEx(k, "InstallLocation")[0]
            self.want(pathlib.Path(where) == self.app, f"the entry names the folder: {where}")
            return winreg.QueryValueEx(k, "DisplayVersion")[0]

    def on_path(self) -> int:
        value = user_path()
        here = str(self.app).lower()
        return sum(e.lower() == here for e in value[0].split(";")) if value else 0

    def run(self) -> list[str]:
        if self.app.exists():
            return [f"{self.app} exists already; this machine has harness-view installed"]
        files = updater_files(ARCHIVE_RS.read_text(encoding="utf-8"))
        before = user_path()
        mine = self.data / "installer-check.txt"
        self.data.mkdir(parents=True, exist_ok=True)
        mine.write_text("the user's own", encoding="utf-8")

        self.want(self.install("/TASKS=addtopath") == 0, "a silent install needs no rights")
        there = {p.name for p in self.app.iterdir()} if self.app.is_dir() else set()
        self.want(files <= there and there - files <= {"unins000.exe", "unins000.dat"},
                  f"it lays down the archive's files and the uninstaller: {sorted(there)}")
        for exe in EXES:
            said = subprocess.run([str(self.app / exe), "--version"], capture_output=True,
                                  text=True, timeout=60).stdout.strip()
            # The app is a GUI program: a release build prints to the console it finds, if any.
            self.want(said == f"{exe[:-4]} {self.version}" or (exe == EXES[1] and not said),
                      f"{exe} starts from there: {said!r}")
        self.want(self.menu.is_file(), "there is a Start menu entry")
        self.want(self.listed() == [PRODUCT], f"Windows lists it once as {PRODUCT}: {self.listed()}")
        self.want(self.on_path() == 1, "the ticked task put the folder on PATH once")
        probe = self.app / ".write-check"
        probe.write_text("x", encoding="utf-8")
        probe.unlink()

        # What a self-update leaves: the kept version, a renamed-aside file, a newer VERSION.
        kept = self.app / ".hv-previous" / "0.0.1"
        kept.mkdir(parents=True)
        (kept / EXES[0]).write_text("old", encoding="utf-8")
        for left in (f".{EXES[0]}.hv-old", f".{EXES[1]}.hv-new", ".hv-swap", ".hv-update.lock"):
            (self.app / left).write_text("old", encoding="utf-8")
        (self.app / "VERSION").write_text("99.0.0\n", encoding="utf-8")
        self.want(self.install() == 7, "a copy that updated itself past this version is refused")
        self.want((self.app / "VERSION").read_text(encoding="utf-8").strip() == "99.0.0"
                  and kept.is_dir(), "the refusal changed nothing")
        (self.app / "VERSION").write_text("0.0.2\n", encoding="utf-8")
        self.listed_version("0.0.2")
        shutil.copyfile(self.menu, self.old_menu)  # as 2.0.0 named it
        self.want(self.install() == 0, "an older copy is upgraded in place")
        self.want(self.menu.is_file() and not self.old_menu.exists() and self.listed() == [PRODUCT],
                  f"the upgrade leaves one shortcut and one entry in the list: {self.listed()}")
        self.want(self.listed_version() == self.version, "Windows lists the version Setup laid down")
        self.want((self.app / "VERSION").read_text(encoding="utf-8").strip() == self.version
                  and not list(self.app.glob(".*")), "the upgrade starts clean")
        self.want(self.on_path() == 1, "the upgrade did not add the folder to PATH again")

        marker = self.app / portable_marker(PATHS_RS.read_text(encoding="utf-8"))
        self.want(not marker.exists(), "the installer lays down no portable marker")
        marker.write_text("", encoding="utf-8")
        self.want(self.install() == 7, "a portable copy in that folder is refused")
        marker.unlink()

        repo = pathlib.Path(tempfile.mkdtemp())
        (repo / ".claude").mkdir()
        running = subprocess.Popen([str(self.app / EXES[0]), "watch", str(repo)],
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(3)
        self.want(running.poll() is None and self.uninstall() != 0
                  and files <= {p.name for p in self.app.iterdir()},
                  "an uninstall while the program runs stops and removes nothing")
        running.kill()
        running.wait()
        shutil.rmtree(repo, ignore_errors=True)

        kept.mkdir(parents=True)
        (self.app / "notes.txt").write_text("the user's own", encoding="utf-8")
        self.want(self.uninstall() == 0, "a silent uninstall")
        # The uninstaller's last step runs after its exit code (Inno Setup help, exit codes).
        until = time.time() + 60
        while (self.app / "unins000.exe").exists() and time.time() < until:
            time.sleep(1)
        left = sorted(p.name for p in self.app.iterdir()) if self.app.is_dir() else []
        self.want(left == ["notes.txt"], f"only a file the user put there is left: {left}")
        self.want(mine.read_text(encoding="utf-8") == "the user's own",
                  "the data folder is untouched")
        self.want(not self.menu.exists(), "the Start menu entry is gone")
        after = user_path()
        self.want((after or ("",))[0] == (before or ("",))[0], "PATH is what it was before")
        shutil.rmtree(self.app, ignore_errors=True)
        mine.unlink()
        return self.problems


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--require", action="store_true")
    ap.add_argument("--compile", action="store_true")
    ap.add_argument("--cycle", type=pathlib.Path, metavar="SETUP")
    ap.add_argument("--stage", type=pathlib.Path)
    ap.add_argument("--out", type=pathlib.Path)
    ap.add_argument("--version")
    a = ap.parse_args()

    text = ISS.read_text(encoding="utf-8")
    files = updater_files(ARCHIVE_RS.read_text(encoding="utf-8"))
    marker = portable_marker(PATHS_RS.read_text(encoding="utf-8"))
    problems = self_test(text, files, marker)
    if problems:
        print("FAIL: check_installer self-test - this gate cannot be trusted:")
        print("\n".join(f"  {p}" for p in problems))
        return 1
    print(f"  self-test: {len(DEFECTS)} planted defects are reported")
    if a.self_test:
        return 0
    problems = read_script(text, files, marker)
    if problems:
        print("\n".join(f"  FAIL  {p}" for p in problems))
        return 1
    print(f"  {ISS.name}: per user, lays down the updater's {len(files)} files, deletes only its own")
    if a.compile:
        if not (a.stage and a.out and a.version):
            ap.error("--compile needs --stage, --out and --version")
        return compile_setup(a.stage, a.version, a.out)
    if a.cycle:
        if not a.version:
            ap.error("--cycle needs --version")
        if os.name != "nt" or os.environ.get("GITHUB_ACTIONS") != "true":
            print("FAIL: --cycle changes this user's PATH and installed programs; it runs only on a "
                  "Windows runner of GitHub Actions")
            return 1
        problems = Cycle(a.cycle.resolve(), a.version).run()
        if problems:
            print(f"FAIL: {len(problems)} of the installer's promises do not hold")
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
