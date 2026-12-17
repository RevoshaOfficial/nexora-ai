"""Exact title matching. Never interpolate speech into a regex, shell or path."""
from functools import lru_cache
from pathlib import Path
import re
import unicodedata

AUDIO = {".mp3", ".m4a", ".wav", ".flac", ".aac", ".aiff", ".ogg"}


def key(title):
    title = unicodedata.normalize("NFKC", title).casefold().replace("’", "'")
    return " ".join(re.findall(r"[^\W_]+", title.replace("'", "")))


@lru_cache(maxsize=4)
def index(folder, modified):
    tracks = {}
    for file in folder.iterdir():
        if (file.name.startswith(".") or file.suffix.lower() not in AUDIO or file.is_symlink()
                or not file.is_file() or not file.name.isprintable() or len(str(file)) > 200):
            continue
        title = re.sub(r"\s*\[[\w-]{11}\]$", "", file.stem)
        title = re.sub(r"(?i)\s*[\[(]?(?:official\s+)?(?:lyric[s]? video|lyrics?|music video|video|audio|visuali[sz]er)[\])]?\s*$", "", title)
        parts = re.split(r"\s+[-–—]\s+", title, maxsplit=1)
        for alias in {key(title), key(parts[-1]), key(" by ".join(reversed(parts)))}:
            if alias:
                tracks[alias] = None if alias in tracks else str(file)
    return tracks


def lookup(folder, title):
    try:
        root = Path(folder).expanduser()
        return index(root, root.stat().st_mtime_ns).get(key(title))
    except OSError:
        return None
