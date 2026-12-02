use super::*;
use crate::buffer::ADD_CHUNK_SIZE;

fn whole(snapshot: &TextSnapshot) -> String {
    snapshot.read_range(0..snapshot.len())
}

/// Concatenates `chunk_at` reads the way tree-sitter's input callback does.
fn streamed(snapshot: &TextSnapshot) -> String {
    let mut out = String::new();
    loop {
        let chunk = snapshot.chunk_at(out.len());
        if chunk.is_empty() {
            return out;
        }
        out.push_str(chunk);
    }
}

#[test]
fn snapshot_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync + 'static>() {}
    assert_send_sync::<TextSnapshot>();
}

#[test]
fn empty_buffer_snapshot() {
    let snapshot = TextBuffer::new().snapshot();
    assert!(snapshot.is_empty());
    assert_eq!(whole(&snapshot), "");
    assert_eq!(snapshot.chunk_at(0), "");
}

#[test]
fn snapshot_is_unchanged_by_later_edits() {
    let mut b = TextBuffer::from_text("fn main() {}\n");
    b.insert(11, "\n    let");
    let snapshot = b.snapshot();
    let text = whole(&snapshot);

    // Coalescing extends the tail piece the snapshot copied.
    b.insert(19, " x = 1;");
    b.insert(3, "αβ");
    b.delete(0..2);
    b.insert(b.len(), &"y".repeat(ADD_CHUNK_SIZE));
    b.replace(0..b.len(), "gone");

    assert_eq!(whole(&snapshot), text);
    assert_eq!(text, "fn main() {\n    let}\n");
    assert_eq!(streamed(&snapshot), text);
}

#[test]
fn chunk_at_reads_from_inside_a_piece() {
    let mut b = TextBuffer::from_text("hello world");
    b.insert(5, ",");
    let snapshot = b.snapshot();
    assert_eq!(snapshot.chunk_at(0), "hello");
    assert_eq!(snapshot.chunk_at(2), "llo");
    assert_eq!(snapshot.chunk_at(5), ",");
    assert_eq!(snapshot.chunk_at(8), "orld");
    assert_eq!(snapshot.chunk_at(12), "");
}
