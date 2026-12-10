"""
Installs a 2.0 release archive with the 1.9.21 updater (core/updates.py), the way a 1.9.x copy does after
"Update now": the proof that the 2.0 downloads keep the names and the layout the old updater expects.

    luminescent-rs/tools/package.sh                                  (after cargo build --release)
    python3 luminescent-rs/tools/check_update_python.py luminescent-rs/dist/Luminescent-linux.tar.gz

It needs PyQt6 (core/updates.py imports QtCore). Everything happens in a temp folder: a stand-in 1.9.21 program
folder is updated in place, the download is a file:// URL, and the new program is started with --smoke and its
own LUMINESCENT_HOME, so nothing touches the real data folder or the network. Linux only (on Windows the old
updater hands the swap to a script that waits for the running copy to quit).
"""
import os
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    archive = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(prefix="lum-update-check-") as tmp:
        tmp = Path(tmp)
        # core/__init__.py makes its data folder on import: keep it in the temp folder
        os.environ["LUMINESCENT_HOME"] = str(tmp / "python-home")
        sys.path.insert(0, str(REPO))
        from core import updates  # noqa: E402

        program = tmp / "apps" / "Luminescent"
        program.mkdir(parents=True)
        (program / "Luminescent").write_text("the 1.9.21 build")
        (program / "_internal").mkdir()
        updates.program_dir = lambda: str(program)

        said = []
        updater = updates.Updater()
        updater.progress.connect(said.append)
        ok, msg = updater._build(archive.as_uri(), "")
        print("\n".join(said))
        if not ok:
            print(f"FAILED: the 1.9.21 updater refused the archive: {msg}")
            return 1
        exe = program / "Luminescent"
        if not os.access(exe, os.X_OK) or exe.read_bytes().startswith(b"the 1.9.21"):
            print(f"FAILED: {exe} is not the new program")
            return 1
        if (program / "_internal").exists():
            print("FAILED: the old program folder was not swapped out")
            return 1
        version = subprocess.run([str(exe), "--version"], capture_output=True, text=True, timeout=30)
        print("the swapped-in program says:", version.stdout.strip())
        env = dict(os.environ, LUMINESCENT_HOME=str(tmp / "rust-home"))
        smoke = subprocess.run([str(exe), "--smoke"], capture_output=True, text=True, timeout=600, env=env)
        print(smoke.stdout.strip().splitlines()[-1] if smoke.stdout.strip() else smoke.stderr[-2000:])
        if smoke.returncode != 0:
            print("FAILED: the new program's self-test failed")
            return 1
        print("OK: 1.9.21's updater installed the archive and the new program starts")
        return 0


if __name__ == "__main__":
    sys.exit(main())
