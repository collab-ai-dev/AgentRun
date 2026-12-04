use std::time::Duration;

use super::*;

/// A public root certificate (GlobalSign Root CA - R3), as a PEM bundle.
const ROOT_PEM: &str = "\
-----BEGIN CERTIFICATE-----\n\
MIIDXzCCAkegAwIBAgILBAAAAAABIVhTCKIwDQYJKoZIhvcNAQELBQAwTDEgMB4G\n\
A1UECxMXR2xvYmFsU2lnbiBSb290IENBIC0gUjMxEzARBgNVBAoTCkdsb2JhbFNp\n\
Z24xEzARBgNVBAMTCkdsb2JhbFNpZ24wHhcNMDkwMzE4MTAwMDAwWhcNMjkwMzE4\n\
MTAwMDAwWjBMMSAwHgYDVQQLExdHbG9iYWxTaWduIFJvb3QgQ0EgLSBSMzETMBEG\n\
A1UEChMKR2xvYmFsU2lnbjETMBEGA1UEAxMKR2xvYmFsU2lnbjCCASIwDQYJKoZI\n\
hvcNAQEBBQADggEPADCCAQoCggEBAMwldpB5BngiFvXAg7aEyiie/QV2EcWtiHL8\n\
RgJDx7KKnQRfJMsuS+FggkbhUqsMgUdwbN1k0ev1LKMPgj0MK66X17YUhhB5uzsT\n\
gHeMCOFJ0mpiLx9e+pZo34knlTifBtc+ycsmWQ1z3rDI6SYOgxXG71uL0gRgykmm\n\
KPZpO/bLyCiR5Z2KYVc3rHQU3HTgOu5yLy6c+9C7v/U9AOEGM+iCK65TpjoWc4zd\n\
QQ4gOsC0p6Hpsk+QLjJg6VfLuQSSaGjlOCZgdbKfd/+RFO+uIEn8rUAVSNECMWEZ\n\
XriX7613t2Saer9fwRPvm2L7DWzgVGkWqQPabumDk3F2xmmFghcCAwEAAaNCMEAw\n\
DgYDVR0PAQH/BAQDAgEGMA8GA1UdEwEB/wQFMAMBAf8wHQYDVR0OBBYEFI/wS3+o\n\
LkUkrk1Q+mOai97i3Ru8MA0GCSqGSIb3DQEBCwUAA4IBAQBLQNvAUKr+yAzv95ZU\n\
RUm7lgAJQayzE4aGKAczymvmdLm6AC2upArT9fHxD4q/c2dKg8dEe3jgr25sbwMp\n\
jjM5RcOO5LlXbKr8EpbsU8Yt5CRsuZRj+9xTaGdWPoO4zzUhw8lo/s7awlOqzJCK\n\
6fBdRoyV3XpYKBovHd7NADdBj+1EbddTKJd+82cEHhXXipa0095MJ6RMG3NzdvQX\n\
mcIfeg7jLQitChws/zyrVQ4PkX4268NXSb7hLi18YIvDQVETI53O9zJrlAGomecs\n\
Mx86OyXShkDOOyyGeMlhLxS67ttVb9+E7gUJTb0o2HLO02JQZR7rkpeDMdmztcpH\n\
WD9f\n\
-----END CERTIFICATE-----\n\
";

#[test]
fn a_pem_bundle_yields_its_certificates() {
    let certs = parse_pem(ROOT_PEM.as_bytes()).unwrap();
    assert_eq!(certs.len(), 1);
    let twice = format!("{ROOT_PEM}{ROOT_PEM}");
    assert_eq!(parse_pem(twice.as_bytes()).unwrap().len(), 2);
}

#[test]
fn a_bundle_without_a_certificate_is_refused() {
    let error = parse_pem(b"not a certificate").unwrap_err();
    assert!(
        error.to_string().contains("holds no certificate"),
        "{error}"
    );
    let broken = ROOT_PEM.replace("MIID", "!!!!");
    assert!(parse_pem(broken.as_bytes()).is_err());
}

#[tokio::test]
async fn a_transport_builds_with_native_or_given_roots() {
    let native = Transport::new(&Roots::Native, Duration::from_secs(1)).unwrap();
    assert_eq!(format!("{native:?}"), "Transport");
    let certs = parse_pem(ROOT_PEM.as_bytes()).unwrap();
    let roots = Roots::Only(certs);
    assert_eq!(format!("{roots:?}"), "Only(1 certificates)");
    Transport::new(&roots, Duration::from_secs(1)).unwrap();
}

#[tokio::test]
async fn a_dial_to_a_closed_port_fails_as_a_dial() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let transport = Transport::new(&Roots::Native, Duration::from_secs(1)).unwrap();
    let uri: Uri = format!("http://{address}/v1").parse().unwrap();
    let error = transport.dial(&uri).await.unwrap_err();
    assert!(
        matches!(error, crate::error::Error::Dial { .. }),
        "{error:?}"
    );
}
