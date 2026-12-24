//! The node list of a round: every node whose stream has opened, in the order of their keys.
//!
//! The list is in chunks shared by pointer, so a round that changes a few nodes copies the few
//! chunks they are in, whoever still reads the list before it, and a list once handed out never
//! changes. Beside each node stand the few numbers a census reads of it ([`Row`]), so counting
//! the cell reads one dense array and not every node.
//!
//! With the list goes its index of **holders**: for each template, the nodes whose bytes of it
//! are complete on local disk, and for each checkpoint, the nodes that hold its memory decoded.
//! The index names a node by its ordinal, a small number it keeps for as long as the view knows
//! it, so a node that joins or leaves moves no entry; the list says where each ordinal stands in
//! it.

use std::collections::BTreeMap;
use std::ops::Index;
use std::sync::Arc;

use agentrun_identity::{ArtifactId, NodeId};
use agentrun_scheduling::{
    Holding, NodeKey, NodeSnapshot, PlacementConstraints, ResourceName, ResourceVector, SharedMap,
    TemplateDistance, unmet_trait,
};
use ahash::{AHashMap, AHashSet};
use arc_swap::ArcSwap;

/// How many nodes one chunk holds.
const CHUNK: usize = 32;

/// How many sold resources have a column of their own. A node that sells another one is read
/// whole.
const COLUMNS: usize = 6;

/// Where an ordinal stands that is not in the list.
const ABSENT: u32 = u32::MAX;

/// What a census reads of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    /// Where the node's traits are kept: nodes of one kind share one copy.
    traits: usize,
    /// It takes new creates.
    open: bool,
    /// It sells a resource that has no column.
    wide: bool,
    sells: [u64; COLUMNS],
    free: [u64; COLUMNS],
}

#[derive(Clone, Debug)]
struct Chunk {
    nodes: Vec<Arc<NodeSnapshot>>,
    rows: Vec<Row>,
}

/// The holders of every template: ordinals in order.
type ByTemplate = SharedMap<Arc<str>, Arc<Vec<u32>>>;

/// The holders of every checkpoint's memory: ordinals in order.
type ByImage = SharedMap<ArtifactId, Arc<Vec<u32>>>;

/// The names of the sold resources that have a column, by column. Names are only ever added, so
/// a row once written stays right.
#[derive(Clone, Debug, Default)]
struct Columns(Arc<Vec<ResourceName>>);

impl Columns {
    fn of(&self, name: &ResourceName) -> Option<usize> {
        self.0.iter().position(|column| column == name)
    }

    /// The column of `name`, given to it now where one is left.
    fn claim(&mut self, name: &ResourceName) -> Option<usize> {
        if let Some(column) = self.of(name) {
            return Some(column);
        }
        (self.0.len() < COLUMNS).then(|| {
            Arc::make_mut(&mut self.0).push(name.clone());
            self.0.len() - 1
        })
    }

    fn row(&mut self, node: &NodeSnapshot) -> Row {
        let mut row = Row {
            traits: Arc::as_ptr(&node.traits) as usize,
            open: node.placeable,
            wide: false,
            sells: [0; COLUMNS],
            free: [0; COLUMNS],
        };
        for (name, sold) in node.allocatable.iter() {
            match self.claim(name) {
                Some(column) => {
                    row.sells[column] = sold;
                    row.free[column] = node.free.quantity(name);
                }
                None => row.wide = true,
            }
        }
        row
    }
}

#[derive(Clone, Debug, Default)]
struct Listed {
    chunks: Vec<Arc<Chunk>>,
    len: usize,
    columns: Columns,
    holders: ByTemplate,
    image_holders: ByImage,
    /// Where each ordinal stands in the list.
    places: Arc<Vec<u32>>,
}

/// The node list. A copy is one pointer.
#[derive(Clone, Debug, Default)]
pub struct NodeList(Arc<Listed>);

impl PartialEq for NodeList {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.iter().eq(other.iter())
    }
}

impl NodeList {
    /// How many nodes it lists.
    pub fn len(&self) -> usize {
        self.0.len
    }

    /// Whether it lists none.
    pub fn is_empty(&self) -> bool {
        self.0.len == 0
    }

    /// The nodes in the order of their keys.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<NodeSnapshot>> {
        self.0.chunks.iter().flat_map(|chunk| chunk.nodes.iter())
    }

    /// Whether any node takes new creates.
    pub fn takes_creates(&self) -> bool {
        let mut rows = self.0.chunks.iter().flat_map(|chunk| chunk.rows.iter());
        rows.any(|row| row.open)
    }

    /// The first place whose node does not come before what `is_before` tells.
    fn partition(&self, is_before: impl Fn(&NodeKey) -> bool) -> usize {
        let chunk = self
            .0
            .chunks
            .partition_point(|chunk| chunk.nodes.last().is_some_and(|last| is_before(&last.key)));
        let within = self.0.chunks.get(chunk).map_or(0, |chunk| {
            chunk.nodes.partition_point(|node| is_before(&node.key))
        });
        // Past the last node of a chunk that is not full lies the end of the list.
        (chunk * CHUNK + within).min(self.len())
    }

    /// Where the node `key` stands.
    pub fn place(&self, key: &NodeKey) -> Option<usize> {
        let place = self.partition(|listed| listed < key);
        (place < self.len() && self[place].key == *key).then_some(place)
    }

    /// The node `key`.
    pub fn get(&self, key: &NodeKey) -> Option<&Arc<NodeSnapshot>> {
        self.place(key).map(|place| &self[place])
    }

    /// The places of the incarnations of a node.
    pub fn places_of(&self, node: &NodeId) -> std::ops::Range<usize> {
        let first = self.partition(|listed| listed.node_id < *node);
        let past = self.partition(|listed| listed.node_id <= *node);
        first..past
    }

    /// The places of the nodes that hold a template's bytes.
    pub fn holders(&self, template: &str) -> Holders<'_> {
        Holders {
            ordinals: self.0.holders.get(template).map_or(&[], |held| held),
            places: &self.0.places,
        }
    }

    /// The places of the nodes that hold the memory of the checkpoint `image` decoded.
    pub fn image_holders(&self, image: &ArtifactId) -> Holders<'_> {
        Holders {
            ordinals: self.0.image_holders.get(image).map_or(&[], |held| held),
            places: &self.0.places,
        }
    }

    /// What `request` asks, by column.
    pub fn ask<'a>(&self, request: &'a ResourceVector) -> Ask<'a> {
        let mut columns = [(0, 0); COLUMNS];
        let (mut len, mut beyond) = (0, false);
        for (name, asked) in request.iter().filter(|(_, asked)| *asked > 0) {
            match self.0.columns.of(name) {
                Some(column) if len < COLUMNS => {
                    columns[len] = (column, asked);
                    len += 1;
                }
                _ => beyond = true,
            }
        }
        Ask {
            request,
            columns,
            len,
            beyond,
        }
    }

    /// How many copies of what `ask` asks the node at `place` has room for now; none where it
    /// takes no creates or could never hold one. In-flight claims are not in it.
    pub fn copies(&self, place: usize, ask: &Ask<'_>) -> Option<u64> {
        let row = self.row(place);
        if !row.open {
            return None;
        }
        if row.wide || ask.beyond {
            let node = &self[place];
            return ask
                .request
                .fits_in(&node.allocatable)
                .then(|| ask.request.copies_in(&node.free).unwrap_or(0));
        }
        let mut copies = u64::MAX;
        for (column, asked) in &ask.columns[..ask.len] {
            if row.sells[*column] < *asked {
                return None;
            }
            copies = copies.min(row.free[*column] / asked);
        }
        Some(if ask.len == 0 { 0 } else { copies })
    }

    /// How many of the nodes that take new creates meet each of `asked`, which name only what a
    /// node's traits settle.
    pub fn placeable(&self, asked: &[PlacementConstraints]) -> Vec<usize> {
        let mut alike: AHashMap<usize, (usize, usize)> = AHashMap::new();
        for place in (0..self.len()).filter(|place| self.row(*place).open) {
            alike.entry(self.traits_at(place)).or_insert((place, 0)).1 += 1;
        }
        asked
            .iter()
            .map(|asked| {
                alike
                    .values()
                    .filter(|(place, _)| unmet_trait(&self[*place].traits, asked).is_none())
                    .map(|(_, nodes)| nodes)
                    .sum()
            })
            .collect()
    }

    /// Whether any node that takes new creates meets `asked`, which name only what a node's
    /// traits settle. The first that does ends the walk.
    pub fn any_placeable(&self, asked: &PlacementConstraints) -> bool {
        let mut unmet = AHashSet::new();
        (0..self.len()).any(|place| {
            self.row(place).open
                && !unmet.contains(&self.traits_at(place))
                && (unmet_trait(&self[place].traits, asked).is_none() || {
                    unmet.insert(self.traits_at(place));
                    false
                })
        })
    }

    /// What tells the traits of the node at `place` from other traits in this list.
    pub fn traits_at(&self, place: usize) -> usize {
        self.row(place).traits
    }

    fn row(&self, place: usize) -> &Row {
        &self.0.chunks[place / CHUNK].rows[place % CHUNK]
    }

    /// Puts another state of the node at `place` there: the list handed out before keeps its own.
    pub(crate) fn replace(&mut self, place: usize, node: Arc<NodeSnapshot>) {
        let listed = Arc::make_mut(&mut self.0);
        let row = listed.columns.row(&node);
        if let Some(chunk) = listed.chunks.get_mut(place / CHUNK) {
            let chunk = Arc::make_mut(chunk);
            chunk.nodes[place % CHUNK] = node;
            chunk.rows[place % CHUNK] = row;
        }
    }

    /// Lists `nodes`, in the order of their keys and each with its ordinal, in place of those
    /// before. The columns stay as they were given.
    pub(crate) fn list(&mut self, nodes: impl IntoIterator<Item = (u32, Arc<NodeSnapshot>)>) {
        let listed = Arc::make_mut(&mut self.0);
        let mut places = Vec::new();
        let (mut chunks, mut len) = (Vec::new(), 0usize);
        let mut chunk = Chunk::empty();
        for (ordinal, node) in nodes {
            let ordinal = ordinal as usize;
            if places.len() <= ordinal {
                places.resize(ordinal + 1, ABSENT);
            }
            places[ordinal] = u32::try_from(len).unwrap_or(ABSENT);
            chunk.rows.push(listed.columns.row(&node));
            chunk.nodes.push(node);
            len += 1;
            if chunk.nodes.len() == CHUNK {
                chunks.push(Arc::new(std::mem::replace(&mut chunk, Chunk::empty())));
            }
        }
        if !chunk.nodes.is_empty() {
            chunks.push(Arc::new(chunk));
        }
        listed.chunks = chunks;
        listed.len = len;
        listed.places = Arc::new(places);
    }

    /// Takes the holders as `index` names them now.
    pub(crate) fn hold(&mut self, index: &HolderIndex) {
        if !self.0.holders.is(&index.by_template) {
            Arc::make_mut(&mut self.0).holders = index.by_template.clone();
        }
        if !self.0.image_holders.is(&index.by_image) {
            Arc::make_mut(&mut self.0).image_holders = index.by_image.clone();
        }
    }
}

impl Chunk {
    fn empty() -> Self {
        Chunk {
            nodes: Vec::with_capacity(CHUNK),
            rows: Vec::with_capacity(CHUNK),
        }
    }
}

impl Index<usize> for NodeList {
    type Output = Arc<NodeSnapshot>;

    fn index(&self, place: usize) -> &Self::Output {
        &self.0.chunks[place / CHUNK].nodes[place % CHUNK]
    }
}

impl FromIterator<Arc<NodeSnapshot>> for NodeList {
    fn from_iter<I: IntoIterator<Item = Arc<NodeSnapshot>>>(nodes: I) -> Self {
        let mut nodes: Vec<Arc<NodeSnapshot>> = nodes.into_iter().collect();
        nodes.sort_by(|left, right| left.key.cmp(&right.key));
        let mut index = HolderIndex::default();
        let mut list = NodeList::default();
        list.list(nodes.into_iter().map(|node| {
            let ordinal = index.join();
            let held = OnNode {
                templates: node.holdings.as_ref(),
                images: Some(&node.images),
            };
            index.moved(ordinal, OnNode::default(), held);
            (ordinal, node)
        }));
        list.hold(&index);
        list
    }
}

/// The list of the last round, for whoever asks outside it.
#[derive(Debug, Default)]
pub(crate) struct LastList(ArcSwap<Listed>);

impl LastList {
    pub(crate) fn get(&self) -> NodeList {
        NodeList(self.0.load_full())
    }

    pub(crate) fn put(&self, list: &NodeList) {
        if !Arc::ptr_eq(&self.0.load(), &list.0) {
            self.0.store(Arc::clone(&list.0));
        }
    }
}

/// What a create asks, resolved once for a whole list.
#[derive(Clone, Copy, Debug)]
pub struct Ask<'a> {
    request: &'a ResourceVector,
    columns: [(usize, u64); COLUMNS],
    len: usize,
    /// It asks a resource no column names.
    beyond: bool,
}

/// The nodes of a list that hold the bytes of one template, or the memory of one checkpoint.
#[derive(Clone, Copy, Debug)]
pub struct Holders<'a> {
    ordinals: &'a [u32],
    places: &'a [u32],
}

impl Holders<'_> {
    /// How many nodes hold it, listed or not.
    pub fn len(&self) -> usize {
        self.ordinals.len()
    }

    /// Whether none does.
    pub fn is_empty(&self) -> bool {
        self.ordinals.is_empty()
    }

    /// Where the holder `index` stands in the list; none where it is not in it.
    pub fn place(&self, index: usize) -> Option<usize> {
        let ordinal = *self.ordinals.get(index)?;
        let place = *self.places.get(ordinal as usize)?;
        (place != ABSENT).then_some(place as usize)
    }
}

/// The index of holders as the view keeps it: moved by what a node's holdings change.
#[derive(Clone, Debug, Default)]
pub(crate) struct HolderIndex {
    by_template: ByTemplate,
    by_image: ByImage,
    next: u32,
    /// Ordinals of nodes that left.
    given_back: Vec<u32>,
}

/// What one node holds, as it last stated it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct OnNode<'a> {
    pub(crate) templates: Option<&'a SharedMap<Arc<str>, Holding>>,
    /// The checkpoints whose memory is decoded, and whether a guest maps it.
    pub(crate) images: Option<&'a Arc<BTreeMap<ArtifactId, bool>>>,
}

/// Whether the bytes themselves are on the node, and not the name alone.
fn is_local(holding: &Holding) -> bool {
    holding.flags.distance() <= TemplateDistance::Complete
}

impl HolderIndex {
    /// An ordinal for a node that joins the view.
    pub(crate) fn join(&mut self) -> u32 {
        self.given_back.pop().unwrap_or_else(|| {
            self.next += 1;
            self.next - 1
        })
    }

    /// Takes back the ordinal of a node that held `held`.
    pub(crate) fn leave(&mut self, ordinal: u32, held: OnNode<'_>) {
        self.moved(ordinal, held, OnNode::default());
        self.given_back.push(ordinal);
    }

    /// The node `ordinal` held `before` and holds `after`: only what came or went is touched.
    pub(crate) fn moved(&mut self, ordinal: u32, before: OnNode<'_>, after: OnNode<'_>) {
        let none = SharedMap::new();
        let (was, is) = (
            before.templates.unwrap_or(&none),
            after.templates.unwrap_or(&none),
        );
        for change in SharedMap::changes(was, is) {
            let (was, is) = (
                change.before.is_some_and(is_local),
                change.after.is_some_and(is_local),
            );
            if was != is {
                set(&mut self.by_template, change.key, ordinal, is);
            }
        }
        let same = match (before.images, after.images) {
            (Some(before), Some(after)) => Arc::ptr_eq(before, after),
            (before, after) => before.is_none() && after.is_none(),
        };
        if same {
            return;
        }
        let holds = |held: OnNode<'_>, image: &ArtifactId| {
            held.images.is_some_and(|images| images.contains_key(image))
        };
        for image in before.images.into_iter().flat_map(|images| images.keys()) {
            if !holds(after, image) {
                set(&mut self.by_image, image, ordinal, false);
            }
        }
        for image in after.images.into_iter().flat_map(|images| images.keys()) {
            if !holds(before, image) {
                set(&mut self.by_image, image, ordinal, true);
            }
        }
    }
}

/// Puts `ordinal` among the holders of `key`, or takes it out. A key nobody holds has no entry.
fn set<K: Ord + Clone>(
    index: &mut SharedMap<K, Arc<Vec<u32>>>,
    key: &K,
    ordinal: u32,
    holds: bool,
) {
    let mut holders = index.remove(key).unwrap_or_default();
    let ordinals = Arc::make_mut(&mut holders);
    match ordinals.binary_search(&ordinal) {
        Ok(at) if !holds => {
            ordinals.remove(at);
        }
        Err(at) if holds => ordinals.insert(at, ordinal),
        _ => {}
    }
    if !holders.is_empty() {
        index.insert(key.clone(), holders);
    }
}

#[cfg(test)]
#[path = "nodes.test.rs"]
mod tests;
