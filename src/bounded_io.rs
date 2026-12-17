//! Enforce a byte budget while serializing, before a partial buffer/file can grow.
use std::io::{self, Write};
pub(crate) struct LimitedWriter<W> {
    inner: W,
    remaining: u64,
}
impl<W> LimitedWriter<W> {
    pub fn new(inner: W, limit: u64) -> Self {
        Self {
            inner,
            remaining: limit,
        }
    }
    pub fn into_inner(self) -> W {
        self.inner
    }
}
impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.remaining {
            return Err(io::Error::other("Saída excede o limite de tamanho"));
        }
        let count = self.inner.write(bytes)?;
        self.remaining -= count as u64;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn serialization_stops_before_crossing_the_budget() {
        let mut output = LimitedWriter::new(Vec::new(), 4);
        output.write_all(b"1234").unwrap();
        assert!(output.write_all(b"5").is_err());
        assert_eq!(output.into_inner(), b"1234");
    }
}
