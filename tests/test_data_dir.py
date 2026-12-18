"""The data directory holds the brain's control socket, so it must stay private (0700)."""

import ntpath
import sys

import pytest

from freefall.server import socket_path
from freefall.tasks import TaskStore

DATA_ROOT = ".nexora-ai" if sys.platform == "darwin" else ".freefall"


def mode(path):
    return path.stat().st_mode & 0o777


@pytest.fixture
def home(tmp_path, monkeypatch):
    monkeypatch.setenv("HOME", str(tmp_path))
    monkeypatch.setenv("USERPROFILE", str(tmp_path))
    return tmp_path


def test_task_store_creates_a_private_data_dir(home):
    TaskStore(home / DATA_ROOT / "tasks.sqlite").close()
    assert mode(home / DATA_ROOT) == 0o700


def test_cli_then_brain_works_on_a_fresh_home(home):
    # Check Windows home resolution even on POSIX runners.
    assert ntpath.expanduser("~") == str(home)
    TaskStore(home / DATA_ROOT / "tasks.sqlite").close()
    endpoint = "control-8765.json" if sys.platform == "win32" else "control-8765.sock"
    assert socket_path(8765) == home / DATA_ROOT / endpoint


def test_brain_tightens_a_dir_others_could_only_read(home):
    (home / DATA_ROOT).mkdir(mode=0o755)
    (home / DATA_ROOT).chmod(0o755)
    socket_path(8765)
    assert mode(home / DATA_ROOT) == 0o700


@pytest.mark.parametrize("unsafe", [0o775, 0o777, 0o757])
def test_brain_still_refuses_a_dir_others_could_write(home, unsafe):
    (home / DATA_ROOT).mkdir()
    (home / DATA_ROOT).chmod(unsafe)
    with pytest.raises(PermissionError):
        socket_path(8765)
    assert mode(home / DATA_ROOT) == unsafe


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX control socket")
def test_control_directory_cannot_redirect_to_another_profile(home):
    other = home / "legacy-profile"
    other.mkdir(mode=0o755)
    before = mode(other)
    (home / DATA_ROOT).symlink_to(other, target_is_directory=True)
    with pytest.raises(PermissionError, match="symbolic link"):
        socket_path(8765)
    assert mode(other) == before
    assert not list(other.iterdir())
