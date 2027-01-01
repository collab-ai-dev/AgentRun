//! A broker's object as the byte source layer readers read through.

use agentrun_layer_codec::ByteSource;

use crate::broker::RangeBroker;
use crate::error::ReadError;
use crate::object::{ObjectRef, ReadKind};

/// One object read through a broker: a layer reader (an LSMT index, a ZFile frame, a chain read)
/// reads it at offsets from a thread that is not an async runtime's (a device queue, a blocking
/// task). Local classes answer on the calling thread; a fetch blocks it on the broker's runtime.
#[derive(Clone, Debug)]
pub struct BrokerObject {
    broker: RangeBroker,
    object: ObjectRef,
    kind: ReadKind,
}

impl BrokerObject {
    /// The object.
    pub fn object(&self) -> &ObjectRef {
        &self.object
    }
}

impl RangeBroker {
    /// `object` as a byte source whose reads are of `kind`.
    pub fn byte_source(&self, object: ObjectRef, kind: ReadKind) -> BrokerObject {
        BrokerObject {
            broker: self.clone(),
            object,
            kind,
        }
    }
}

impl ByteSource for BrokerObject {
    type Error = ReadError;

    fn len(&self) -> u64 {
        self.object.size
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), ReadError> {
        self.broker
            .read_blocking(&self.object, offset, buf, self.kind)
    }

    fn holds(&self, offset: u64, length: u64) -> bool {
        self.broker.holds(&self.object, offset, length)
    }

    fn holds_now(&self, offset: u64, length: u64) -> bool {
        self.broker.holds_now(&self.object, offset, length)
    }

    fn read_held(&self, offset: u64, buf: &mut [u8]) -> Result<bool, ReadError> {
        self.broker.read_held(&self.object, offset, buf, self.kind)
    }

    fn withdraw(&self, offset: u64, length: u64) -> Result<(), ReadError> {
        self.broker.withdraw_blocking(&self.object, offset, length)
    }

    fn read_again(
        &self,
        offset: u64,
        buf: &mut [u8],
        check: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<bool, ReadError> {
        (self.broker).read_again_blocking(&self.object, offset, buf, self.kind, check)
    }

    fn format_checked(&self) {
        self.broker.mark_format_checked(&self.object);
    }
}
