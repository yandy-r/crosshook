"""Stage the YAN-906 GNOME SDK Cargo workspace over the current checkout."""

from pathlib import Path
import re
import shutil
import sys
import tomllib


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
NATIVE = Path("src/crosshook-native")
RUST_VERSION = "1.98.1"
PINS = {
    "accesskit_consumer": "=0.38.0",
    "gpui": "=0.3.14",
    "gpui_platform": "=0.3.14",
    "gpui_util": "=0.3.14",
    "gpui_wgpu": "=0.3.14",
    "gpui-kit": "=0.11.0",
    "gpui-base": "=0.11.0",
    "gpui-component": "=0.11.0",
    "gpui-component-macros": "=0.11.0",
    "gpui-kit-assets": "=0.11.0",
}


def replace_version(manifest, key, version, *, inline=False):
    # Replace only the quoted version, retaining features and package aliases.
    prefix = r'\{[^\n}]*\bversion\s*=\s*' if inline else ""
    pattern = rf'(?m)^({re.escape(key)}\s*=\s*{prefix})"=?[\d.]+"'
    result, count = re.subn(pattern, lambda match: f'{match[1]}"{version}"', manifest)
    if count != 1:
        raise ValueError(f"expected a single version for {key} in the host manifest")
    return result


def stage(destination):
    manifest = (ROOT / NATIVE / "Cargo.toml").read_text()
    workspace = tomllib.loads(manifest)["workspace"]
    members = [NATIVE / member for member in workspace["members"]]
    # Keep member directories real so build scripts opening ../../Cargo.lock
    # (e.g. crash-report build facts) get this workspace's resolution.
    for member in members:
        target = destination / member
        target.mkdir(parents=True, exist_ok=True)
        for entry in (ROOT / member).iterdir():
            (target / entry.name).symlink_to(entry)

    for path in ("assets", "docs", "packaging", "scripts", "third-party", NATIVE / "runtime-helpers"):
        (destination / path).symlink_to(ROOT / path, target_is_directory=True)

    manifest = replace_version(manifest, "rust-version", RUST_VERSION)
    for key, version in PINS.items():
        inline = isinstance(workspace["dependencies"][key], dict)
        manifest = replace_version(manifest, key, version, inline=inline)
    (destination / NATIVE / "Cargo.toml").write_text(manifest)
    # Preserve the lockfile timestamp so recreating the workspace alone does
    # not invalidate the build scripts that read it.
    shutil.copy2(HERE / "Cargo.lock", destination / NATIVE / "Cargo.lock")
    for name in ("deny.toml", "gpui-compat.rs", "gpui-test-node.rs"):
        (destination / NATIVE / name).symlink_to(ROOT / NATIVE / name)


if __name__ == "__main__":
    stage(Path(sys.argv[1]))
