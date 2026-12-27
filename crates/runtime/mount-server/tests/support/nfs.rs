//! A blocking NFSv3 client of the tests: a few procedures over one TCP connection.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU32, Ordering};

use super::rpc::{RecordReader, Xdr, XdrOut, call, reply_body};

/// One connection to a session's server.
#[derive(Debug)]
pub struct Nfs {
    stream: TcpStream,
    xid: u32,
    pub uid: u32,
}

/// What a call answered: the NFS status and the rest of the body.
#[derive(Debug)]
pub struct Reply {
    pub status: u32,
    pub body: Vec<u8>,
}

impl Nfs {
    pub fn connect(port: u16) -> Nfs {
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(30)))
            .unwrap();
        // No two connections send a call of the same number, as no two clients do.
        static CONNECTIONS: AtomicU32 = AtomicU32::new(1);
        Nfs {
            stream,
            xid: CONNECTIONS.fetch_add(1, Ordering::Relaxed) << 16,
            uid: 0,
        }
    }

    pub fn raw(&mut self, program: u32, procedure: u32, args: &[u8]) -> Vec<u8> {
        self.xid += 1;
        let record = call(self.xid, program, 3, procedure, self.uid, self.uid, args);
        self.stream.write_all(&record).unwrap();
        let mut reader = RecordReader::default();
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let n = self.stream.read(&mut buf).unwrap();
            assert!(n > 0, "the server closed the connection");
            reader.push(&buf[..n]);
            if let Some(record) = reader.next_record().unwrap() {
                let (xid, body) = reply_body(&record).expect("an accepted success");
                assert_eq!(xid, self.xid);
                return body.to_vec();
            }
        }
    }

    fn nfs(&mut self, procedure: u32, args: XdrOut) -> Reply {
        let body = self.raw(100_003, procedure, &args.into_bytes());
        let status = u32::from_be_bytes(body[..4].try_into().unwrap());
        Reply {
            status,
            body: body[4..].to_vec(),
        }
    }

    pub fn mount_root(&mut self) -> Vec<u8> {
        let mut args = XdrOut::default();
        args.opaque(b"/");
        let body = self.raw(100_005, 1, &args.into_bytes());
        let mut x = Xdr::new(&body);
        assert_eq!(x.u32(), Some(0));
        x.opaque(64).unwrap().to_vec()
    }

    pub fn lookup(&mut self, dir: &[u8], name: &str) -> Result<Vec<u8>, u32> {
        let mut args = XdrOut::default();
        args.opaque(dir).opaque(name.as_bytes());
        let reply = self.nfs(3, args);
        if reply.status != 0 {
            return Err(reply.status);
        }
        Ok(Xdr::new(&reply.body).opaque(64).unwrap().to_vec())
    }

    pub fn create(&mut self, dir: &[u8], name: &str) -> Result<Vec<u8>, u32> {
        let mut args = XdrOut::default();
        args.opaque(dir).opaque(name.as_bytes()).u32(0);
        args.bool(false)
            .bool(false)
            .bool(false)
            .bool(false)
            .u32(0)
            .u32(0);
        let reply = self.nfs(8, args);
        if reply.status != 0 {
            return Err(reply.status);
        }
        let mut x = Xdr::new(&reply.body);
        assert_eq!(x.bool(), Some(true));
        Ok(x.opaque(64).unwrap().to_vec())
    }

    pub fn mkdir(&mut self, dir: &[u8], name: &str) -> Result<Vec<u8>, u32> {
        let mut args = XdrOut::default();
        args.opaque(dir).opaque(name.as_bytes());
        args.bool(false)
            .bool(false)
            .bool(false)
            .bool(false)
            .u32(0)
            .u32(0);
        let reply = self.nfs(9, args);
        if reply.status != 0 {
            return Err(reply.status);
        }
        let mut x = Xdr::new(&reply.body);
        assert_eq!(x.bool(), Some(true));
        Ok(x.opaque(64).unwrap().to_vec())
    }

    pub fn write(&mut self, file: &[u8], offset: u64, data: &[u8]) -> Result<(), u32> {
        let mut args = XdrOut::default();
        args.opaque(file)
            .u64(offset)
            .u32(data.len() as u32)
            .u32(2)
            .opaque(data);
        let reply = self.nfs(7, args);
        if reply.status != 0 {
            return Err(reply.status);
        }
        Ok(())
    }

    pub fn read(&mut self, file: &[u8], offset: u64, count: u32) -> Result<Vec<u8>, u32> {
        let mut args = XdrOut::default();
        args.opaque(file).u64(offset).u32(count);
        let reply = self.nfs(6, args);
        if reply.status != 0 {
            return Err(reply.status);
        }
        let mut x = Xdr::new(&reply.body);
        if x.bool() == Some(true) {
            x.fixed(84).unwrap();
        }
        let _count = x.u32().unwrap();
        let _eof = x.bool().unwrap();
        Ok(x.opaque(1 << 20).unwrap().to_vec())
    }

    pub fn getattr(&mut self, handle: &[u8]) -> Result<(), u32> {
        let mut args = XdrOut::default();
        args.opaque(handle);
        let reply = self.nfs(1, args);
        if reply.status != 0 {
            return Err(reply.status);
        }
        Ok(())
    }

    pub fn remove(&mut self, dir: &[u8], name: &str) -> Result<(), u32> {
        let mut args = XdrOut::default();
        args.opaque(dir).opaque(name.as_bytes());
        let reply = self.nfs(12, args);
        if reply.status != 0 {
            return Err(reply.status);
        }
        Ok(())
    }
}
