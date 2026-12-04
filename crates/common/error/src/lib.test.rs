use std::any::Any;

use snafu::{Location, Snafu};

use crate::{BoxError, ErrorExt, PublicCode, StackError, StatusCode, stack_trace_debug};

#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
enum Inner {
    #[snafu(display("the disk is full"))]
    DiskFull {
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("cannot read the header"))]
    ReadHeader {
        #[snafu(source)]
        error: std::fmt::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Inner {
    fn status_code(&self) -> StatusCode {
        match self {
            Inner::DiskFull { .. } => StatusCode::Internal(crate::InternalCode::DiskFull),
            Inner::ReadHeader { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
enum Outer {
    #[snafu(display("cannot create the sandbox"))]
    Create {
        source: Inner,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("cannot pause"))]
    Pause {
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for Outer {
    fn status_code(&self) -> StatusCode {
        match self {
            Outer::Create { source, .. } => source.status_code(),
            Outer::Pause { source, .. } => source.status_code(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn disk_full() -> Result<(), Inner> {
    DiskFullSnafu.fail()
}

#[test]
fn debug_prints_the_virtual_stack_one_layer_per_line() {
    use snafu::ResultExt;
    let error = disk_full().context(CreateSnafu).unwrap_err();
    let text = format!("{error:?}");
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(
        lines[0].starts_with("0: cannot create the sandbox, at "),
        "{text}"
    );
    assert!(lines[0].contains("lib.test.rs"), "{text}");
    assert!(lines[1].starts_with("1: the disk is full, at "), "{text}");
    assert!(error.next().is_some());
    assert_eq!(error.last().to_string(), "the disk is full");
}

#[test]
fn an_external_error_ends_the_stack() {
    use snafu::ResultExt;
    let error = Err::<(), _>(std::fmt::Error)
        .context(ReadHeaderSnafu)
        .unwrap_err();
    let lines = error.stack_lines();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1], "1: Error");
    assert!(error.next().is_none());
}

#[test]
fn a_wrapper_delegates_to_its_boxed_source() {
    use snafu::ResultExt;
    let boxed = disk_full().map_err(BoxError::new);
    let error = boxed.context(PauseSnafu).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(crate::InternalCode::DiskFull)
    );
    assert!(error.is_retryable());
    assert_eq!(error.http_status().0, 503);
    assert_eq!(error.stack_lines().len(), 2);
    let BoxError { .. } = match &error {
        Outer::Pause { source, .. } => source,
        Outer::Create { .. } => unreachable!(),
    };
}
