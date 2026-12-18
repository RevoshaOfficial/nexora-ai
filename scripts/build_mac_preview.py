"""Assemble an ad-hoc signed, local Universal debug preview with an optional offline rendering check."""

from __future__ import annotations

import argparse
import os
import plistlib
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "app/Resources"
NAME = "Nexora AI"
IDENTIFIER = "ai.nexora.app"


def verify_slice(executable: Path, expected: str) -> None:
    archs = subprocess.check_output(["/usr/bin/lipo", "-archs", executable], text=True).split()
    if archs != [expected]:
        raise ValueError(f"Expected one {expected} slice, found {archs}")


def verify_render(app: Path, output: Path) -> None:
    """Exercise the extracted executable with dummy data before any normal app startup."""
    from PIL import Image, ImageStat

    output.mkdir()
    env = {key: os.environ[key] for key in ("HOME", "LANG", "TMPDIR", "USER") if key in os.environ}
    env["PATH"] = "/usr/bin:/bin:/usr/sbin:/sbin"
    subprocess.run(
        [app / "Contents/MacOS" / NAME, "--render-onboarding", output],
        check=True,
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        timeout=120,
    )
    light = {p.name.removesuffix("-light.png") for p in output.glob("*-light.png")}
    dark = {p.name.removesuffix("-dark.png") for p in output.glob("*-dark.png")}
    if len(light) != 15 or light != dark:
        raise ValueError("Expected 15 matching pairs of onboarding views")
    for png in output.glob("*.png"):
        with Image.open(png) as image:
            if image.size != (1440, 1400) or max(ImageStat.Stat(image.convert("RGB")).stddev) < 5:
                raise ValueError(f"Invalid onboarding view {png.name}")


def assemble(intel: Path, arm: Path, *, check_render: bool = False) -> Path:
    verify_slice(intel, "x86_64")
    verify_slice(arm, "arm64")
    info = plistlib.loads((ASSETS / "Freefall-Info.plist").read_bytes())
    if info["CFBundleIdentifier"] != IDENTIFIER or info["CFBundleDisplayName"] != NAME:
        raise ValueError("Refusing an unrelated bundle identity")
    # Use the new executable name while the original bundle helper still uses its legacy filename.
    info["CFBundleExecutable"] = NAME

    output = ROOT / "app/build"
    output.mkdir(exist_ok=True)
    # File providers can attach Finder metadata to a .app in a synced checkout.
    # Sign in temporary storage and verify a fresh extraction of the saved archive.
    with tempfile.TemporaryDirectory() as work:
        app = Path(work) / f"{NAME}.app"
        contents = app / "Contents"
        executable = contents / "MacOS" / NAME
        resources = contents / "Resources"
        executable.parent.mkdir(parents=True)
        resources.mkdir()
        (contents / "Info.plist").write_bytes(plistlib.dumps(info))
        (contents / "PkgInfo").write_bytes(b"APPL????")
        for source in (ASSETS / "AppIcon.icns", ROOT / "src/freefall/model_picks.json", ROOT / "LICENSE"):
            shutil.copyfile(source, resources / source.name)
        subprocess.run(["/usr/bin/lipo", "-create", intel, arm, "-output", executable], check=True)
        executable.chmod(0o755)
        subprocess.run(
            [
                "/usr/bin/codesign",
                "--force",  # Replace the Swift linker signature on this new copy only.
                "--sign",
                "-",
                "--options",
                "runtime",
                "--entitlements",
                ASSETS / "Freefall.entitlements",
                app,
            ],
            check=True,
        )
        subprocess.run(["/usr/bin/codesign", "--verify", "--strict", "--all-architectures", app], check=True)
        subprocess.run(["/usr/bin/lipo", executable, "-verify_arch", "x86_64", "arm64"], check=True)
        destination = Path(tempfile.mkdtemp(prefix="nexora-preview-", dir=output))
        archive = destination / "Nexora-AI-macOS-debug.zip"
        subprocess.run(["/usr/bin/ditto", "-c", "-k", "--keepParent", app, archive], check=True)
        check = Path(work) / "verify"
        subprocess.run(["/usr/bin/ditto", "-x", "-k", archive, check], check=True)
        extracted = check / app.name
        subprocess.run(["/usr/bin/codesign", "--verify", "--strict", "--all-architectures", extracted], check=True)
        if check_render:
            verify_render(extracted, Path(work) / "onboarding")
        return archive


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--intel", type=Path, required=True)
    parser.add_argument("--arm", type=Path, required=True)
    parser.add_argument("--check-render", action="store_true", help="Test synthetic onboarding in the extracted app")
    args = parser.parse_args()
    print(assemble(args.intel, args.arm, check_render=args.check_render))
