from __future__ import annotations

from freefall.config import load_config


def test_load_config_reads_ignored_dotenv_from_working_directory(tmp_path, monkeypatch):
    monkeypatch.chdir(tmp_path)
    monkeypatch.delenv("GEMINI_API_KEY", raising=False)
    env_file = tmp_path / ".env"
    env_file.write_text("GEMINI_API_KEY=local-test-key\n", encoding="utf-8")
    monkeypatch.setenv("FREEFALL_ENV_FILE", str(env_file))

    cfg = load_config()

    assert cfg.api_key("gemini") == "local-test-key"
    assert cfg.api_key_source("gemini") == "GEMINI_API_KEY"


def test_load_config_explicit_dotenv_path_does_not_override_process_environment(tmp_path, monkeypatch):
    env_file = tmp_path / "secrets.env"
    env_file.write_text("GEMINI_API_KEY=file-key\n", encoding="utf-8")
    monkeypatch.setenv("FREEFALL_ENV_FILE", str(env_file))
    monkeypatch.setenv("GEMINI_API_KEY", "process-key")

    cfg = load_config()

    assert cfg.api_key("gemini") == "process-key"
