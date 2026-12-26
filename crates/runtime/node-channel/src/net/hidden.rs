//! What the network channel's messages print of the secrets they carry: that there is one.

use std::fmt;

use super::v1::SdkRoute;

impl fmt::Debug for SdkRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SdkRoute")
            .field("port", &self.port)
            .field("credential", &self.credential.as_ref().map(|_| "[hidden]"))
            .field("epoch", &self.epoch)
            .finish()
    }
}

#[cfg(test)]
#[path = "hidden.test.rs"]
mod tests;
