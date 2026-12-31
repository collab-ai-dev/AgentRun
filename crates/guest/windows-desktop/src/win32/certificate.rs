//! The certificate Windows makes for its RDP listener: a self-signed one in the machine's
//! "Remote Desktop" store, with its key in a container of the older or the newer key service.
//! The helper makes none. It deletes the ones that are there with their keys, so that the next
//! start of the terminal service makes a new one, and reads the digest clients pin.

use std::ptr::null_mut;

use agentrun_desktop_protocol::CertificatePin;
use windows_sys::Win32::Foundation::{CRYPT_E_NOT_FOUND, NTE_BAD_KEYSET, NTE_NOT_FOUND};
use windows_sys::Win32::Security::Cryptography::{
    CERT_CONTEXT, CERT_KEY_PROV_INFO_PROP_ID, CERT_OPEN_STORE_FLAGS, CERT_STORE_OPEN_EXISTING_FLAG,
    CERT_STORE_PROV_SYSTEM_W, CERT_STORE_READONLY_FLAG, CERT_SYSTEM_STORE_LOCAL_MACHINE,
    CRYPT_DELETEKEYSET, CRYPT_KEY_PROV_INFO, CRYPT_MACHINE_KEYSET, CRYPT_SILENT, CertCloseStore,
    CertDeleteCertificateFromStore, CertEnumCertificatesInStore, CertFreeCertificateContext,
    CertGetCertificateContextProperty, CertOpenStore, CryptAcquireContextW, HCERTSTORE,
    NCRYPT_MACHINE_KEY_FLAG, NCRYPT_SILENT_FLAG, NCryptDeleteKey, NCryptFreeObject, NCryptOpenKey,
    NCryptOpenStorageProvider,
};

use super::{failed, last_failed, wide};
use crate::error::{Error, refused};

/// The store the terminal service keeps its own certificate in.
const STORE: &str = "Remote Desktop";

/// The largest description of a key that is read.
const MAX_KEY_DESCRIPTION_BYTES: u32 = 64 << 10;

/// The store, closed once.
struct Store(HCERTSTORE);

impl Drop for Store {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the store was opened and is closed once.
        unsafe { CertCloseStore(self.0, 0) };
    }
}

#[allow(unsafe_code)]
fn open_store(flags: CERT_OPEN_STORE_FLAGS) -> Option<Store> {
    let name = wide(STORE);
    // SAFETY: the system store provider takes the store's NUL-ended name.
    let store = unsafe {
        CertOpenStore(
            CERT_STORE_PROV_SYSTEM_W,
            0,
            0,
            CERT_SYSTEM_STORE_LOCAL_MACHINE | flags,
            name.as_ptr().cast(),
        )
    };
    (!store.is_null()).then_some(Store(store))
}

/// A certificate's context, freed once unless a call took it.
struct Context(*mut CERT_CONTEXT);

impl Drop for Context {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the context came from the store's enumeration and is freed once.
            unsafe { CertFreeCertificateContext(self.0) };
        }
    }
}

impl Context {
    /// Gives the context up to a call that frees it.
    fn into_raw(mut self) -> *mut CERT_CONTEXT {
        std::mem::replace(&mut self.0, null_mut())
    }

    /// The certificate's DER bytes.
    #[allow(unsafe_code)]
    fn der(&self) -> &[u8] {
        // SAFETY: a live context points at its encoded certificate of the length it says.
        unsafe {
            let context = &*self.0;
            std::slice::from_raw_parts(context.pbCertEncoded, context.cbCertEncoded as usize)
        }
    }

    /// Where the certificate's key lies, in memory aligned for the structure it begins with;
    /// `None` for a certificate that names no key.
    #[allow(unsafe_code)]
    fn key_description(&self) -> Result<Option<Vec<u64>>, Error> {
        let mut size = 0u32;
        // SAFETY: the context is live; a null buffer asks for the property's size.
        let sized = unsafe {
            CertGetCertificateContextProperty(
                self.0,
                CERT_KEY_PROV_INFO_PROP_ID,
                null_mut(),
                &mut size,
            )
        };
        if sized == 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(CRYPT_E_NOT_FOUND) {
                return Ok(None);
            }
            return Err(crate::error::system("find the certificate's key")(error));
        }
        if (size as usize) < size_of::<CRYPT_KEY_PROV_INFO>() || size > MAX_KEY_DESCRIPTION_BYTES {
            return Err(refused(
                "the certificate describes its key in no known form",
            ));
        }
        let mut buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
        // SAFETY: the buffer holds `size` bytes, aligned for the structure.
        let read = unsafe {
            CertGetCertificateContextProperty(
                self.0,
                CERT_KEY_PROV_INFO_PROP_ID,
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if read == 0 {
            return Err(last_failed("find the certificate's key"));
        }
        Ok(Some(buffer))
    }
}

/// The certificate after `previous` in the store; the enumeration frees `previous`.
#[allow(unsafe_code)]
fn next(store: &Store, previous: Option<Context>) -> Option<Context> {
    let previous = previous.map_or(null_mut(), Context::into_raw);
    // SAFETY: the store is open; `previous` is null or a context of it, which the call frees.
    let found = unsafe { CertEnumCertificatesInStore(store.0, previous) };
    (!found.is_null()).then_some(Context(found))
}

/// Whether a key service's answer says that the key is gone.
fn is_missing_key(status: i32) -> bool {
    status == NTE_BAD_KEYSET || status == NTE_NOT_FOUND
}

/// Deletes the certificate's key, which its deletion leaves behind.
#[allow(unsafe_code)]
fn delete_key(certificate: &Context) -> Result<(), Error> {
    let Some(description) = certificate.key_description()? else {
        return Ok(());
    };
    // SAFETY: the property is a CRYPT_KEY_PROV_INFO whose strings follow it in the buffer, and
    // the buffer outlives every use of them below.
    let key = unsafe { &*description.as_ptr().cast::<CRYPT_KEY_PROV_INFO>() };
    if key.pwszContainerName.is_null() {
        return Err(refused("the certificate names no container of its key"));
    }
    if key.dwProvType != 0 {
        let mut provider = 0usize;
        // SAFETY: both names are NUL-ended or null; deleting a key set opens no handle.
        let deleted = unsafe {
            CryptAcquireContextW(
                &mut provider,
                key.pwszContainerName,
                key.pwszProvName,
                key.dwProvType,
                CRYPT_DELETEKEYSET | CRYPT_SILENT | (key.dwFlags & CRYPT_MACHINE_KEYSET),
            )
        };
        if deleted != 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error().is_some_and(is_missing_key) {
            return Ok(());
        }
        return Err(crate::error::system("delete the certificate's key")(error));
    }
    let answered = |status: i32| {
        if status == 0 || is_missing_key(status) {
            Ok(())
        } else {
            Err(failed("delete the certificate's key", status as u32))
        }
    };
    let mut provider = 0usize;
    // SAFETY: the provider's name is NUL-ended; the handle is freed below.
    answered(unsafe { NCryptOpenStorageProvider(&mut provider, key.pwszProvName, 0) })?;
    let mut handle = 0usize;
    // SAFETY: the provider is open and the key's name NUL-ended.
    let opened = unsafe {
        NCryptOpenKey(
            provider,
            &mut handle,
            key.pwszContainerName,
            key.dwKeySpec,
            NCRYPT_SILENT_FLAG | (key.dwFlags & NCRYPT_MACHINE_KEY_FLAG),
        )
    };
    let deleted = if opened == 0 {
        // SAFETY: the key is open; a deletion that succeeds frees its handle.
        let deleted = unsafe { NCryptDeleteKey(handle, NCRYPT_SILENT_FLAG) };
        if deleted != 0 {
            // SAFETY: a deletion that failed left the handle open.
            unsafe { NCryptFreeObject(handle) };
        }
        deleted
    } else {
        opened
    };
    // SAFETY: the provider was opened above, and no key handle of it is left.
    unsafe { NCryptFreeObject(provider) };
    answered(deleted)
}

/// Deletes every certificate of the store, each with its key.
#[allow(unsafe_code)]
pub fn clear() -> Result<(), Error> {
    let store = open_store(0).ok_or_else(|| last_failed("open the listener's store"))?;
    // Each deletion changes the store, so the enumeration begins again.
    while let Some(certificate) = next(&store, None) {
        // The key first: without its certificate nothing would name it any more.
        delete_key(&certificate)?;
        // SAFETY: the context is live; the call frees it whatever it answers.
        if unsafe { CertDeleteCertificateFromStore(certificate.into_raw()) } == 0 {
            return Err(last_failed("delete the listener's certificate"));
        }
    }
    Ok(())
}

/// The pin of the store's one certificate; `None` while the store is not there, is empty, or
/// holds more than one, so that none can be told for the listener's.
pub fn pin() -> Option<CertificatePin> {
    let store = open_store(CERT_STORE_READONLY_FLAG | CERT_STORE_OPEN_EXISTING_FLAG)?;
    let only = next(&store, None)?;
    let pin = CertificatePin::of_certificate(only.der());
    next(&store, Some(only)).is_none().then_some(pin)
}
