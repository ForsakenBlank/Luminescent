"""
Opens a vault made by the Rust code with the Python app's own vault_store.py: the other half of the proof that
the two apps share vaults (the Rust tests open the Python-made vault in fixtures/vault_fixture).

    python3 luminescent-rs/tools/check_vault_python.py

It needs only the `cryptography` package (the repo's .venv has it). Everything happens in a temp folder: the
Rust example makes the vault there, and nothing reads or writes a real vault.
"""
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO))

from modules.vault_store import VaultStore  # noqa: E402


def tree_files(node, prefix=""):
    """Every file in an index tree as {"a/b/name": blob}."""
    out = {}
    for name, val in node.items():
        path = f"{prefix}/{name}" if prefix else name
        if isinstance(val, dict):
            out.update(tree_files(val, path))
        else:
            out[path] = val
    return out


def check_contents(store, files, label):
    found = tree_files(store.index["tree"])
    assert sorted(found) == sorted(files), f"{label}: the vault holds {sorted(found)}, expected {sorted(files)}"
    for path, want in files.items():
        parts = path.split("/")
        got = store.read_bytes(parts[:-1], parts[-1])
        assert got == bytes.fromhex(want), f"{label}: {path} does not match"


def main():
    with tempfile.TemporaryDirectory(prefix="lumvault-") as tmp:
        tmp = Path(tmp)
        subprocess.run(["cargo", "run", "--quiet", "-p", "lum-vault", "--example", "make_vault", "--", str(tmp)],
                       cwd=REPO / "luminescent-rs", check=True, stdout=subprocess.DEVNULL)
        expect = json.loads((tmp / "expect.json").read_text(encoding="utf-8"))
        folder = tmp / "vault"

        store = VaultStore(str(folder), str(tmp / "out"))
        assert store.exists() and store.has_decoy() and not store.is_old_format()
        assert store.unlock("wrong password") is None, "a wrong password opened the vault"

        assert store.unlock(expect["password"]) == "real", "the password did not open the Rust vault"
        check_contents(store, expect["files"], "real")
        assert store.index["perm"] == expect["perm"], "the kept copies differ"
        store.lock()

        assert store.unlock(expect["decoy_password"]) == "decoy", "the decoy password did not open the decoy"
        check_contents(store, expect["decoy_files"], "decoy")
        store.lock()

        assert store.unlock_with_recovery(expect["recovery_key"]), "the recovery key did not open the Rust vault"
        check_contents(store, expect["files"], "recovery")

        # and Python can keep working in it: a file added here and the vault reopened
        extra = tmp / "added by python.txt"
        extra.write_text("from Python\n", encoding="utf-8")
        store.add_files([str(extra)], ["notes"], move=False)
        store.lock()
        assert store.unlock(expect["password"]) == "real"
        assert store.read_bytes(["notes"], "added by python.txt") == b"from Python\n"
        store.lock()
    print("OK: the Rust-made vault opens with vault_store.py (password, decoy and recovery key)")


if __name__ == "__main__":
    main()
