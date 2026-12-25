//! Parsing a document a piece at a time, as browsers do: the parser stops
//! at the end of each `<script>` element, so the browser can run it before
//! the rest of the page is parsed.
//! See <https://html.spec.whatwg.org/multipage/parsing.html#scriptEndTag>

use std::collections::VecDeque;

use html5ever::TokenizerResult;
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{BufferQueue, Tokenizer, TokenizerOpts};
use html5ever::tree_builder::{TreeBuilder, TreeBuilderOpts};

use crate::sink::Sink;
use crate::{Document, NodeId};

/// An HTML document being parsed. [`Parser::next_script`] parses on to the
/// next `</script>`; while the parser waits there, the document parsed so
/// far can be read and changed with [`Parser::document`], and the parser
/// goes on from wherever the changes leave it. [`Parser::write`] adds
/// text there, as `document.write` does.
pub struct Parser {
    /// html5ever's tokenizer, which splits the text into tags and text and
    /// passes them to its tree builder, which passes what to build to our
    /// [`Sink`].
    tokenizer: Tokenizer<TreeBuilder<NodeId, Sink>>,
    /// The text not yet parsed.
    input: BufferQueue,
    /// A `<script>` that written text ended (see [`Parser::write`]), to be
    /// given by the next [`Parser::next_script`].
    pending_script: Option<NodeId>,
    /// Written text after `pending_script`, not yet parsed: it comes
    /// before `input`.
    written: VecDeque<StrTendril>,
    /// Whether the whole document has been parsed.
    ended: bool,
}

impl Parser {
    /// Starts parsing `html`, for a page whose scripts run (`scripting`) or
    /// not; see [`Document::parse_with_scripting`]. Nothing is parsed
    /// until [`Parser::next_script`].
    pub fn new(html: &str, scripting: bool) -> Parser {
        let options = TreeBuilderOpts {
            scripting_enabled: scripting,
            ..Default::default()
        };
        let tree_builder = TreeBuilder::new(Sink::new(), options);
        let tokenizer = Tokenizer::new(tree_builder, TokenizerOpts::default());
        let input = BufferQueue::default();
        input.push_back(StrTendril::from_slice(html));
        Parser {
            tokenizer,
            input,
            pending_script: None,
            written: VecDeque::new(),
            ended: false,
        }
    }

    /// Parses up to the end of the next `<script>` element, and returns it.
    /// At the end of the document, finishes it (closing what is still
    /// open) and returns `None`.
    ///
    /// A `<script>` cut off by the end of the document is not returned:
    /// browsers don't run those.
    pub fn next_script(&mut self) -> Option<NodeId> {
        if self.ended {
            return None;
        }
        // Written text left after a script it ended comes next.
        while let Some(text) = self.written.pop_back() {
            self.input.push_front(text);
        }
        if let Some(script) = self.pending_script.take() {
            return Some(script);
        }
        loop {
            match self.tokenizer.feed(&self.input) {
                TokenizerResult::Script(script) => return Some(script),
                // The page names its character encoding. It was decoded
                // before parsing, so go on.
                TokenizerResult::EncodingIndicator(_) => {}
                TokenizerResult::Done => break,
            }
        }
        self.tokenizer.end();
        self.ended = true;
        None
    }

    /// Parses `text` as if it came next in the document, where the parser
    /// is waiting after a `<script>`, as `document.write` does: at once,
    /// so a script sees what it wrote. If the text ends a `<script>` of
    /// its own, the rest waits, and that script is the next
    /// [`Parser::next_script`] gives (once the script writing has run);
    /// text written meanwhile comes after the rest.
    /// See <https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#document-write-steps>
    pub fn write(&mut self, text: &str) {
        if self.ended {
            return;
        }
        let text = StrTendril::from_slice(text);
        if self.pending_script.is_some() {
            self.written.push_back(text);
            return;
        }
        // A queue of its own, so the parser stops at its end, not at the
        // end of the document.
        let queue = BufferQueue::default();
        queue.push_back(text);
        loop {
            match self.tokenizer.feed(&queue) {
                TokenizerResult::Script(script) => {
                    self.pending_script = Some(script);
                    while let Some(rest) = queue.pop_front() {
                        self.written.push_back(rest);
                    }
                    return;
                }
                TokenizerResult::EncodingIndicator(_) => {}
                TokenizerResult::Done => return,
            }
        }
    }

    /// The document as parsed so far, to read or change.
    pub fn document(&mut self) -> &mut Document {
        // We have the parser to ourselves (`&mut self`), so nothing else
        // can be using the sink's document: `get_mut` lends it without the
        // check `borrow_mut` makes while the program runs.
        self.tokenizer.sink.sink.document.get_mut()
    }

    /// Parses the rest of the document, without stopping at scripts, and
    /// returns it.
    pub fn finish(mut self) -> Document {
        while self.next_script().is_some() {}
        self.tokenizer.sink.sink.document.into_inner()
    }
}
