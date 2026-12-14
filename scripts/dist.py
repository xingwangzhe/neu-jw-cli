"""Fetch verified OCR assets and build a portable NEU-JW archive."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
REF = "7cde0edc638527d8c1b716ed5bfea73c7233830b"
BASE = f"https://huggingface.co/byrizki/rusto-models/resolve/{REF}/ppocrv6-tiny"
MODEL_HASHES = {
    "det.rten": "ca1f0196d2a2da2b485e2cda6aaf5ba02258ac71127d577c8a77a75e89b67605",
    "dict.txt": "c5cbe34ef40c29c4df07ed012bf96569cb69a2d2a01a07027e9f13cb832bd9cd",
    "rec.rten": "6c94c6b42c43a39d11cf3dd1267199ba04a11afe9de43632daa6f3983b365a9b",
}
SUFFIX = ".exe" if os.name == "nt" else ""


def digest(data):
    return hashlib.sha256(data).hexdigest()


def model_assets():
    directory = ROOT / "models"
    directory.mkdir(exist_ok=True)
    for name, expected in MODEL_HASHES.items():
        path = directory / name
        if path.is_file() and digest(path.read_bytes()) == expected:
            continue
        with urllib.request.urlopen(f"{BASE}/{name}", timeout=60) as response:
            data = response.read(16 * 1024 * 1024 + 1)
        if digest(data) != expected:
            raise RuntimeError(f"Unexpected SHA-256 for {name}")
        with tempfile.NamedTemporaryFile(dir=directory, delete=False) as tmp:
            tmp.write(data)
        Path(tmp.name).replace(path)


def package(platform):
    model_assets()
    out = ROOT / "dist"
    out.mkdir(exist_ok=True)
    name = f"neu-jw-{platform}"
    with tempfile.TemporaryDirectory(prefix="neu-jw-dist-") as base:
        base = Path(base)
        stage = base / "中文 打包测试" / name
        runtime = stage / "runtime"
        runtime.mkdir(parents=True)
        (stage / "neu-jw.bundle").write_text("NEU-JW portable layout v1\n", encoding="ascii")
        target_dir = Path(json.loads(subprocess.check_output(
            ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"],
            cwd=ROOT, text=True
        ))["target_directory"])
        program = stage / f"neu-jw{SUFFIX}"
        shutil.copy2(target_dir / "release" / program.name, program)
        node = shutil.which("node")
        if node is None:
            raise RuntimeError("Node.js is required when assembling a portable release")
        node_version = subprocess.check_output([node, "--version"], text=True).strip()
        node_arch = subprocess.check_output([node, "-p", "process.arch"], text=True).strip()
        if node_arch != platform.rsplit("-", 1)[-1]:
            raise RuntimeError(f"Node runtime is {node_arch}; expected {platform}")
        shutil.copy2(node, runtime / f"node{SUFFIX}")
        shutil.copy2(ROOT / "login.mjs", runtime)
        shutil.copytree(ROOT / "node_modules" / "playwright-core",
                        runtime / "node_modules" / "playwright-core")
        model_dir = stage / "models"
        model_dir.mkdir()
        for asset in MODEL_HASHES:
            shutil.copy2(ROOT / "models" / asset, model_dir)
        shutil.copy2(ROOT / "README.md", stage)
        shutil.copytree(ROOT / "licenses", stage / "licenses")
        node_license_url = f"https://raw.githubusercontent.com/nodejs/node/{node_version}/LICENSE"
        with urllib.request.urlopen(node_license_url, timeout=30) as response:
            (stage / "licenses" / "Node-LICENSE.txt").write_bytes(response.read(1024 * 1024))
        subprocess.run([runtime / f"node{SUFFIX}", runtime / "login.mjs", "runtime-self-test"],
                       cwd=base, check=True)
        subprocess.run([program, "--version"], cwd=base, check=True)
        subprocess.run([program, "calendar", "--help"], cwd=base, check=True, stdout=subprocess.DEVNULL)
        completions = stage / "completions"
        completions.mkdir()
        for shell, filename in [("bash","neu-jw.bash"), ("zsh","_neu-jw"), ("fish","neu-jw.fish"), ("powershell","neu-jw.ps1")]:
            script = subprocess.check_output([program, "completions", shell], cwd=base)
            if b"calendar" not in script or b"teacher-week" not in script:
                raise RuntimeError(f"Completion commands missing for {shell}")
            (completions / filename).write_bytes(script)
        # Exercise the relocated login helper without contacting the campus service.
        blank_state = base / "中文 空登录状态"
        blank_state.mkdir()
        env = dict(os.environ, XDG_STATE_HOME=str(blank_state))
        missing = subprocess.run([program, "status"], cwd=base, env=env, capture_output=True)
        if missing.returncode != 1 or b"neu-jw login" not in missing.stderr:
            raise RuntimeError("Portable authentication helper failed its no-session smoke test")
        result = json.loads(subprocess.check_output([
            program, "calendar", "--official", "--image", ROOT / "fixtures" / "calendar-ocr-demo.png",
            "--format", "json"
        ], cwd=base, env=env, timeout=120))
        ranges = {r["name"]: (r["start_date"],r["end_date"]) for r in result["date_ranges"]}
        if result["source"] != "local-calendar-image" or ranges.get("寒假") != ("2027-01-17", "2027-02-27"):
            raise RuntimeError(f"Portable Chinese OCR smoke test returned incorrect dates: {ranges}")
        if not result["grid_verified"] or result["red_weekdays_pending_notice"] != ["2026-10-01"]:
            raise RuntimeError("Portable calendar grid did not classify the red weekday correctly")
        if os.name == "nt":
            archive = out / f"{name}.zip"
            with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as z:
                for path in sorted(stage.rglob("*")):
                    if path.is_file():
                        z.write(path, path.relative_to(stage.parent))
        else:
            archive = out / f"{name}.tar.gz"
            with tarfile.open(archive, "w:gz") as t:
                t.add(stage, arcname=name)
    with archive.open("rb") as stream:
        sha = hashlib.file_digest(stream, "sha256").hexdigest()
    archive.with_name(archive.name + ".sha256").write_text(f"{sha}  {archive.name}\n", encoding="ascii")
    print(archive)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("command", choices=["models", "package"])
    cli.add_argument("--platform", choices=["linux-x64", "linux-arm64", "macos-x64", "macos-arm64", "windows-x64", "windows-arm64"])
    args = cli.parse_args()
    if args.command == "models":
        model_assets()
    elif args.platform:
        package(args.platform)
    else:
        cli.error("package needs --platform")
