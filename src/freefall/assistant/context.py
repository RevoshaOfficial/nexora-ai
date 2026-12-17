"""Bounded Mac context. Store action identifiers, never search or dictated text."""
from collections import deque
import re
from urllib.parse import quote_plus

from ..instant import Intent

BROWSERS = {
    "firefox": "org.mozilla.firefox", "safari": "com.apple.Safari",
    "google chrome": "com.google.Chrome", "brave browser": "com.brave.Browser",
    "microsoft edge": "com.microsoft.edgemac",
}
KEYS = {
    "new_tab": ("cmd", "t"), "reopen_tab": ("cmd", "shift", "t"),
    "next_tab": ("control", "tab"), "previous_tab": ("control", "shift", "tab"),
    "back": ("cmd", "["), "forward": ("cmd", "]"), "reload": ("cmd", "r"),
    "find": ("cmd", "f"), "address_bar": ("cmd", "l"),
    "zoom_in": ("cmd", "="), "zoom_out": ("cmd", "-"), "reset_zoom": ("cmd", "0"),
}
PATTERNS = {
    "new_tab": r"(?:(?:open(?: up)?|make|create|give me|start|add|pull up) )?(?:a |one )?(?:new|fresh|blank|another)(?: browser)? tab",
    "reopen_tab": r"(?:reopen|restore|bring back|undo closing) (?:the |my )?(?:(?:last|recently) )?(?:closed )?tab",
    "next_tab": r"(?:(?:switch|go|move) to )?(?:the )?next tab",
    "previous_tab": r"(?:(?:switch|go|move) to )?(?:the )?(?:previous|prev) tab",
    "back": r"(?:go |take me )?back(?: a page)?",
    "forward": r"go forward(?: a page)?",
    "reload": r"(?:refresh|reload)(?: (?:the |this )?(?:page|tab))?",
    "find": r"find(?: (?:on|in) (?:this |the )?page)?|(?:show|open) (?:the )?find bar",
    "address_bar": r"(?:select|focus|go to|highlight) (?:the )?(?:address bar|url)",
    "zoom_in": "zoom in", "zoom_out": "zoom out", "reset_zoom": "reset zoom",
}


def browser(app):
    if not isinstance(app, str):
        return None
    return BROWSERS.get(app.casefold()) or (app if app in BROWSERS.values() else None)


def action(name, bundle):
    return Intent("browser", text=bundle, keys=KEYS[name])


class History:
    def __init__(self):
        self.actions = deque(maxlen=5)

    def remember(self, intent, now):
        if intent.kind == "browser":
            self.actions.append((now, intent))
        else:
            self.actions.clear()

    def last(self, now, bundle):
        while self.actions and now - self.actions[0][0] >= 60:
            self.actions.popleft()
        if self.actions and self.actions[-1][1].text == bundle:
            return self.actions[-1][1]
        self.actions.clear()


def match(request, bundle, recent=None):
    text = re.sub(r"^(?:(?:can|could|would) you )?(?:please )?", "", request, flags=re.I)
    text = re.sub(r"(?:,? please)?[.!?]*$", "", text, flags=re.I)
    if m := re.fullmatch(r"(?:open a new tab and )?(?:google|search (?:google |the web )?for|look up) (.{1,100})", text, re.I):
        if re.search(r"\b(?:password|passcode|secret|token|api key)\b", m[1], re.I):
            return Intent("clarify", text="Please leave private information out of web searches.")
        if not re.search(r"\b(?:and then|then|and (?:open|play|send|click|type|download)|on youtube)\b", m[1], re.I):
            return Intent("search", text="https://www.google.com/search?q=" + quote_plus(m[1]))
    text = text.casefold()
    if text in ("another one", "one more", "do that again", "another"):
        if recent and recent.keys in (KEYS["new_tab"], KEYS["next_tab"], KEYS["previous_tab"]):
            return recent
        return Intent("clarify", text="Which action should I repeat?")
    if text in ("open it", "open that", "go there"):
        return Intent("clarify", text="What should I open?")
    if text == "open a tab":
        text = "open a new tab"
    firefox = text.endswith(" in firefox")
    text = text.removesuffix(" in firefox")
    twice = text in ("go back twice", "go forward twice")
    if twice:
        text = text.removesuffix(" twice")
    for name, pattern in PATTERNS.items():
        if not re.fullmatch(pattern, text):
            continue
        if name == "new_tab" and (not bundle or firefox and bundle != BROWSERS["firefox"]):
            return Intent("sequence", steps=(Intent("open", text="Firefox"), action(name, BROWSERS["firefox"])))
        if not bundle or firefox and bundle != BROWSERS["firefox"]:
            return Intent("clarify", text="Bring the browser you want to control to the front.")
        step = action(name, bundle)
        return Intent("sequence", steps=(step, step)) if twice else step
