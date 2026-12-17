"""A single owner-requested YouTube audio download, independent of the planner."""
import asyncio
import os
from pathlib import Path
import re
import signal
import tempfile
from urllib.parse import parse_qs, urlsplit
import uuid

from . import ROOT

VIDEO = re.compile(r"[A-Za-z0-9_-]{11}")
REQUEST = re.compile(
    r"(?:please )?(?:download|save) (?:(?:this |the |current )?(?:youtube )?(?:song|track|video|audio)"
    r"(?: as (?:an? )?mp3)?(?: to (?:my )?music(?: folder)?)?[.!?]*|(?:(?:this |the )?(?:song|video) )?(?P<url>https://\S+))", re.I
)


def video_id(address):
    try:
        url = urlsplit(address)
        if url.scheme != "https" or not address.isprintable():
            return None
        if url.netloc.lower() == "youtu.be":
            value = url.path.removeprefix("/")
        elif url.netloc.lower() in {"www.youtube.com", "youtube.com", "m.youtube.com", "music.youtube.com"} and url.path == "/watch":
            ids = parse_qs(url.query, keep_blank_values=True, max_num_fields=64).get("v", [])
            value = ids[0] if len(ids) == 1 else ""
        else:
            return None
        return value if VIDEO.fullmatch(value) else None
    except ValueError:
        return None


def arguments(binary, video):
    if not VIDEO.fullmatch(video):
        raise ValueError("Invalid YouTube video ID")
    return [
        str(binary), "--ignore-config", "--no-plugin-dirs", "--no-cache-dir", "--no-playlist",
        "--no-overwrites", "--no-progress", "--socket-timeout", "15",
        "-t", "mp3", "-o", "%(title).110B [%(id)s].%(ext)s",
        "--", "https://www.youtube.com/watch?v=" + video,
    ]


def allowed(s):
    return (s.owner and not s.local and not s.target_app and not s.private_capture
            and s.mode in ("drive", "background") and (s.mode != "drive" or s.consent)
            and not s.stopping and not s.guard_tripped() and not s.frames_held)


async def run(s, router, address):
    notice = s.assistant_notice
    try:
        if not allowed(s):
            return await notice("Download needs Drive or Background with screen sharing")
        if address:
            video = video_id(address)
        elif "assistant.youtube" in s.capabilities:
            token = "video-" + uuid.uuid4().hex
            video = await s.request(token, "assistant.video.request", 2, id=token)
        else:
            video = None
        if not isinstance(video, str) or not VIDEO.fullmatch(video):
            return await notice("Open one YouTube video in Firefox or type download and its URL")
        if not allowed(s):
            return
        if "music" not in router.folders:
            return await notice("Set folders.music in aliases.json first")
        folder = Path(router.folders["music"]).expanduser()
        if not folder.is_dir():
            return await notice("Music folder unavailable")
        if any(p.name.endswith(f"[{video}].mp3") and p.is_file() for p in folder.iterdir()):
            return await notice("Already in Music")
        paths = [Path.home() / ".local/bin", Path.home() / ".nix-profile/bin", Path("/opt/homebrew/bin"), Path("/usr/local/bin")]
        # A GUI launch lacks the interactive shell's PATH. Prefer a complete
        # ffmpeg/ffprobe pair over a standalone ffmpeg binary on Nix Macs.
        if not any((p / "ffprobe").is_file() for p in paths):
            pair = next((p.parent for p in Path("/nix/store").glob("*-ffmpeg*-bin/bin/ffprobe")
                         if p.is_file() and (p.parent / "ffmpeg").is_file()), None)
            if pair:
                paths.insert(0, pair)
        binary = next((p / "yt-dlp" for p in paths if os.access(p / "yt-dlp", os.X_OK)), None)
        if not binary:
            return await notice("yt-dlp unavailable")
        await notice("Downloading one MP3 to Music…")
        cache = ROOT / "cache/tmp"
        cache.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=cache, prefix="song-") as temp:
            env = dict(os.environ, TMPDIR=temp, DENO_DIR=temp, XDG_CACHE_HOME=temp,
                       PATH=os.pathsep.join(map(str, paths)) + ":/usr/bin:/bin")
            if not allowed(s):
                return
            proc = await asyncio.create_subprocess_exec(
                *arguments(binary, video), env=env, cwd=temp, start_new_session=True,
                stdin=asyncio.subprocess.DEVNULL, stdout=asyncio.subprocess.DEVNULL, stderr=asyncio.subprocess.DEVNULL,
            )
            try:
                async with asyncio.timeout(300):
                    code = await proc.wait()
            finally:
                if proc.returncode is None:
                    try:
                        os.killpg(proc.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                    await proc.wait()
            songs = list(Path(temp).glob("*.mp3"))
            if (code != 0 or len(songs) != 1 or songs[0].is_symlink() or not songs[0].is_file()
                    or not songs[0].name.endswith(f"[{video}].mp3") or not songs[0].stat().st_size):
                return await notice("MP3 download failed · check yt-dlp, ffmpeg and video availability")
            if not allowed(s):
                return
            # Same-volume, atomic publication. Never replace an existing track.
            os.link(songs[0], folder / songs[0].name)
        await notice("Saved MP3 · " + songs[0].stem[:48])
    except TimeoutError:
        await notice("MP3 download timed out")
    except OSError:
        await notice("Cannot save MP3 · check the Music folder and tools")
