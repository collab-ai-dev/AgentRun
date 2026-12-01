use std::sync::Arc;

use agentrun_layer_codec::ByteSource;
use agentrun_pager::PageSource;
use agentrun_remote_reads::{CompleteDirectory, Naming};

use super::{open_disk, open_memory, read_whole};
use crate::flatten::LocalObject;
use crate::testkit::memory_chain;

#[test]
fn a_memory_chain_opens_with_its_bitmaps_and_readers() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    chain.write_to(dir.path());
    let dirs = Arc::new(vec![CompleteDirectory::new(dir.path(), Naming::Name)]);
    let opened = open_memory(&chain.text, |object| {
        LocalObject::over(Arc::clone(&dirs), object)
    })
    .unwrap();
    assert_eq!(opened.chain.pages(), 16);
    assert_eq!(opened.readers.len(), 2);
    assert!(opened.readers.iter().all(|(_, source)| source.is_some()));
    assert_eq!(opened.chain.resolve(0), PageSource::Zero { generation: 0 });
    assert!(matches!(
        opened.chain.resolve(1),
        PageSource::Data { generation: 1, .. }
    ));
    assert_eq!(opened.chain.resolve(5), PageSource::Zero { generation: 1 });
    let (_, data) = &opened.readers[0];
    let source = data.as_ref().unwrap();
    assert_eq!(read_whole(source).unwrap().len() as u64, source.len());
}

#[test]
fn a_chain_whose_objects_are_absent_or_whose_document_is_broken_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    let dirs = Arc::new(vec![CompleteDirectory::new(dir.path(), Naming::Name)]);
    assert!(open_memory(&chain.text, |o| LocalObject::over(Arc::clone(&dirs), o)).is_err());
    assert!(open_memory("{}", |o| LocalObject::over(Arc::clone(&dirs), o)).is_err());
    assert!(open_disk("{}", |o| LocalObject::over(Arc::clone(&dirs), o)).is_err());
}
