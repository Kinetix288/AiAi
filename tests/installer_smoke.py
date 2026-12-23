"""Test the packaged NSIS installer on a disposable GitHub-hosted Windows runner only."""
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import tempfile
import time
import tomllib
import urllib.request

PREVIOUS_URL = (
    "https://github.com/Kinetix288/AiAi/releases/download/v0.2.0/"
    "AIAI.Launcher_0.2.0_x64-setup.exe"
)
PREVIOUS_SHA = "9CD6247A360F2855AC87F37E5E0F6D696BD7367A05335FA83364FB8A110DC593"
ROOT = Path(r"E:\Temp\aiai-loop-test")
REPO = Path(__file__).resolve().parents[1]
UNINSTALL = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AIAI Launcher"


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest().upper()


def registered():
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL) as key:
            return winreg.QueryValueEx(key, "DisplayVersion")[0]
    except FileNotFoundError:
        return None


def run_process(*args, cwd):
    subprocess.run(args, cwd=cwd, check=True, timeout=90)


def read_config(app, models):
    cfg = tomllib.loads((app / "config.toml").read_text(encoding="utf-8"))
    require(Path(cfg["general"]["models_dir"]) == models, "Model storage path changed")
    return cfg


def dormant(app, models):
    # Start just the installed tray process. No model, dashboard or live server is needed.
    child = subprocess.Popen([app / "aiai-launcher.exe", "--dormant"], cwd=app)
    try:
        for _ in range(150):
            require(child.poll() is None, "Launcher exited unexpectedly")
            if (app / "config.toml").is_file() and not (app / "cache/install_models_dir.txt").exists():
                time.sleep(2)
                require(child.poll() is None, "Dormant launch failed")
                return read_config(app, models)
            time.sleep(0.2)
        raise TimeoutError("First launch did not consume the installer marker")
    finally:
        if child.poll() is None:
            child.terminate()
        child.wait(timeout=15)


def install(setup, app, models, version):
    # NSIS requires /D to be last, unquoted and free of spaces in this fixture.
    run_process(setup, "/S", "/NS", f"/MODELSDIR={models}", f"/D={app}", cwd=ROOT)
    require(registered() == version, "Incorrect Windows registration after installation")
    require((app / "uninstall.exe").is_file(), "Missing uninstaller")
    return sha(app / "aiai-launcher.exe")


def uninstall(app):
    # _?= runs the uninstaller in place so the exit code belongs to the actual uninstall.
    run_process(app / "uninstall.exe", "/S", f"_?={app}", cwd=ROOT)
    require(registered() is None, "Uninstall registration still present")
    require(not (app / "aiai-launcher.exe").exists(), "Executable still present")


def edit_fixture(config):
    text = config.read_text(encoding="utf-8")
    text, count = re.subn(r"(?m)^idle_unload_minutes = \d+$", "idle_unload_minutes = 42", text)
    require(count == 1, "Missing idle timeout in old config")
    text, count = re.subn(r'(?m)^alias = "[^"]*"$', 'alias = "upgrade-fixture"', text, count=1)
    require(count == 1, "Missing model profile in old config")
    config.write_text(text, encoding="utf-8")


def exercise():
    version = json.loads((REPO / "package.json").read_text(encoding="utf-8"))["version"]
    package = REPO / "release-artifacts"
    name = f"AIAI Launcher_{version}_x64-setup.exe"
    setup = ROOT / "candidate.exe"
    setup.write_bytes((package / name).read_bytes())
    require((package / "SHA256.txt").read_text(encoding="utf-8-sig").strip() ==
            f"{sha(setup)}  {name}", "Packaged checksum mismatch")
    print(f"Testing installer {version} SHA-256 {sha(setup)}", flush=True)

    fresh = ROOT / "fresh"
    models = ROOT / "custom-models"
    expected = install(setup, fresh, models, version)
    marker = fresh / "cache/install_models_dir.txt"
    require(models.is_dir() and Path(marker.read_text().strip()) == models, "Wrong install marker")
    dormant(fresh, models)
    require(not marker.exists(), "Marker survived first launch")
    uninstall(fresh)
    print("PASS fresh install, custom storage, first launch and uninstall", flush=True)

    previous = ROOT / "previous.exe"
    with urllib.request.urlopen(PREVIOUS_URL, timeout=45) as response:
        previous.write_bytes(response.read(4 * 1024 * 1024))
    require(sha(previous) == PREVIOUS_SHA, "Unexpected v0.2.0 installer digest")
    app = ROOT / "upgrade"
    storage = ROOT / "retained-models"
    old = install(previous, app, storage, "0.2.0")
    dormant(app, storage)
    config = app / "config.toml"
    edit_fixture(config)
    original = read_config(app, storage)
    model = storage / "keep.gguf"
    model.write_bytes(os.urandom(256))
    before = sha(config), sha(model)

    installed = install(setup, app, ROOT / "unused", version)
    require(old != installed == expected, "Upgrade failed to install the tested payload")
    require(not (app / "cache/install_models_dir.txt").exists(), "Upgrade wrote a new marker")
    require((sha(config), sha(model)) == before, "Upgrade changed config or model bytes")
    current = dormant(app, storage)
    require(current["ergonomics"]["idle_unload_minutes"] == 42, "Idle preference lost")
    require(current["models"] == original["models"] and current["active"] == original["active"],
            "Saved profile or selection changed")
    print("PASS upgrade from published v0.2.0 with custom profile and model path", flush=True)
    saved = sha(config)
    uninstall(app)
    require((sha(config), sha(model)) == (saved, before[1]), "Uninstall damaged saved data")
    print("PASS uninstall preserved user config and model bytes", flush=True)


def main():
    require(os.name == "nt" and os.getenv("GITHUB_ACTIONS") == "true"
            and os.getenv("SMOKE_RUNNER_ENVIRONMENT") == "github-hosted",
            "Only run on a disposable GitHub-hosted Windows VM")
    require(registered() is None, "Refusing to replace an existing installation")
    # Hosted runners do not always have E:. Never remap an existing volume.
    drives = ctypes.windll.kernel32.GetLogicalDrives()
    require(drives, "Could not read the Windows drive list")
    mapped = not (drives & (1 << 4))
    if mapped:
        scratch = tempfile.mkdtemp(dir=os.environ["RUNNER_TEMP"])
        run_process("subst.exe", "E:", scratch, cwd=REPO)
    try:
        if mapped:
            require(Path("E:/").samefile(scratch), "Incorrect temporary drive mapping")
        expected_root = (Path(scratch).resolve() if mapped else Path("E:/")) / "Temp"
        ROOT.parent.mkdir(exist_ok=True)
        require(ROOT.parent.samefile(expected_root) and not ROOT.parent.is_symlink()
                and not (ROOT.parent.stat().st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT),
                "Unexpected test path redirection")
        ROOT.mkdir(parents=True, exist_ok=False)
        for key in ("TEMP", "TMP", "TMPDIR"):
            os.environ[key] = str(ROOT)
        os.environ.pop("AIAI_ROOT", None)
        exercise()
    finally:
        if mapped:
            run_process("subst.exe", "E:", "/D", cwd=REPO)


if __name__ == "__main__":
    main()
