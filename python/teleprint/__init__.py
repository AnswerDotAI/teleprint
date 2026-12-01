"""Stream keyed live transcripts and Kitty images directly into native terminal scrollback.

Each transcript block has a string key: updating a key rewrites visible rows in place while rows that already scrolled off stay untouched. Every frame-producing method on `Transcript` returns an ANSI string to write to stdout and flush.

```{python}
t = Transcript(80, 24)
frames = [t.put("reply", "Working..."), t.put("reply", "42"), t.finish()]
assert all(frames)
```
"""
# - title: Live transcripts

from .core import __version__
from .core import Transcript, Image

__all__ = ["Transcript", "Image"]
