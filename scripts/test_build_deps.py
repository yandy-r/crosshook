"""Regression tests for the build scripts; they never install real system packages."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
LIB = ROOT / "scripts/lib/native-build-deps.sh"
# Must match CROSSHOOK_RUNTIME_HELPERS in scripts/lib/runtime-helpers.sh.
RUNTIME_HELPERS = ("steam-launch-helper.sh", "steam-host-trainer-runner.sh", "steam-helper-common.sh")

# One native UI package per package manager, to tell the sets apart.
UI_PACKAGE = {"fedora": "libxkbcommon-devel", "debian": "libxkbcommon-x11-dev",
              "arch": "libxkbcommon-x11", "opensuse": "wayland-devel"}
CLASSIC_PACKAGE = {"fedora": "webkit2gtk4.1-devel", "debian": "libwebkit2gtk-4.1-dev",
                   "arch": "webkit2gtk-4.1", "opensuse": "pkgconfig(webkit2gtk-4.1)"}


class ScriptStubTestCase(unittest.TestCase):
    """A temp PATH whose package managers, toolchain and pkg-config only log."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.log = self.root / "commands"
        self.release = self.root / "os-release"
        self.release.write_text("ID=fedora\n")
        self.env = dict(os.environ, PATH=f"{self.bin}:/usr/bin:/bin",
                        CROSSHOOK_OS_RELEASE_FILE=str(self.release),
                        DEPS_TEST_LOG=str(self.log), CROSSHOOK_SKIP_HOOK_CHECK="1",
                        DIST_DIR=str(self.root / "dist"),
                        CARGO_TARGET_DIR=str(self.root / "target"))
        for tool in ("apt-get", "dnf", "pacman", "zypper"):
            self.stub(tool, 'printf "%s %s\\n" "${0##*/}" "$*" >> "$DEPS_TEST_LOG"')
        self.stub("sudo", 'exec "$@"')
        for tool in ("cargo", "rustc", "node", "npm", "npx", "cc", "c++", "make", "curl",
                     "file", "pkg-config", "flatpak", "flatpak-builder", "rsvg-convert",
                     "desktop-file-validate", "appstreamcli"):
            self.stub(tool, "exit 0")

    def stub(self, tool, body):
        path = self.bin / tool
        path.write_text("#!/usr/bin/env bash\n" + body + "\n")
        path.chmod(0o755)

    def hermetic_path(self, *stubs):
        """A PATH holding only the named stubs and the system tools the scripts
        call, so a tool absent from it is absent for real (the host toolchain
        in ~/.cargo or mise is never reached)."""
        directory = self.root / "path"
        directory.mkdir()
        for name in stubs:
            shutil.copy2(self.bin / name, directory / name)
        for tool in ("bash", "grep", "dirname", "mkdir", "cp", "rm", "chmod", "stat", "mktemp", "numfmt"):
            os.symlink(shutil.which(tool), directory / tool)
        return str(directory)

    def run_bash(self, body):
        return subprocess.run(["bash", "-c", f'set -euo pipefail; source "{LIB}"; {body}'],
                              env=self.env, text=True, capture_output=True)

    def run_script(self, name, *args, env=None):
        return subprocess.run([str(ROOT / "scripts" / name), *args], env=env or self.env,
                              text=True, capture_output=True)

    def commands(self):
        return self.log.read_text() if self.log.exists() else ""


class BuildDependenciesTest(ScriptStubTestCase):
    def test_distribution_and_derivative_selection(self):
        for release, expected in (("ID=fedora", "dnf"), ("ID=ubuntu", "apt-get"),
                                  ("ID=arch", "pacman"), ("ID=opensuse-tumbleweed", "zypper"),
                                  ('ID=linuxmint\nID_LIKE="ubuntu debian"', "apt-get"),
                                  ('ID=custom\nID_LIKE="fedora"', "dnf"),
                                  ('ID=ubuntu\nID_LIKE="arch"', "apt-get")):
            with self.subTest(release=release):
                self.release.write_text(release + "\n")
                result = self.run_bash("native_build_deps_manager")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout.strip(), expected)

    def test_unknown_distribution_does_not_install(self):
        self.release.write_text("ID=unknown\n")
        result = self.run_bash("native_build_deps_install 1 1")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Unsupported Linux distribution", result.stderr)
        self.assertFalse(self.log.exists())

    def test_all_installers_include_both_binaries_and_packaging_packages(self):
        for distro, native, ui, assets, yes in (
                ("fedora", "webkit2gtk4.1-devel", "libxkbcommon-devel", "librsvg2-tools", "-y"),
                ("debian", "libwebkit2gtk-4.1-dev", "libxkbcommon-x11-dev", "librsvg2-bin", "-y"),
                ("arch", "webkit2gtk-4.1", "libxkbcommon-x11", "librsvg", "--noconfirm"),
                ("opensuse", "pkgconfig(webkit2gtk-4.1)", "libxkbcommon-devel", "rsvg-convert", "--non-interactive")):
            with self.subTest(distro=distro):
                self.release.write_text(f"ID={distro}\n")
                self.log.unlink(missing_ok=True)
                result = self.run_bash("native_build_deps_install 1 1")
                self.assertEqual(result.returncode, 0, result.stderr)
                commands = self.log.read_text()
                for package in (native, ui, assets, "flatpak-builder", "desktop-file-utils", yes):
                    self.assertIn(package, commands)
                # Existing toolchains must not be replaced with distro versions.
                self.assertNotIn(" cargo", commands)
                self.assertNotIn(" nodejs", commands)

    def test_native_ui_packages_cover_every_library_family(self):
        # xkbcommon and xkbcommon-x11, Wayland, Vulkan headers + loader + Mesa
        # drivers, fontconfig, XCB and libudev, per package manager.
        expected = {
            "fedora": ("libxkbcommon-devel", "libxkbcommon-x11-devel", "wayland-devel",
                       "vulkan-headers", "vulkan-loader-devel", "mesa-vulkan-drivers",
                       "fontconfig-devel", "libxcb-devel", "libX11-devel", "systemd-devel"),
            "debian": ("libxkbcommon-dev", "libxkbcommon-x11-dev", "libwayland-dev",
                       "libvulkan-dev", "mesa-vulkan-drivers", "libfontconfig1-dev",
                       "libx11-xcb-dev", "libxcb1-dev", "libudev-dev"),
            "arch": ("libxkbcommon", "libxkbcommon-x11", "wayland", "vulkan-headers",
                     "vulkan-icd-loader", "vulkan-swrast", "fontconfig", "libxcb", "libx11",
                     "systemd-libs"),
            "opensuse": ("libxkbcommon-devel", "libxkbcommon-x11-devel", "wayland-devel",
                         "vulkan-headers", "vulkan-devel", "libvulkan_lvp", "fontconfig-devel",
                         "libxcb-devel", "libX11-devel", "systemd-devel"),
        }
        for distro, packages in expected.items():
            with self.subTest(distro=distro):
                self.release.write_text(f"ID={distro}\n")
                self.log.unlink(missing_ok=True)
                result = self.run_bash("native_build_deps_install 0 0 native")
                self.assertEqual(result.returncode, 0, result.stderr)
                commands = self.log.read_text()
                for package in packages:
                    self.assertIn(package, commands)
                self.assertNotIn(CLASSIC_PACKAGE[distro], commands)
                self.assertNotIn("nodejs", commands)

    def test_tauri_scope_omits_native_ui_packages(self):
        for distro in ("fedora", "debian", "arch", "opensuse"):
            with self.subTest(distro=distro):
                self.release.write_text(f"ID={distro}\n")
                self.log.unlink(missing_ok=True)
                result = self.run_bash("native_build_deps_install 1 0 tauri")
                self.assertEqual(result.returncode, 0, result.stderr)
                commands = self.log.read_text()
                self.assertIn(CLASSIC_PACKAGE[distro], commands)
                self.assertNotIn(UI_PACKAGE[distro], commands)
                self.assertNotIn("xkbcommon", commands)

    def test_unknown_scope_does_not_install(self):
        result = self.run_bash("native_build_deps_install 1 1 bogus")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Unknown dependency scope", result.stderr)
        self.assertFalse(self.log.exists())

    def test_interactive_native_install_omits_packaging(self):
        result = self.run_bash("native_build_deps_install 0 0")
        self.assertEqual(result.returncode, 0, result.stderr)
        commands = self.log.read_text()
        self.assertIn("gtk3-devel", commands)
        self.assertNotIn("flatpak", commands)
        self.assertNotIn("-y", commands)

    def test_apt_update_failure_stops_install(self):
        self.release.write_text("ID=debian\n")
        self.stub("apt-get", 'printf "%s\\n" "$*" >> "$DEPS_TEST_LOG"; exit 1')
        result = self.run_bash("native_build_deps_install 1 1")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.log.read_text().strip(), "update")

    def test_missing_libraries_reported_together(self):
        self.stub("pkg-config", 'case "$*" in *cairo*|*glib-2.0*|*xkbcommon*|*libudev*) exit 1;; esac')
        result = self.run_bash("native_build_deps_check 1")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("library: cairo", result.stderr)
        self.assertIn("library: glib-2.0", result.stderr)
        self.assertIn("library: xkbcommon", result.stderr)
        self.assertIn("library: libudev", result.stderr)
        self.assertIn("PKG_CONFIG_PATH", result.stderr)

    def test_check_reports_only_the_requested_scope(self):
        self.stub("pkg-config", 'case "$*" in *webkit*|*xkbcommon*) exit 1;; esac')
        result = self.run_bash("native_build_deps_check 0 native")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("library: xkbcommon", result.stderr)
        self.assertNotIn("webkit", result.stderr)
        result = self.run_bash("native_build_deps_check 0 tauri")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("library: webkit2gtk-4.1", result.stderr)
        self.assertNotIn("xkbcommon", result.stderr)
        result = self.run_bash("native_build_deps_check 0 bogus")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Unknown dependency scope", result.stderr)

    def test_native_scope_does_not_require_node(self):
        for tool in ("node", "npm"):
            (self.bin / tool).unlink()
        self.stub("pkg-config", 'case "$*" in *webkit*|*gtk*) exit 1;; esac')
        result = self.run_bash("native_build_deps_check 0 native")
        self.assertEqual(result.returncode, 0, result.stderr)
        result = self.run_bash("native_build_deps_check 0")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Missing build tool: node", result.stderr)

    def test_check_only_never_installs(self):
        result = self.run_script("install-native-build-deps.sh", "--check", "--flatpak")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("are ready", result.stdout)
        self.assertFalse(self.log.exists())

    def test_install_failure_stops_before_success(self):
        self.stub("dnf", "exit 19")
        result = self.run_script("install-native-build-deps.sh", "--yes")
        self.assertEqual(result.returncode, 19)
        self.assertNotIn("are ready", result.stdout)

    def test_only_flags_are_exclusive(self):
        for script, args in (("install-native-build-deps.sh", ("--check",)),
                             ("build-release-binary.sh", ())):
            with self.subTest(script=script):
                result = self.run_script(script, *args, "--only-native", "--only-tauri")
                self.assertEqual(result.returncode, 1)
                self.assertIn("mutually exclusive", result.stderr)
        self.assertFalse(self.log.exists())


class ReleaseBinaryScriptTest(ScriptStubTestCase):
    """build-release-binary.sh with a cargo that only records what it was asked."""

    def setUp(self):
        super().setUp()
        out = "${CARGO_TARGET_DIR}/x86_64-unknown-linux-gnu/release"
        self.stub("cargo", f'''
printf 'cargo %s | CARGO_PROFILE_RELEASE_OPT_LEVEL=%s\\n' "$*" "${{CARGO_PROFILE_RELEASE_OPT_LEVEL-<unset>}}" >> "$DEPS_TEST_LOG"
case "$*" in
"tauri build"*) test "${{CARGO_PROFILE_RELEASE_OPT_LEVEL-}}" = z || exit 91; mkdir -p "{out}"; printf x > "{out}/crosshook-native"; chmod +x "{out}/crosshook-native" ;;
*" -p crosshook-ui "*) test "${{CARGO_PROFILE_RELEASE_OPT_LEVEL-<unset>}}" != z || exit 92; mkdir -p "{out}"; printf x > "{out}/crosshook-ui"; chmod +x "{out}/crosshook-ui" ;;
esac''')
        self.stub("npm", 'printf "npm %s\\n" "$*" >> "$DEPS_TEST_LOG"')
        self.stub("strip", ': > "$2"')
        self.stub("pkg-config", 'case "$*" in *xkbcommon*) exit 1;; esac')

    def fallback_repo(self, kind):
        repo = self.root / f"fallback-{kind}"
        (repo / "scripts/lib").mkdir(parents=True)
        shutil.copy2(ROOT / "scripts/build-release-binary.sh", repo / "scripts/build-release-binary.sh")
        shutil.copy2(ROOT / "scripts/lib/build-paths.sh", repo / "scripts/lib/build-paths.sh")
        shutil.copy2(ROOT / "scripts/lib/runtime-helpers.sh", repo / "scripts/lib/runtime-helpers.sh")
        install_deps = repo / "scripts/install-native-build-deps.sh"
        install_deps.write_text("#!/usr/bin/env bash\nexit 0\n")
        install_deps.chmod(0o755)
        helpers = repo / "src/crosshook-native/runtime-helpers"
        helpers.mkdir(parents=True)
        for name in RUNTIME_HELPERS:
            helper = helpers / name
            helper.write_text("#!/bin/sh\n")
            helper.chmod(0o755)
        return repo, repo / "scripts/build-release-binary.sh"

    def install_classic_cli_stub(self, path, name):
        out = "${CARGO_TARGET_DIR}/x86_64-unknown-linux-gnu/release"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("#!/usr/bin/env bash\n" + f'''
printf '{name} %s | CARGO_PROFILE_RELEASE_OPT_LEVEL=%s\\n' "$*" "${{CARGO_PROFILE_RELEASE_OPT_LEVEL-<unset>}}" >> "$DEPS_TEST_LOG"
test "${{CARGO_PROFILE_RELEASE_OPT_LEVEL-}}" = z || exit 91
mkdir -p "{out}"
printf x > "{out}/crosshook-native"
chmod +x "{out}/crosshook-native"
''')
        path.chmod(0o755)

    def test_tauri_cli_fallbacks_scope_size_optimization_to_classic(self):
        for kind in ("local", "npx"):
            with self.subTest(kind=kind):
                self.log.unlink(missing_ok=True)
                repo, script = self.fallback_repo(kind)
                self.stub("cargo", 'if [[ "$*" == "tauri --help" ]]; then exit 1; fi; exit 0')
                if kind == "local":
                    cli = repo / "src/crosshook-native/node_modules/.bin/tauri"
                else:
                    cli = self.bin / "npx"
                self.install_classic_cli_stub(cli, kind)
                result = subprocess.run([str(script), "--only-tauri"], env=self.env,
                                        text=True, capture_output=True)
                self.assertEqual(result.returncode, 0, result.stderr)
                expected = "local build" if kind == "local" else "npx tauri build"
                self.assertIn(expected, self.commands())
                self.assertIn("CARGO_PROFILE_RELEASE_OPT_LEVEL=z", self.commands())
                self.assertTrue(os.access(self.env["DIST_DIR"] + "/crosshook-native", os.X_OK))

    def test_default_builds_and_stages_both_binaries(self):
        self.stub("pkg-config", "exit 0")
        result = self.run_script("build-release-binary.sh")
        self.assertEqual(result.returncode, 0, result.stderr)
        commands = self.commands()
        self.assertIn("cargo tauri build --target x86_64-unknown-linux-gnu --no-bundle", commands)
        self.assertIn("cargo build --release -p crosshook-ui --target x86_64-unknown-linux-gnu", commands)
        self.assertLess(commands.index("tauri build"), commands.index("-p crosshook-ui"))
        for name in ("crosshook-native", "crosshook-ui"):
            self.assertTrue(os.access(self.env["DIST_DIR"] + "/" + name, os.X_OK), name)
            with open(self.env["DIST_DIR"] + f"/{name}.target-triple") as marker:
                self.assertEqual(marker.read(), "x86_64-unknown-linux-gnu\n")
        self.assertIn("Built release binaries (stripped size):", result.stdout)
        self.assertIn("crosshook-native  0.0B", result.stdout)
        self.assertIn("crosshook-ui  0.0B", result.stdout)

    def test_release_build_stages_runtime_helpers_next_to_binaries(self):
        self.stub("pkg-config", "exit 0")
        result = self.run_script("build-release-binary.sh", "--only-native")
        self.assertEqual(result.returncode, 0, result.stderr)
        dist = Path(self.env["DIST_DIR"])
        source_dir = ROOT / "src/crosshook-native/runtime-helpers"
        for name in RUNTIME_HELPERS:
            staged = dist / name
            self.assertTrue(staged.is_file(), name)
            self.assertTrue(os.access(staged, os.X_OK), name)
            self.assertEqual(staged.stat().st_mode & 0o777, 0o755, name)
            self.assertEqual(staged.read_bytes(), (source_dir / name).read_bytes(), name)
            self.assertIn(str(staged), result.stdout)

    def test_release_build_fails_when_a_runtime_helper_is_missing(self):
        repo, script = self.fallback_repo("missing-helper")
        (repo / "src/crosshook-native/runtime-helpers/steam-host-trainer-runner.sh").unlink()
        result = subprocess.run([str(script), "--only-tauri"], env=self.env,
                                text=True, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("steam-host-trainer-runner.sh", result.stderr)
        self.assertIn("runtime helper", result.stderr)

    def test_only_tauri_skips_the_native_ui_build_and_its_check(self):
        result = self.run_script("build-release-binary.sh", "--only-tauri")
        self.assertEqual(result.returncode, 0, result.stderr)
        commands = self.commands()
        self.assertIn("cargo tauri build", commands)
        self.assertNotIn("-p crosshook-ui", commands)
        self.assertTrue(os.access(self.env["DIST_DIR"] + "/crosshook-native", os.X_OK))
        self.assertFalse((Path(self.env["DIST_DIR"]) / "crosshook-ui").exists())
        self.assertIn("Built release binary (stripped size):", result.stdout)

    def test_only_native_skips_tauri_and_node(self):
        self.stub("pkg-config", "exit 0")
        env = dict(self.env, PATH=self.hermetic_path(
            "cargo", "rustc", "pkg-config", "strip", "cc", "c++", "make", "curl", "file"))
        result = self.run_script("build-release-binary.sh", "--only-native", env=env)
        self.assertEqual(result.returncode, 0, result.stderr)
        commands = self.commands()
        self.assertNotIn("tauri", commands)
        self.assertNotIn("npm", commands)
        self.assertIn("cargo build --release -p crosshook-ui", commands)
        self.assertFalse((Path(self.env["DIST_DIR"]) / "crosshook-native").exists())

    def stub_sdk_build(self):
        """Fake the GNOME SDK build: write both binaries and Cargo dep-info
        naming SDK_BUILT_FROM (default: the staged workspace being built)."""
        self.stub("pkg-config", "exit 0")
        self.stub("flatpak", '''
case "$*" in
  --default-arch) echo x86_64 ;;
  *--command=getconf*) echo 'glibc 2.43' ;;
  *--command=bash*)
    for arg; do
      case "$arg" in
        --env=CARGO_TARGET_DIR=*) sdk_target="${arg#--env=CARGO_TARGET_DIR=}" ;;
      esac
    done
    workspace="${@: -2:1}"
    grep -q 'rust-version = "1.98.1"' "$workspace/src/crosshook-native/Cargo.toml" || exit 1
    grep -q 'version = "=0.3.14"' "$workspace/src/crosshook-native/Cargo.toml" || exit 1
    checkout="$(realpath "$workspace/src/crosshook-native/crates/crosshook-ui/src/../../../../../")"
    cmp "$checkout/packaging/flatpak/native/Cargo.lock" "$workspace/src/crosshook-native/Cargo.lock" || exit 1
    built_from="$(realpath "${SDK_BUILT_FROM:-$workspace}")"
    release="$sdk_target/x86_64-unknown-linux-gnu/release"
    mkdir -p "$release"
    printf sdk > "$release/crosshook-ui"
    printf cli > "$release/crosshook"
    for pair in crosshook-ui:crosshook-ui crosshook:crosshook-cli; do
      printf '%s: %s/src/crosshook-native/crates/%s/src/main.rs\\n' \\
        "$release/${pair%%:*}" "$built_from" "${pair#*:}" > "$release/${pair%%:*}.d"
    done
    ;;
  *) exit 1 ;;
esac''')
        self.stub("objdump", "echo '*UND* (GLIBC_2.34)'")

    def test_sdk_preview_and_host_build_share_the_output_directory(self):
        self.stub_sdk_build()
        for script, args in (
            ("build-release-binary.sh", ("--only-native",)),
            ("build-native-preview-binary.sh", ()),
            ("build-release-binary.sh", ("--only-native",)),
        ):
            result = self.run_script(script, *args)
            self.assertEqual(result.returncode, 0, result.stderr)

        dist = Path(self.env["DIST_DIR"])
        self.assertEqual((dist / "crosshook-ui").read_text(), "x")
        sdk_binary = dist / "crosshook-ui-gnome-sdk"
        self.assertEqual(sdk_binary.read_text(), "sdk")
        manifest = (ROOT / "packaging/flatpak/dev.crosshook.CrossHook.yml").read_text()
        self.assertIn(f"install -Dm755 {sdk_binary.name} /app/bin/crosshook-ui", manifest)
        cli_binary = dist / "crosshook-gnome-sdk"
        self.assertEqual(cli_binary.read_text(), "cli")
        self.assertIn(f"install -Dm755 {cli_binary.name} /app/bin/crosshook\n", manifest)
        self.assertEqual(sorted(p.name for p in dist.glob(".crosshook*")), [])

    def test_sdk_preview_refuses_a_binary_built_from_another_checkout(self):
        self.stub_sdk_build()
        other = Path(self.env["DIST_DIR"]).parent / "other-worktree"
        other.mkdir()
        env = dict(self.env, SDK_BUILT_FROM=str(other))
        result = self.run_script("build-native-preview-binary.sh", env=env)
        self.assertEqual(result.returncode, 1)
        self.assertIn("built from another checkout", result.stderr)
        dist = Path(self.env["DIST_DIR"])
        self.assertFalse((dist / "crosshook-ui-gnome-sdk").exists())
        self.assertEqual(sorted(p.name for p in dist.glob(".crosshook*")), [])

    def test_missing_native_ui_library_stops_before_either_build(self):
        result = self.run_script("build-release-binary.sh")
        self.assertEqual(result.returncode, 1)
        self.assertIn("library: xkbcommon", result.stderr)
        self.assertIn("install-native-build-deps.sh", result.stderr)
        self.assertFalse(self.log.exists())
        self.assertEqual(list(Path(self.env["DIST_DIR"]).iterdir()), [])

    def test_install_deps_forwards_the_scope_and_yes(self):
        self.release.write_text("ID=fedora\n")
        self.stub("dnf", 'printf "%s %s\\n" "${0##*/}" "$*" >> "$DEPS_TEST_LOG"')
        result = self.run_script("build-release-binary.sh", "--install-deps", "--yes", "--only-tauri")
        self.assertEqual(result.returncode, 0, result.stderr)
        commands = self.commands()
        install = commands[commands.index("dnf install -y"):commands.index("\n", commands.index("dnf install"))]
        self.assertIn("webkit2gtk4.1-devel", install)
        self.assertNotIn("libxkbcommon-devel", install)
        self.assertIn("cargo tauri build", commands)
        self.assertNotIn("-p crosshook-ui", commands)

    def test_flatpak_setup_installs_only_classic_before_packaging(self):
        repo = self.root / "repo"
        (repo / "scripts/lib").mkdir(parents=True)
        for name in ("build-flatpak.sh", "install-native-build-deps.sh"):
            shutil.copy2(ROOT / "scripts" / name, repo / "scripts" / name)
        for name in ("native-build-deps.sh", "build-paths.sh"):
            shutil.copy2(ROOT / "scripts/lib" / name, repo / "scripts/lib" / name)
        build = repo / "scripts/build-release-binary.sh"
        build.write_text('#!/usr/bin/env bash\nprintf "binary-build %s\\n" "$*" >> "$DEPS_TEST_LOG"\nexit 23\n')
        build.chmod(0o755)
        packaging = repo / "packaging/flatpak"
        packaging.mkdir(parents=True)
        for suffix in ("yml", "desktop", "NativePreview.desktop", "metainfo.xml"):
            (packaging / f"dev.crosshook.CrossHook.{suffix}").touch()
        (packaging / "crosshook-native-shim.sh").touch()
        self.stub("flatpak", 'printf "flatpak %s\\n" "$*" >> "$DEPS_TEST_LOG"')
        command = json.loads((ROOT / "package.json").read_text())["scripts"]["flatpak:setup"].split()
        result = subprocess.run([str(repo / command[0]), *command[1:], "--yes"],
                                env=self.env, text=True, capture_output=True)
        self.assertEqual(result.returncode, 23, result.stderr)
        commands = self.commands()
        self.assertIn("webkit2gtk4.1-devel", commands)
        self.assertNotIn("libxkbcommon-devel", commands)
        self.assertIn("flatpak-builder", commands)
        self.assertIn("--arch=x86_64", commands)
        self.assertLess(commands.index("dnf"), commands.index("flatpak install"))
        self.assertLess(commands.index("flatpak install"), commands.index("binary-build --only-tauri"))


class DevNativeScriptTest(ScriptStubTestCase):
    """dev-native.sh mode selection; npm and cargo only record what they ran."""

    def setUp(self):
        super().setUp()
        self.stub("cargo", 'printf "cargo %s | RUST_LOG=%s\\n" "$*" "${RUST_LOG-<unset>}" >> "$DEPS_TEST_LOG"')
        self.stub("npm", 'printf "npm %s\\n" "$*" >> "$DEPS_TEST_LOG"')

    def run_dev(self, *args, env=None):
        return self.run_script("dev-native.sh", *args, env=env or self.env)

    def test_native_mode_runs_crosshook_ui_with_a_dev_rust_log(self):
        result = self.run_dev("--native")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.commands().strip(), "cargo run -p crosshook-ui | RUST_LOG=info,crosshook_ui=debug,crosshook_app=debug,crosshook_core=debug")
        self.assertIn("crosshook.log", result.stdout)
        self.assertIn(f"CARGO_TARGET_DIR={self.env['CARGO_TARGET_DIR']}", result.stdout)
        self.assertNotIn("WEBKIT_DISABLE_DMABUF_RENDERER", result.stdout)
        self.assertNotIn("npm", self.commands())

    def test_native_mode_passes_renderer_and_release_and_keeps_an_exported_rust_log(self):
        env = dict(self.env, RUST_LOG="crosshook_ui=trace")
        result = self.run_dev("--native", "--release", "--renderer", "llvmpipe-gl", env=env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.commands().strip(),
                         "cargo run -p crosshook-ui --release -- --renderer llvmpipe-gl | RUST_LOG=crosshook_ui=trace")
        for renderer in ("auto", "vulkan", "gl", "lavapipe"):
            with self.subTest(renderer=renderer):
                self.log.unlink(missing_ok=True)
                result = self.run_dev("--native", f"--renderer={renderer}")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(f"-- --renderer {renderer} |", self.commands())

    def test_native_mode_rejects_unknown_renderer_and_missing_cargo(self):
        result = self.run_dev("--native", "--renderer", "wgpu")
        self.assertEqual(result.returncode, 1)
        self.assertIn("unknown renderer 'wgpu'", result.stderr)
        self.assertIn("lavapipe", result.stderr)
        self.assertFalse(self.log.exists())
        for args in (("--renderer",), ("--renderer=",), ("--renderer", "--release")):
            result = self.run_dev("--native", *args)
            self.assertEqual(result.returncode, 1)
            self.assertIn("--renderer needs a value", result.stderr)
        result = self.run_script("dev-native.sh", "--native", env=dict(self.env, PATH=self.hermetic_path()))
        self.assertEqual(result.returncode, 1)
        self.assertIn("cargo is required", result.stderr)
        self.assertFalse(self.log.exists())

    def test_native_release_stages_runtime_helpers_next_to_binary(self):
        result = self.run_dev("--native", "--release")
        self.assertEqual(result.returncode, 0, result.stderr)
        target = Path(self.env["CARGO_TARGET_DIR"]) / "release"
        source_dir = ROOT / "src/crosshook-native/runtime-helpers"
        for name in RUNTIME_HELPERS:
            staged = target / name
            self.assertTrue(staged.is_file(), name)
            self.assertTrue(os.access(staged, os.X_OK), name)
            self.assertEqual(staged.stat().st_mode & 0o777, 0o755, name)
            self.assertEqual(staged.read_bytes(), (source_dir / name).read_bytes(), name)
            self.assertIn(str(staged), result.stdout)

    def test_renderer_and_release_need_native_mode(self):
        for args in (("--renderer", "gl"), ("--release",), ("--browser", "--release")):
            with self.subTest(args=args):
                result = self.run_dev(*args)
                self.assertEqual(result.returncode, 1)
                self.assertIn("pass --native", result.stderr)
        result = self.run_dev("--bogus")
        self.assertEqual(result.returncode, 1)
        self.assertIn("unknown argument: --bogus", result.stderr)
        self.assertFalse(self.log.exists())

    def test_browser_and_tauri_modes(self):
        result = self.run_dev("--browser")
        self.assertEqual(result.returncode, 0, result.stderr)
        # npm ci runs first only while node_modules is absent.
        self.assertTrue(self.commands().strip().endswith("npm run dev:browser"), self.commands())
        self.log.unlink()
        result = self.run_dev()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertRegex(self.commands(), r"(?m)^npm exec -- tauri dev --config \S+$")
        self.assertIn("WEBKIT_DISABLE_DMABUF_RENDERER=", result.stdout)
        self.assertIn("--help", self.run_dev("--help").stdout)

    def test_tauri_wayland_retry_forwards_the_same_config_to_x11(self):
        self.stub("npm", '''
            [[ "$1" == ci ]] && exit 0
            [[ "$#" == 6 && "$*" == "exec -- tauri dev --config $6" ]] || exit 2
            [[ -f "$6" ]] || exit 3
            printf '%s %s\\n' "${GDK_BACKEND-unset}" "$6" >> "$DEPS_TEST_LOG"
            [[ "${GDK_BACKEND-}" == x11 ]]
        ''')
        env = dict(self.env, TMPDIR=str(self.root), XDG_SESSION_TYPE="wayland",
                   CROSSHOOK_TAURI_DEV_PORT="1420", CROSSHOOK_TAURI_HMR_PORT="1421")
        env.pop("GDK_BACKEND", None)
        result = self.run_dev(env=env)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        attempts = [line.split(maxsplit=1) for line in self.commands().splitlines()]
        self.assertEqual([backend for backend, _ in attempts], ["unset", "x11"])
        config_path = attempts[0][1]
        self.assertEqual(attempts[1][1], config_path)
        self.assertFalse(Path(config_path).exists())


if __name__ == "__main__":
    unittest.main()
