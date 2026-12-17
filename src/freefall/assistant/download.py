"""A single owner-requested YouTube media download, independent of the planner."""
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
    r"(?:please )?(?:download|save) "
    r"(?:(?:(?:this|the|current) )?(?:youtube )?(?P<kind>song|track|video|audio)"
    r"(?: (?P<link>https?://\S+))?|(?P<url>https?://\S+)|this(?= as ))"
    r"(?: as (?:an? )?(?P<format>mp ?[34]))?(?: to (?:my )?music(?: folder)?)?[.!?]*", re.I
)


def requested_format(match):
    if match["format"]:
        return match["format"].lower().replace(" ", "")
    return "mp4" if (match["kind"] or "").lower() == "video" else "mp3"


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


def arguments(binary, video, fmt="mp3"):
    if fmt not in ("mp3", "mp4"):
        raise ValueError("Unsupported media format")
    if not VIDEO.fullmatch(video):
        raise ValueError("Invalid YouTube video ID")
    return [
        str(binary), "--ignore-config", "--no-plugin-dirs", "--no-cache-dir", "--no-playlist",
        "--no-overwrites", "--no-progress", "--socket-timeout", "15",
        "-t", fmt, "-o", "%(title).110B [%(id)s].%(ext)s",
        "--", "https://www.youtube.com/watch?v=" + video,
    ]


def allowed(s):
    return (s.owner and not s.local and not s.target_app and not s.private_capture
            and s.mode in ("drive", "background") and (s.mode != "drive" or s.consent)
            and not s.stopping and not s.guard_tripped() and not s.frames_held)


async def run(s, router, address, fmt="mp3"):
    if fmt not in ("mp3", "mp4"):
        raise ValueError("Unsupported media format")
    label = fmt.upper()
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
        key = "videos" if fmt == "mp4" and "videos" in router.folders else "music"
        if key not in router.folders:
            return await notice(f"Set folders.{key} in aliases.json first")
        folder = Path(router.folders[key]).expanduser()
        if not folder.is_dir():
            return await notice(f"{key.title()} folder unavailable")
        suffix = f"[{video}].{fmt}"
        if await asyncio.to_thread(lambda: any(p.name.endswith(suffix) and p.is_file() for p in folder.iterdir())):
            return await notice(f"{label} already in {key.title()}")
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
        await notice(f"Downloading one {label} to {key.title()}…")
        # Stage on the destination volume, even when Videos is on an external drive.
        cache = ROOT / "cache/tmp"
        cache.mkdir(parents=True, exist_ok=True)
        with (
            tempfile.TemporaryDirectory(dir=cache) as runtime,
            tempfile.TemporaryDirectory(dir=folder, prefix=".yochat-") as temp,
        ):
            env = dict(os.environ, TMPDIR=runtime, DENO_DIR=runtime, XDG_CACHE_HOME=runtime,
                       PATH=os.pathsep.join(map(str, paths)) + ":/usr/bin:/bin")
            if not allowed(s):
                return
            proc = await asyncio.create_subprocess_exec(
                *arguments(binary, video, fmt), env=env, cwd=temp, start_new_session=True,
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
            outputs = list(Path(temp).glob(f"*.{fmt}"))
            if (code != 0 or len(outputs) != 1 or outputs[0].is_symlink() or not outputs[0].is_file()
                    or not outputs[0].name.endswith(suffix) or not outputs[0].stat().st_size):
                return await notice(f"{label} download failed · check yt-dlp, ffmpeg and video availability")
            if not allowed(s):
                return
            media = outputs[0]
            os.link(media, folder / media.name)
        await notice(f"Saved {label} · " + media.stem[:48])
    except FileExistsError:
        await notice(f"{label} already exists")
    except TimeoutError:
        await notice(f"{label} download timed out")
    except OSError:
        await notice(f"Cannot save {label} · check the destination and tools")
