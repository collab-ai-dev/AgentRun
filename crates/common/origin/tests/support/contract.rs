//! What an object store has to do for the S3 backend, asked of one store through the client: each
//! line of the table is one thing the store does, and whether a cell can do without it.
//!
//! Everything is written under one prefix of its own, about 12 MiB, and deleted at the end.

use std::fmt::{self, Display};
use std::time::{Duration, SystemTime};

use agentrun_identity::CopyId;
use agentrun_origin::{
    CompleteOutcome, CopyOutcome, CopySource, DeleteOutcome, ListFrom, Metadata, OriginError,
    ReadBounds, S3Origin, WriteCondition, WriteOutcome,
};
use bytes::Bytes;

/// The smallest part of an upload that is not its last.
const PART: usize = 5 << 20;
const BOUNDS: ReadBounds = ReadBounds {
    timeout: Duration::from_secs(60),
    deadline: None,
};
/// How far the store's clock may be from this host's.
const CLOCK: Duration = Duration::from_secs(300);

/// Whether a cell works over a store that lacks a thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// Objects are lost, or read wrong, without it.
    Must,
    /// What uses it has another way.
    May,
}

/// One line of the table.
#[derive(Debug)]
pub struct Line {
    pub what: &'static str,
    pub need: Need,
    /// What the store did instead, where it does not do it.
    pub instead: Option<String>,
}

/// What one store does.
#[derive(Debug, Default)]
pub struct Table(pub Vec<Line>);

impl Table {
    fn note(&mut self, need: Need, what: &'static str, seen: Result<(), String>) {
        let instead = seen.err();
        self.0.push(Line {
            what,
            need,
            instead,
        });
    }

    /// The lines that the store does not do and a cell cannot do without.
    pub fn missing(&self) -> Vec<&Line> {
        let lines = self.0.iter();
        lines
            .filter(|line| line.need == Need::Must && line.instead.is_some())
            .collect()
    }

    /// What the store did instead of `what`.
    pub fn instead(&self, what: &str) -> Option<&str> {
        let line = self.0.iter().find(|line| line.what == what);
        line.expect("a line of the table").instead.as_deref()
    }
}

impl Display for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "| What the store does | Needed | Seen |\n|---|---|---|")?;
        for line in &self.0 {
            let need = match line.need {
                Need::Must => "yes",
                Need::May => "no",
            };
            let seen = line.instead.as_deref().unwrap_or("does it");
            writeln!(f, "| {} | {need} | {seen} |", line.what)?;
        }
        Ok(())
    }
}

/// `seen` is `wanted`, or what it is instead.
fn is<T: PartialEq + fmt::Debug>(seen: Result<T, OriginError>, wanted: &T) -> Result<(), String> {
    match seen {
        Ok(seen) if seen == *wanted => Ok(()),
        Ok(seen) => Err(format!("{seen:?}")),
        Err(error) => Err(error.to_string()),
    }
}

/// A write landed; its tag.
fn stored(seen: Result<WriteOutcome, OriginError>) -> Result<Option<String>, String> {
    match seen {
        Ok(WriteOutcome::Stored { etag }) => Ok(etag),
        Ok(other) => Err(format!("{other:?}")),
        Err(error) => Err(error.to_string()),
    }
}

async fn read(
    store: &S3Origin,
    key: &str,
    (offset, length): (u64, u64),
    tag: Option<&str>,
) -> Result<Bytes, OriginError> {
    let mut body = store
        .read_range_if(key, offset, length, BOUNDS, tag)
        .await?;
    body.collect().await
}

/// Asks `store` for everything in the table. An error is one that leaves nothing to ask: the
/// store takes no object at all.
pub async fn ask(store: &S3Origin) -> Result<Table, String> {
    let directory = format!("contract-{}/", CopyId::new_v7());
    let mut table = Table::default();
    let asked = ask_within(store, &directory, &mut table).await;
    // Whatever was stored goes, also where the store was given up.
    let left = clear(store, &directory).await;
    table.note(Need::Must, "a listing after the deletes is empty", left);
    asked.map(|()| table)
}

/// Deletes what is under `directory`, and looks again.
async fn clear(store: &S3Origin, directory: &str) -> Result<(), String> {
    for key in keys(store, directory).await? {
        let gone = store.delete(&key, None).await;
        gone.map_err(|error| error.to_string())?;
    }
    match keys(store, directory).await? {
        left if left.is_empty() => Ok(()),
        left => Err(format!("{left:?}")),
    }
}

/// Every key under `directory`, page by page.
async fn keys(store: &S3Origin, directory: &str) -> Result<Vec<String>, String> {
    let mut keys = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let from = next.as_deref().map(ListFrom::Page);
        let page = store.list(directory, from).await;
        let page = page.map_err(|error| error.to_string())?;
        keys.extend(page.objects.into_iter().map(|object| object.key));
        match page.next {
            Some(token) => next = Some(token),
            None => return Ok(keys),
        }
    }
}

async fn ask_within(store: &S3Origin, directory: &str, table: &mut Table) -> Result<(), String> {
    let key = |name: &str| format!("{directory}{name}");
    objects(store, &key("object"), table).await?;
    conditions(store, &key("condition"), table).await?;
    uploads(store, &key("upload"), &key("object"), table).await?;
    listings(store, directory, table).await
}

/// One object written, looked at and read.
async fn objects(store: &S3Origin, key: &str, table: &mut Table) -> Result<(), String> {
    use Need::{May, Must};
    let absent = store.head(&format!("{key}-absent")).await;
    table.note(
        Must,
        "an absent key is told from a failure",
        is(absent.map(|found| found.is_some()), &false),
    );
    let body = Bytes::from((0..=255).cycle().take(70_000).collect::<Vec<u8>>());
    let metadata = Metadata::from([("mark".to_owned(), "one".to_owned())]);
    let always = WriteCondition::Always;
    stored(store.put_if(key, body.clone(), &metadata, always).await)
        .map_err(|why| format!("the store takes no object: {why}"))?;
    let object = (store.head(key).await)
        .map_err(|error| format!("the store tells nothing of an object: {error}"))?
        .ok_or("an object that was stored is not there")?;
    let size = body.len() as u64;
    table.note(Must, "a stat names the size", {
        (object.size == size)
            .then_some(())
            .ok_or_else(|| format!("{} of {size} bytes", object.size))
    });
    table.note(
        May,
        "a stat names a tag",
        object.etag.as_ref().map(drop).ok_or("none".to_owned()),
    );
    table.note(May, "an object keeps its metadata", {
        (object.metadata.get("mark").map(String::as_str) == Some("one"))
            .then_some(())
            .ok_or_else(|| format!("{:?}", object.metadata))
    });
    table.note(
        Must,
        "a stat names the time of the store, and it is this host's",
        near(object.last_modified),
    );
    let range = read(store, key, (65_530, 20), None).await;
    table.note(
        Must,
        "a range has the bytes that were asked for",
        is(range, &body.slice(65_530..65_550)),
    );
    let whole = store.read_whole(key, size, BOUNDS).await;
    table.note(Must, "an object is read whole", is(whole, &body));
    let other = read(store, key, (0, 1), Some("\"another\"")).await;
    table.note(May, "a range of an object of another tag is refused", {
        match other {
            Err(OriginError::Status { status: 412, .. }) => Ok(()),
            Err(error) => Err(error.to_string()),
            Ok(_) => Err("the bytes of the object that is there".to_owned()),
        }
    });
    let changes = Metadata::from([("more".to_owned(), "two".to_owned())]);
    let tag = object.etag.as_deref();
    let changed = stored(store.change_metadata(key, tag, &changes, always).await);
    let now = store.head(key).await;
    table.note(
        May,
        "metadata is changed by a copy of the object onto itself",
        {
            match (changed, now) {
                (Ok(_), Ok(Some(now))) if now.size == size && now.metadata.len() == 2 => Ok(()),
                (Ok(_), now) => Err(format!("{now:?}")),
                (Err(why), _) => Err(why),
            }
        },
    );
    Ok(())
}

fn near(time: Option<SystemTime>) -> Result<(), String> {
    let time = time.ok_or("no time")?;
    let now = SystemTime::now();
    let off = now
        .duration_since(time)
        .unwrap_or_else(|ahead| ahead.duration());
    if off <= CLOCK {
        return Ok(());
    }
    Err(format!("{} s away", off.as_secs()))
}

/// Writes over the object of `tag`.
async fn over(store: &S3Origin, key: &str, tag: &str) -> Result<WriteOutcome, OriginError> {
    let body = Bytes::from_static(b"third");
    let condition = WriteCondition::Matches(tag);
    store.put_if(key, body, &Metadata::new(), condition).await
}

/// Writes and deletes that hold only where the key is as somebody saw it.
async fn conditions(store: &S3Origin, key: &str, table: &mut Table) -> Result<(), String> {
    use Need::May;
    let none = Metadata::new();
    let body = |text: &'static str| Bytes::from_static(text.as_bytes());
    let absent = WriteCondition::Absent;
    let first = stored(store.put_if(key, body("first"), &none, absent).await);
    table.note(
        May,
        "a write where no object is lands",
        first.as_ref().map(drop).map_err(String::clone),
    );
    if first.is_err() {
        stored(
            store
                .put_if(key, body("first"), &none, WriteCondition::Always)
                .await,
        )?;
    }
    let refused = store.put_if(key, body("second"), &none, absent).await;
    table.note(
        May,
        "a write where no object is leaves one that is there",
        is(refused, &WriteOutcome::Refused),
    );
    // A store may write over the tag's object in the step before.
    let held = store.head(key).await.map_err(|error| error.to_string())?;
    let held = held.and_then(|object| object.etag).unwrap_or_default();
    let replaced = stored(over(store, key, &held).await).map(drop);
    table.note(May, "a write over the object of a tag lands", replaced);
    table.note(
        May,
        "a write over the object of another tag is refused",
        is(
            over(store, key, "\"another\"").await,
            &WriteOutcome::Refused,
        ),
    );
    let kept = store.delete(key, Some("\"another\"")).await;
    table.note(
        May,
        "a delete of the object of another tag is refused",
        is(kept, &DeleteOutcome::NotDeleted),
    );
    let gone = store.delete(key, None).await.map(drop);
    let left = store.head(key).await;
    table.note(Need::Must, "a deleted object is gone at once", {
        is(gone, &()).and_then(|()| is(left.map(|object| object.is_some()), &false))
    });
    let again = store.delete(key, None).await.map(drop);
    table.note(Need::Must, "a second delete is no failure", is(again, &()));
    Ok(())
}

/// Objects sent in parts.
async fn uploads(
    store: &S3Origin,
    key: &str,
    source: &str,
    table: &mut Table,
) -> Result<(), String> {
    use Need::{May, Must};
    let told = |error: OriginError| format!("the store takes no upload: {error}");
    let upload = store.create_upload(key).await.map_err(told)?;
    let first = Bytes::from(vec![7_u8; PART]);
    let second = Bytes::from_static(b"the last part");
    let mut parts = Vec::new();
    for (number, body) in (1..).zip([&first, &second]) {
        let sent = store.upload_part(key, &upload, number, body.clone()).await;
        parts.push((number, sent.map_err(told)?));
    }
    let listed = store.list_parts(key, &upload).await;
    table.note(Must, "an open upload lists its parts with their sizes", {
        let sizes = listed.map(|parts| {
            let parts = parts.into_iter().flatten();
            parts
                .map(|part| (part.number, part.size))
                .collect::<Vec<_>>()
        });
        is(sizes, &vec![(1, PART as u64), (2, second.len() as u64)])
    });
    let none = store.head(key).await.map(|object| object.is_some());
    table.note(
        Must,
        "an upload shows no object before it ends",
        is(none, &false),
    );
    let done = store.complete_upload(key, &upload, &parts).await;
    table.note(
        Must,
        "an upload ends in an object",
        is(done, &CompleteOutcome::Stored),
    );
    let over = (PART as u64 - 4, 4 + second.len() as u64);
    let joint = [b"\x07\x07\x07\x07", second.as_ref()].concat();
    table.note(
        Must,
        "a range over two parts has the bytes of both",
        is(read(store, key, over, None).await, &Bytes::from(joint)),
    );

    let upload = store.create_upload(key).await.map_err(told)?;
    let sent = store.upload_part(key, &upload, 1, second.clone()).await;
    let parts = [(1, sent.map_err(told)?)];
    let absent = WriteCondition::Absent;
    let refused = store.complete_upload_if(key, &upload, &parts, absent).await;
    table.note(
        May,
        "an upload where no object is leaves one that is there",
        is(refused, &WriteOutcome::Refused),
    );

    let other = format!("{key}-copied");
    let upload = store.create_upload(&other).await.map_err(told)?;
    let from = CopySource {
        key: source,
        tag: None,
    };
    let copied = store.copy_part(from, (100, 50), &other, &upload, 1).await;
    let copied = match copied {
        Ok(CopyOutcome::Copied(tag)) => {
            let parts = [(1, tag)];
            let ended = store.complete_upload(&other, &upload, &parts).await;
            is(ended, &CompleteOutcome::Stored).and(is(
                read(store, &other, (0, 50), None).await,
                &Bytes::from((100..150).collect::<Vec<u8>>()),
            ))
        }
        Ok(CopyOutcome::SourceChanged) => Err("the source is said to have changed".to_owned()),
        Err(error) => Err(error.to_string()),
    };
    table.note(
        May,
        "a part is copied from a range of another object",
        copied,
    );

    let upload = store.create_upload(&other).await.map_err(told)?;
    let sent = store.upload_part(&other, &upload, 1, second).await;
    let parts = [(1, sent.map_err(told)?)];
    let ended = is(store.abort_upload(&other, &upload).await, &());
    table.note(Must, "an upload is given up", ended);
    let gone = store.list_parts(&other, &upload).await;
    table.note(
        Must,
        "an upload that was given up has no parts",
        is(
            gone.map(|parts| parts.is_some_and(|parts| !parts.is_empty())),
            &false,
        ),
    );
    let late = store.complete_upload(&other, &upload, &parts).await;
    table.note(
        Must,
        "an upload that was given up is told as gone",
        is(late, &CompleteOutcome::Vanished),
    );
    Ok(())
}

/// Keys found again by their prefix.
async fn listings(store: &S3Origin, directory: &str, table: &mut Table) -> Result<(), String> {
    use Need::{May, Must};
    let under = format!("{directory}listed/");
    // A name that an encoding could spoil is among them.
    let names = ["a", "b/one", "b/two", "c+d e&f", "z"];
    let wanted: Vec<String> = names.iter().map(|name| format!("{under}{name}")).collect();
    for key in &wanted {
        let always = WriteCondition::Always;
        let body = Bytes::from_static(b"listed");
        stored(store.put_if(key, body, &Metadata::new(), always).await)?;
    }
    table.note(Must, "what was stored is listed at once, by key", {
        keys(store, &under)
            .await
            .and_then(|seen| is(Ok(seen), &wanted))
    });
    let page = store.list(&under, None).await;
    table.note(Must, "a listing names sizes and times", {
        match &page {
            Ok(page) => (page.objects.iter())
                .all(|object| object.size == 6 && object.last_modified.is_some())
                .then_some(())
                .ok_or_else(|| format!("{:?}", page.objects)),
            Err(error) => Err(error.to_string()),
        }
    });
    let after = store.list(&under, Some(ListFrom::After(&wanted[1]))).await;
    table.note(Must, "a listing starts after a key", {
        let first = after.map(|page| page.objects.first().map(|object| object.key.clone()));
        is(first, &Some(wanted[2].clone()))
    });
    let named = store.list_directory(&under, None).await;
    table.note(May, "a listing of a directory names the ones in it", {
        let directories = named.map(|page| page.directories);
        is(directories, &vec![format!("{under}b/")])
    });
    Ok(())
}
