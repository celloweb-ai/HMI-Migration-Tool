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
    pub fn remaining(&self) -> u64 {
        self.remaining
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
// Workbook writers rewind to patch ZIP headers. Keep the cumulative write
// budget, and never allow a seek to create a sparse allocation beyond it.
impl std::io::Seek for LimitedWriter<std::io::Cursor<Vec<u8>>> {
    fn seek(&mut self, pos: std::io::SeekFrom) -> io::Result<u64> {
        let old = self.inner.position();
        let next = self.inner.seek(pos)?;
        if next > self.inner.get_ref().len() as u64 {
            self.inner.set_position(old);
            return Err(io::Error::other("Posição fora do buffer"));
        }
        Ok(next)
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
