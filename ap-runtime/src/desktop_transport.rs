//! Desktop regression adapter. Native networking uses native_transport instead.
use crate::io_budget::Budget;
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};
pub struct DesktopStream {
    inner: TcpStream,
    budget: Budget,
}
impl DesktopStream {
    pub fn connect_timeout(
        address: &SocketAddr,
        timeout: Duration,
        budget: Budget,
    ) -> io::Result<Self> {
        let inner = TcpStream::connect_timeout(address, budget.remaining(timeout)?)?;
        budget.check()?;
        Ok(Self { inner, budget })
    }
}
impl Read for DesktopStream {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.inner
            .set_read_timeout(Some(self.budget.remaining(Duration::from_secs(45))?))?;
        crate::io_budget::completed_transfer(self.inner.read(bytes), &self.budget)
    }
}
impl Write for DesktopStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.inner
            .set_write_timeout(Some(self.budget.remaining(Duration::from_secs(8))?))?;
        crate::io_budget::completed_transfer(self.inner.write(bytes), &self.budget)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.budget.check()
    }
}
