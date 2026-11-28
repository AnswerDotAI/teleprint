---
title: Python API
description: Stream keyed live transcripts and Kitty images to native terminal scrollback
module: teleprint
---

`teleprint` prints a growing transcript directly into native terminal scrollback. Each block has a string key: updating a key rewrites visible rows in place while rows that already scrolled off stay untouched.

## Transcript

Construct `Transcript(cols, rows)` with the current terminal dimensions. Every frame-producing method returns an ANSI string to write to stdout and flush.

```python
import os, sys

t = Transcript(*os.get_terminal_size())
for frame in (t.put('reply', 'Working...'), t.put('reply', '42'), t.finish()):
    sys.stdout.write(frame)
    sys.stdout.flush()
```

{{< doc Transcript >}}

Use `put()` to append or update a single keyed block.

{{< doc teleprint.Transcript.put >}}

Use `sync()` to replace the full ordered list of `(key, text)` blocks and show an optional editable `tail` draft with a UTF-8 byte `cursor` offset. `sync_at()` updates dimensions in the same call, and `sync_projected_at()` accepts `(key, source, display)` triples for width-dependent layouts such as tables.

{{< doc teleprint.Transcript.sync >}}

{{< doc teleprint.Transcript.sync_at >}}

{{< doc teleprint.Transcript.sync_projected_at >}}

Call `resize()` when the terminal size changes, `finish()` to clear any draft and leave the cursor below the transcript, or `reset()` to clear internal state.

{{< doc teleprint.Transcript.resize >}}

{{< doc teleprint.Transcript.finish >}}

{{< doc teleprint.Transcript.reset >}}

## Kitty images

For Kitty-capable terminals, decode a base64 PNG or JPEG into an `Image` and call `render()` to get the `(transmit, placeholder)` strings to write first and include in a transcript block.

{{< doc Image >}}

{{< doc teleprint.Image.decode >}}

{{< doc teleprint.Image.size >}}

{{< doc teleprint.Image.render >}}
