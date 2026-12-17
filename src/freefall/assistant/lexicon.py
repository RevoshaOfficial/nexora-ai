"""Literal aliases for registered actions. Never interpret user JSON as code or regex."""
import json
import re
from pathlib import Path
from functools import lru_cache

DEFAULTS = Path(__file__).with_name("vocabulary")
MODULES = ("actions", "browser", "media", "confirmations", "corrections", "misheard")
OPAQUE = re.compile(r"^(?:type|dictate|write|say|search|google|look up|find|when I say)\s", re.I)


def key(value):
    if not isinstance(value, str) or not value.isprintable() or not value.strip() or len(value) > 120:
        raise ValueError("Expected a short, printable phrase")
    return " ".join(value.casefold().split()).strip(" .!?,")


def pattern(words):
    return "(?:" + "|".join(map(re.escape, sorted(words, key=len, reverse=True))) + ")"


@lru_cache(maxsize=1)
def defaults():
    return {name: json.loads((DEFAULTS / (name + ".json")).read_text()) for name in MODULES}


def version(root):
    files = root / "config/vocabulary"
    result = []
    for name in MODULES:
        try:
            result.append((files / (name + ".json")).stat().st_mtime_ns)
        except FileNotFoundError:
            result.append(None)
    return tuple(result)


def install(root):
    folder = root / "config/vocabulary"
    if any(p.is_symlink() for p in (root, root / "config", folder)):
        raise ValueError("Refusing a symlinked vocabulary folder")
    folder.mkdir(parents=True, exist_ok=True)
    for name in MODULES:
        path = folder / (name + ".json")
        if not path.exists():
            with path.open("xb") as output:
                output.write((DEFAULTS / path.name).read_bytes())


class Lexicon:
    def __init__(self, root):
        self.exact, self.verbs, self.targets, self.answers = {}, {}, {}, {}
        groups = {}
        for name, base in defaults().items():
            path = root / "config/vocabulary" / (name + ".json")
            if path.is_symlink() or path.parent.is_symlink():
                raise ValueError("Use local vocabulary files")
            try:
                data = json.loads(path.read_text()) if path.exists() else {}
            except json.JSONDecodeError as error:
                raise ValueError(f"{path.name} line {error.lineno}: {error.msg}") from error
            if not isinstance(data, dict) or data.keys() - base.keys():
                raise ValueError(f"Unknown action in {path.name}")
            for action, aliases in (base | data).items():
                if not isinstance(aliases, list) or len(aliases) > 128:
                    raise ValueError(f"Expected phrase list for {action}")
                words = [key(v) for v in aliases]
                if any(not word for word in words):
                    raise ValueError(f"Blank phrase in {path.name}")
                if action in ("connector", "correction", "polite"):
                    groups[action] = pattern(words) if words else "(?!)"
                    continue
                if name == "confirmations":
                    dest = self.answers
                    if any(word in ("stop", "abort", "emergency stop", "stop everything") for word in words):
                        raise ValueError("Stop is reserved")
                elif name == "misheard":
                    dest = self.targets
                elif action.endswith(" {target}"):
                    dest = self.verbs
                else:
                    dest = self.exact
                    words.append(action)
                for word in words:
                    if dest.setdefault(word, action) != action:
                        raise ValueError(f"Ambiguous phrase {word} in {path.name}")
        for word in ("yes", "no", "cancel"):
            if self.answers.setdefault(word, "yes" if word == "yes" else "no") != ("yes" if word == "yes" else "no"):
                raise ValueError("Cannot reverse yes, no or cancel")
        if any(self.answers.get(word) == "yes" for word, op in self.exact.items() if op in ("stop", "thanks", "go to sleep")):
            raise ValueError("Feedback and stop phrases cannot approve actions")
        self.correcting = re.compile("^" + groups["correction"] + r"[, ]+", re.I)
        self.reply_start = re.compile("^" + pattern(self.answers) + r"\b")
        claude = [word for word, target in self.targets.items() if target == "Claude"]
        self.claude = re.compile(r"^(open|close|launch|quit|switch to|minimi[sz]e|maximi[sz]e|hide|restore)"
                                 r"(?:\s*[-–—,:]\s*|\s+dash\s+|\s+|)(?:the )?(" +
                                 pattern(["claude", *claude]) + r")(?: window)?[.!?]*$", re.I)
        self.prefix = re.compile("^" + pattern(self.verbs) + r"\s+(.+)$", re.I)
        self.lead = re.compile("^(?:" + groups["polite"] + "|" + groups["correction"] + r")[, ]+", re.I)
        self.join = re.compile(r",?\s+" + groups["connector"] + r"[, ]+|,\s*(?=" + pattern(self.verbs) + r"\s)", re.I)

    def translate(self, text, router):
        if not text.isprintable() or not text.strip() or len(text) > 500 or OPAQUE.match(text):
            return text
        original = text
        if re.match(r"^(?:go to|take me to|jump to) (?:the )?(?:top|bottom|next|previous|address bar|url)\b", text, re.I):
            return text
        for _ in range(3):
            text = self.lead.sub("", text, count=1)
        if OPAQUE.match(text) or not text.strip():
            return text or original
        if re.match(r"^(?:play|put on|listen to) ", text, re.I) and router.shortcut(text):
            return text
        text = re.sub(r"(?:,? for me|,? please| as well){1,2}[.!?]*$", "", text, flags=re.I)
        label = text.casefold().strip(" .!?,")
        if label in router.phrases:
            return "open downloads folder" if router.phrases[label].casefold() == "open downloads" else router.phrases[label]
        if self.correcting.match(original) and (label in router.names or label in self.targets or label in router.websites):
            return "open " + router.names.get(label, self.targets.get(label, label))
        if match := self.claude.fullmatch(text):
            return match[1].casefold() + " " + router.names.get(match[2].casefold(), "Claude")
        if label in ("exit full screen", "exit fullscreen"):
            return text
        if label == "open downloads folder":
            return "open downloads folder"
        if label == "open downloads":
            return "browser downloads"
        if label in ("maximise this window", "maximize this window", "minimise this window", "minimize this window"):
            return text
        if label in self.exact:
            return self.exact[label]
        if m := self.prefix.fullmatch(text):
            verb = self.verbs[m[0][:m.start(1)].strip().casefold()].split(" {")[0]
            if verb == "play":
                return "play " + m[1]
            if verb == "open" and re.fullmatch(r"(?:a |one )?(?:fresh|new|another|blank) (?:browser )?(?:tab|window)", m[1], re.I):
                return "new " + m[1].split()[-1].casefold()
            target = re.sub(r"^(?:the|my) ", "", m[1], flags=re.I).rstrip(".!?")
            name = target.casefold()
            if name in router.names and name != "mail":
                target = router.names[name]
            elif name not in router.names or name == "mail" and verb == "open":
                target = self.targets.get(name, target)
            if name == "downloads" and verb == "open":
                return "open downloads folder"
            if name in router.names or name in self.targets or name in router.websites or name in router.folders:
                return verb + " " + target
            if verb in ("close", "quit", "switch to") or (
                not re.search(r"\b(?:that|the|application|app|and|then|or|if|on)\b", m[1], re.I)
                and re.fullmatch(r"[\w '-]{1,60}", target)
            ):
                return verb + " " + m[1]
        return text
