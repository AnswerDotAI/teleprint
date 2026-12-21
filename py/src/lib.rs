use pyo3::prelude::*;

fn entries(blocks: &[(String, String)]) -> Vec<(&str, &str)> { blocks.iter().map(|(key, text)| (key.as_str(), text.as_str())).collect() }

/// Stream keyed blocks directly into native terminal scrollback, updating visible rows in place while leaving scrolled-off rows untouched.
///
/// Construct `Transcript(cols, rows)` with the current terminal width and height. Every frame-producing method returns an ANSI string to write to stdout and flush.
#[pyclass(module = "teleprint.core")]
struct Transcript(teleprint::Transcript);

#[pymethods]
impl Transcript {
    /// Create an empty transcript sized to `cols` columns by `rows` rows (clamped to at least 1).
    #[new]
    fn new(cols: u16, rows: u16) -> Self { Self(teleprint::Transcript::new(cols, rows)) }

    /// Append a new block or update the existing block for `key` with `text`, returning the ANSI frame diff.
    fn put(&mut self, key: &str, text: &str) -> String { self.0.put(key, text) }

    /// Replace the full ordered list of `(key, text)` blocks and render an optional editable `tail` draft with a UTF-8 byte `cursor` offset.
    #[pyo3(signature = (blocks, tail="", cursor=None))]
    fn sync(&mut self, blocks: Vec<(String, String)>, tail: &str, cursor: Option<usize>) -> String { self.0.sync(&entries(&blocks), tail, cursor) }

    /// Update terminal dimensions to `(cols, rows)` and synchronize `(key, text)` blocks and optional `tail`/`cursor` in one frame.
    #[pyo3(signature = (cols, rows, blocks, tail="", cursor=None))]
    fn sync_at(&mut self, cols: u16, rows: u16, blocks: Vec<(String, String)>, tail: &str, cursor: Option<usize>) -> String {
        self.0.sync_at(cols, rows, &entries(&blocks), tail, cursor)
    }

    /// Synchronize `(key, source, display)` triples at `(cols, rows)` where `source` tracks logical content and `display` holds width-dependent rendered text (such as wrapped tables).
    #[pyo3(signature = (cols, rows, blocks, tail="", cursor=None))]
    fn sync_projected_at(&mut self, cols: u16, rows: u16, blocks: Vec<(String, String, String)>, tail: &str, cursor: Option<usize>) -> String {
        self.0.sync_projected_at(cols, rows, blocks.iter().map(|(k, s, t)| (k.as_str(), s.as_str(), t.as_str())), tail, cursor)
    }

    /// Update terminal dimensions to `(cols, rows)` and return the ANSI redraw frame (empty when unchanged).
    fn resize(&mut self, cols: u16, rows: u16) -> String { self.0.resize(cols, rows) }

    /// Clear any active `tail` draft and leave the cursor on a clean line below the transcript.
    fn finish(&mut self) -> String { self.0.finish() }

    /// Clear all internal transcript state while keeping the current terminal dimensions.
    fn reset(&mut self) { self.0.reset() }
}

/// Decoded PNG or JPEG image ready for inline Kitty graphics protocol rendering with Unicode placeholders.
#[pyclass(module = "teleprint.core")]
struct Image(teleprint::kitty::Image);

#[pymethods]
impl Image {
    /// Decode a base64-encoded PNG or JPEG string into an `Image`, returning `None` if decoding fails.
    #[staticmethod]
    fn decode(data: &str) -> Option<Self> { teleprint::kitty::Image::decode(data).map(Self) }

    /// Return the image dimensions as `(width, height)` in pixels.
    fn size(&self) -> (u32, u32) { self.0.size() }

    /// Return `(transmit, placeholder)` ANSI strings for a nonzero 24-bit image `id` fit within `max_cols` terminal columns; set `tmux=True` for tmux DCS passthrough.
    ///
    /// Write `transmit` to stdout before rendering a transcript block containing `placeholder`.
    #[pyo3(signature = (id, max_cols, tmux=false))]
    fn render(&self, id: u32, max_cols: u16, tmux: bool) -> PyResult<(String, String)> {
        if !teleprint::kitty::IMAGE_IDS.contains(&id) { return Err(pyo3::exceptions::PyValueError::new_err("image ID must be a nonzero 24-bit integer")); }
        Ok(self.0.render(id, max_cols, tmux))
    }
}

#[pymodule]
fn core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_class::<Image>()?;
    m.add_class::<Transcript>()
}
