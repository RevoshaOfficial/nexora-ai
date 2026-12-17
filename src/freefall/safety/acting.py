"""One agent acts on this computer at a time.

A run that moves the pointer or types (CLI `run --live`, and any app or
`connect` session outside Dry-run and Guide) holds an exclusive lock on a
file at a fixed path in the user's home, whatever `data_dir` says. Another
run that would act while it is held refuses to start: two agents typing into
the same screen fight over it, and a model that types a Freefall command into
a terminal (public #63) cannot start a second agent behind the first one's
back, however the command was typed (in pieces, from shell history, through
an alias).

The lock is flock on macOS and Linux and msvcrt.locking on Windows. Both
belong to the open file, so a run that crashes or is killed lets go at once,
and two sessions in one brain exclude each other like two processes do.
"""

from __future__ import annotations

import os
import ctypes
import hashlib
import threading
from ctypes import wintypes
from contextlib import contextmanager
from pathlib import Path
from typing import Iterator

try:
    import fcntl
except ImportError:  # Windows: msvcrt.locking below instead
    fcntl = None

FILE_NAME = "acting.lock"
MESSAGE = (
    "Another Freefall agent is acting on this computer. Stop it first (Esc twice, or Stop in the app), then try again."
)


class AgentActing(ValueError):
    """Another run holds the acting lock. A ValueError, so the control
    endpoint and MCP callers get its message, not "control request failed"."""

    def __init__(self, message: str = MESSAGE):
        super().__init__(message)


class LockUnavailable(AgentActing):
    """The lock file cannot be created or opened (a read-only home folder):
    the run refuses, since it could not tell whether another one acts."""

    def __init__(self, exc: OSError):
        why = exc.strerror or type(exc).__name__
        super().__init__(
            f"Freefall cannot create its acting lock ({why}), so it will not act. "
            "Check that your home folder is writable, then try again."
        )


def lock_path() -> Path:
    """Fixed per user: a run cannot pick another lock with --data-dir."""
    return Path.home() / ".freefall" / FILE_NAME


_windows_process_lock = threading.Lock()


def _open_windows_lock(path: Path):
    """Acquire a per-user named mutex; the kernel abandons it if a process dies."""
    if not _windows_process_lock.acquire(blocking=False):
        raise AgentActing()

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    create_mutex = kernel32.CreateMutexW
    create_mutex.argtypes = (wintypes.LPVOID, wintypes.BOOL, wintypes.LPCWSTR)
    create_mutex.restype = wintypes.HANDLE
    identity = hashlib.sha256(str(path.resolve()).casefold().encode("utf-8")).hexdigest()
    name = r"Local\FreefallActing-" + identity
    handle = create_mutex(None, False, name)
    if not handle:
        error = ctypes.get_last_error()
        _windows_process_lock.release()
        raise LockUnavailable(OSError(error, os.strerror(error)))

    wait = kernel32.WaitForSingleObject
    wait.argtypes = (wintypes.HANDLE, wintypes.DWORD)
    wait.restype = wintypes.DWORD
    result = wait(handle, 0)
    if result in (0, 0x80):  # WAIT_OBJECT_0 or WAIT_ABANDONED
        return kernel32, handle
    kernel32.CloseHandle(handle)
    _windows_process_lock.release()
    if result == 0x102:  # WAIT_TIMEOUT
        raise AgentActing()
    error = ctypes.get_last_error()
    raise LockUnavailable(OSError(error, os.strerror(error)))


def _release_windows_lock(kernel32, handle):
    try:
        kernel32.ReleaseMutex(handle)
        kernel32.CloseHandle(handle)
    finally:
        _windows_process_lock.release()


def _try_lock(fd: int) -> bool:
    if fcntl is not None:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return False
        return True
    return True  # Windows uses an exclusive CreateFile handle in acting().


@contextmanager
def acting() -> Iterator[None]:
    """Hold the acting lock for the block; AgentActing at once if another run
    holds it, LockUnavailable if the lock file cannot be opened."""
    path = lock_path()
    try:
        path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        if os.name == "nt":
            kernel32, handle = _open_windows_lock(path)
            try:
                yield
            finally:
                _release_windows_lock(kernel32, handle)
            return
        fd = os.open(path, os.O_CREAT | os.O_RDWR, 0o600)
    except AgentActing:
        raise
    except OSError as exc:
        raise LockUnavailable(exc) from None
    try:
        if not _try_lock(fd):
            raise AgentActing()
        yield
    finally:
        os.close(fd)  # closing releases the POSIX flock
