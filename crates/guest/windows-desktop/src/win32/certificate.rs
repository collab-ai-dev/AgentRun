//! The listener's instance certificate: a 2048-bit RSA key in a machine key container that the
//! terminal service (NETWORK SERVICE) may read, a self-signed SHA-256 certificate in the local
//! machine's personal store, its SHA-1 thumbprint (which names it to the listener) and its
//! SHA-256 (which clients pin).

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use agentrun_desktop_protocol::CertificatePin;
use windows_sys::Win32::Foundation::{HLOCAL, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::Cryptography::{
    AT_KEYEXCHANGE, CALG_RSA_KEYX, CERT_CONTEXT, CERT_FIND_SHA1_HASH, CERT_KEY_PROV_INFO_PROP_ID,
    CERT_SHA1_HASH_PROP_ID, CERT_STORE_ADD_REPLACE_EXISTING, CERT_STORE_PROV_SYSTEM_W,
    CERT_SYSTEM_STORE_LOCAL_MACHINE, CERT_X500_NAME_STR, CRYPT_ALGORITHM_IDENTIFIER,
    CRYPT_DELETEKEYSET, CRYPT_INTEGER_BLOB, CRYPT_KEY_PROV_INFO, CRYPT_MACHINE_KEYSET,
    CRYPT_NEWKEYSET, CertAddCertificateContextToStore, CertCloseStore,
    CertCreateSelfSignCertificate, CertDeleteCertificateFromStore, CertFindCertificateInStore,
    CertFreeCertificateContext, CertGetCertificateContextProperty, CertOpenStore, CertStrToNameW,
    CryptAcquireContextW, CryptDestroyKey, CryptGenKey, CryptReleaseContext, CryptSetProvParam,
    HCERTSTORE, PKCS_7_ASN_ENCODING, PP_KEYSET_SEC_DESCR, PROV_RSA_FULL, X509_ASN_ENCODING,
    szOID_RSA_SHA256RSA,
};
use windows_sys::Win32::Security::DACL_SECURITY_INFORMATION;

use super::{last_failed, wide};
use crate::error::{Error, refused};

/// The certificate's subject.
const SUBJECT: &str = "CN=agentrun-desktop";

/// The key: RSA, 2048 bits.
const KEY_FLAGS: u32 = 2048 << 16;

/// Who may use the key: the system and administrators, and the terminal service to read it.
const KEY_ACCESS: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GR;;;NS)";

const ENCODING: u32 = X509_ASN_ENCODING | PKCS_7_ASN_ENCODING;

/// A created certificate.
#[derive(Clone, Debug)]
pub struct Created {
    /// Its SHA-256, which clients pin.
    pub pin: CertificatePin,
    /// Its SHA-1 thumbprint.
    pub sha1: [u8; 20],
}

/// The local machine's personal store, closed once.
struct Store(HCERTSTORE);

impl Store {
    #[allow(unsafe_code)]
    fn open() -> Result<Store, Error> {
        let name = wide("MY");
        // SAFETY: the system store provider takes the store's NUL-ended name.
        let store = unsafe {
            CertOpenStore(
                CERT_STORE_PROV_SYSTEM_W,
                0,
                0,
                CERT_SYSTEM_STORE_LOCAL_MACHINE,
                name.as_ptr().cast(),
            )
        };
        if store.is_null() {
            return Err(last_failed("open the machine certificate store"));
        }
        Ok(Store(store))
    }
}

impl Drop for Store {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the store was opened and is closed once.
        unsafe { CertCloseStore(self.0, 0) };
    }
}

/// A certificate context, freed once unless the store took it.
struct Context(*mut CERT_CONTEXT);

impl Drop for Context {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the context came from a certificate call and is freed once.
            unsafe { CertFreeCertificateContext(self.0) };
        }
    }
}

impl Context {
    /// The certificate's DER bytes.
    #[allow(unsafe_code)]
    fn der(&self) -> &[u8] {
        // SAFETY: a live context points at its encoded certificate of the length it says.
        unsafe {
            let context = &*self.0;
            std::slice::from_raw_parts(context.pbCertEncoded, context.cbCertEncoded as usize)
        }
    }

    #[allow(unsafe_code)]
    fn sha1(&self) -> Result<[u8; 20], Error> {
        let mut hash = [0u8; 20];
        let mut size = hash.len() as u32;
        // SAFETY: the context is live; the buffer is passed with its size.
        let read = unsafe {
            CertGetCertificateContextProperty(
                self.0,
                CERT_SHA1_HASH_PROP_ID,
                hash.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if read == 0 {
            return Err(last_failed("read the certificate's thumbprint"));
        }
        Ok(hash)
    }

    /// The key container's name the certificate's key lives in.
    #[allow(unsafe_code)]
    fn container(&self) -> Option<(Vec<u16>, u32, u32)> {
        let mut size = 0u32;
        // SAFETY: a null buffer asks for the property's size.
        let sized = unsafe {
            CertGetCertificateContextProperty(
                self.0,
                CERT_KEY_PROV_INFO_PROP_ID,
                null_mut(),
                &mut size,
            )
        };
        if sized == 0 || size == 0 {
            return None;
        }
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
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
            return None;
        }
        // SAFETY: the property is a CRYPT_KEY_PROV_INFO whose strings follow it in the buffer.
        let info = unsafe { &*buffer.as_ptr().cast::<CRYPT_KEY_PROV_INFO>() };
        if info.pwszContainerName.is_null() {
            return None;
        }
        // SAFETY: the container name is a NUL-ended string in the buffer.
        let name = unsafe {
            let mut length = 0usize;
            while *info.pwszContainerName.add(length) != 0 {
                length += 1;
            }
            std::slice::from_raw_parts(info.pwszContainerName, length + 1).to_vec()
        };
        Some((name, info.dwProvType, info.dwFlags))
    }
}

fn parse_thumbprint(thumbprint: &str) -> Result<[u8; 20], Error> {
    let mut hash = [0u8; 20];
    if thumbprint.len() != 40 {
        return Err(refused("a certificate thumbprint is 40 hexadecimal digits"));
    }
    for (index, byte) in hash.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&thumbprint[index * 2..index * 2 + 2], 16)
            .map_err(|_| refused("a certificate thumbprint is hexadecimal"))?;
    }
    Ok(hash)
}

#[allow(unsafe_code)]
fn find(store: &Store, sha1: &[u8; 20]) -> Context {
    let mut hash = *sha1;
    let blob = CRYPT_INTEGER_BLOB {
        cbData: hash.len() as u32,
        pbData: hash.as_mut_ptr(),
    };
    // SAFETY: the store is open; the blob points at the 20-byte hash it says.
    Context(unsafe {
        CertFindCertificateInStore(
            store.0,
            ENCODING,
            0,
            CERT_FIND_SHA1_HASH,
            (&raw const blob).cast(),
            null(),
        )
    })
}

/// The pin of the certificate whose thumbprint is `thumbprint`, if the store holds it.
pub fn pin(thumbprint: &str) -> Result<Option<CertificatePin>, Error> {
    let sha1 = parse_thumbprint(thumbprint)?;
    let store = Store::open()?;
    let found = find(&store, &sha1);
    if found.0.is_null() {
        return Ok(None);
    }
    Ok(Some(CertificatePin::of_certificate(found.der())))
}

/// Deletes the certificate and its key; a missing one is deleted.
#[allow(unsafe_code)]
pub fn delete(thumbprint: &str) -> Result<(), Error> {
    let sha1 = parse_thumbprint(thumbprint)?;
    let store = Store::open()?;
    let mut found = find(&store, &sha1);
    if found.0.is_null() {
        return Ok(());
    }
    let container = found.container();
    let context = std::mem::replace(&mut found.0, null_mut());
    // SAFETY: the context is live; the call frees it whatever it answers.
    if unsafe { CertDeleteCertificateFromStore(context) } == 0 {
        return Err(last_failed("delete the certificate"));
    }
    if let Some((name, kind, flags)) = container {
        let mut provider = 0usize;
        // SAFETY: the container name is NUL-ended; deleting a key set opens no handle.
        unsafe {
            CryptAcquireContextW(
                &mut provider,
                name.as_ptr(),
                null(),
                kind,
                (flags & CRYPT_MACHINE_KEYSET) | CRYPT_DELETEKEYSET,
            )
        };
    }
    Ok(())
}

/// A key container's provider handle, released once.
struct Provider(usize);

impl Drop for Provider {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the handle was acquired and is released once.
        unsafe { CryptReleaseContext(self.0, 0) };
    }
}

/// Lets the terminal service read the key.
#[allow(unsafe_code)]
fn share_key(provider: &Provider) -> Result<(), Error> {
    let sddl = wide(KEY_ACCESS);
    let mut descriptor: *mut c_void = null_mut();
    // SAFETY: the SDDL is NUL-ended; the descriptor is freed below.
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    };
    if converted == 0 {
        return Err(last_failed("build the key's access rules"));
    }
    // SAFETY: the provider is open; the descriptor is the one just built.
    let set = unsafe {
        CryptSetProvParam(
            provider.0,
            PP_KEYSET_SEC_DESCR,
            descriptor.cast_const().cast(),
            DACL_SECURITY_INFORMATION,
        )
    };
    let shared = if set == 0 {
        Err(last_failed("set the key's access rules"))
    } else {
        Ok(())
    };
    // SAFETY: the descriptor was allocated by the conversion with LocalAlloc.
    unsafe { LocalFree(descriptor as HLOCAL) };
    shared
}

/// Creates a key and a self-signed certificate in the machine store.
#[allow(unsafe_code)]
pub fn create() -> Result<Created, Error> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let mut container = wide(&format!("agentrun-desktop-{stamp:x}"));
    let mut handle = 0usize;
    // SAFETY: the container name is NUL-ended; a new machine key set is created.
    let acquired = unsafe {
        CryptAcquireContextW(
            &mut handle,
            container.as_ptr(),
            null(),
            PROV_RSA_FULL,
            CRYPT_NEWKEYSET | CRYPT_MACHINE_KEYSET,
        )
    };
    if acquired == 0 {
        return Err(last_failed("create the certificate's key container"));
    }
    let provider = Provider(handle);
    let mut key = 0usize;
    // SAFETY: the provider is open; the key handle is a valid out pointer.
    if unsafe { CryptGenKey(provider.0, CALG_RSA_KEYX, KEY_FLAGS, &mut key) } == 0 {
        return Err(last_failed("generate the certificate's key"));
    }
    // SAFETY: the key handle was just generated; the key stays in its container.
    unsafe { CryptDestroyKey(key) };
    share_key(&provider)?;
    let subject = wide(SUBJECT);
    let mut size = 0u32;
    // SAFETY: the subject is NUL-ended; a null buffer asks for the encoding's size.
    let sized = unsafe {
        CertStrToNameW(
            X509_ASN_ENCODING,
            subject.as_ptr(),
            CERT_X500_NAME_STR,
            null(),
            null_mut(),
            &mut size,
            null_mut(),
        )
    };
    if sized == 0 {
        return Err(last_failed("encode the certificate's subject"));
    }
    let mut encoded = vec![0u8; size as usize];
    // SAFETY: the buffer holds `size` bytes.
    let written = unsafe {
        CertStrToNameW(
            X509_ASN_ENCODING,
            subject.as_ptr(),
            CERT_X500_NAME_STR,
            null(),
            encoded.as_mut_ptr(),
            &mut size,
            null_mut(),
        )
    };
    if written == 0 {
        return Err(last_failed("encode the certificate's subject"));
    }
    let name = CRYPT_INTEGER_BLOB {
        cbData: size,
        pbData: encoded.as_mut_ptr(),
    };
    let key_info = CRYPT_KEY_PROV_INFO {
        pwszContainerName: container.as_mut_ptr(),
        pwszProvName: null_mut(),
        dwProvType: PROV_RSA_FULL,
        dwFlags: CRYPT_MACHINE_KEYSET,
        cProvParam: 0,
        rgProvParam: null_mut(),
        dwKeySpec: AT_KEYEXCHANGE,
    };
    let algorithm = CRYPT_ALGORITHM_IDENTIFIER {
        pszObjId: szOID_RSA_SHA256RSA.cast_mut(),
        Parameters: CRYPT_INTEGER_BLOB::default(),
    };
    // SAFETY: the provider holds the key; the subject, key information and algorithm outlive
    // the call; null times give a year from now and no extensions are added.
    let certificate = Context(unsafe {
        CertCreateSelfSignCertificate(
            provider.0,
            &name,
            0,
            &key_info,
            &algorithm,
            null(),
            null(),
            null(),
        )
    });
    if certificate.0.is_null() {
        return Err(last_failed("create the certificate"));
    }
    let store = Store::open()?;
    // SAFETY: the store is open and the context live; no copy is asked back.
    let added = unsafe {
        CertAddCertificateContextToStore(
            store.0,
            certificate.0,
            CERT_STORE_ADD_REPLACE_EXISTING,
            null_mut(),
        )
    };
    if added == 0 {
        return Err(last_failed("add the certificate to the machine store"));
    }
    Ok(Created {
        pin: CertificatePin::of_certificate(certificate.der()),
        sha1: certificate.sha1()?,
    })
}
