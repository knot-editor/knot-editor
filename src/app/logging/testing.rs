//! Controls through which tests drive and observe the logging.

use super::*;

/// A subscriber that writes to `writer`.
pub(crate) fn subscriber<W>(writer: W, directive: Option<&str>) -> impl Subscriber
where
    W: for<'writer> MakeWriter<'writer> + 'static,
{
    tracing_subscriber::registry()
        .with(layer(writer, false))
        .with(filter(directive))
}
