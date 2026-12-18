"""No live accounts, file migrations, network access or real app preferences."""

import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

from freefall import app_status, cli, config, update
from freefall.app_status import APP_PLACES as DEFAULT_APP_PLACES
from freefall.audio.local_speech import models_root
from freefall.server import socket_path


def test_diagnostic_reads_only_the_nexora_defaults():
    calls = []

    def run(args):
        calls.append(args)
        return SimpleNamespace(returncode=0, stdout="Demo\n")

    assert cli.app_selection(run) == ("Demo", None)
    assert calls == [["/usr/bin/defaults", "read", "ai.nexora.app", "provider"]]


def test_status_does_not_discover_freefall(tmp_path, monkeypatch):
    old = tmp_path / "Applications/Freefall.app"
    old.mkdir(parents=True)
    assert Path("/Applications/Nexora AI.app") in DEFAULT_APP_PLACES
    # conftest replaces the live locations. Exercise the original relative path only.
    relative = tuple(p for p in DEFAULT_APP_PLACES if not p.is_absolute())
    monkeypatch.setattr(app_status, "APP_PLACES", relative)
    assert app_status.installed_app(tmp_path) is None
    current = tmp_path / "Applications/Nexora AI.app"
    current.mkdir()
    assert app_status.installed_app(tmp_path) == current
    assert app_status.status_path(tmp_path) == tmp_path / "Library/Application Support/Nexora AI/readiness.json"


@pytest.mark.skipif(sys.platform != "darwin", reason="Mac profile")
def test_default_data_and_control_paths_are_separate(tmp_path, monkeypatch):
    monkeypatch.setenv("HOME", str(tmp_path))
    monkeypatch.delenv("FREEFALL_MODELS_DIR", raising=False)
    assert models_root() == tmp_path / "Library/Application Support/Nexora AI/models"
    assert Path(config.Config().data_dir) == tmp_path / ".nexora-ai"
    assert socket_path(8765) == tmp_path / ".nexora-ai/control-8765.sock"
    assert not (tmp_path / ".freefall").exists()
    assert config.CONFIG_PATHS[0].parts[-3:] == (".config", "nexora-ai", "config.toml")


def test_preview_cannot_fetch_untrusted_releases(monkeypatch):
    monkeypatch.setattr(update, "_find", lambda *args: pytest.fail("no network in this preview"))
    result = update.check("0.3.0", platform="macos", feed=update.Feed())
    assert result["status"] == "no_key"
    assert result["releases_url"] == "https://github.com/RevoshaOfficial/nexora-ai/releases"
