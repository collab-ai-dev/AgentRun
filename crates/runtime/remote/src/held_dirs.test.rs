use std::path::{Path, PathBuf};

use super::HeldDirs;

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

#[test]
fn what_an_import_installed_is_held_beside_what_the_node_published() {
    // A hold sent again (a commit retried) must not fetch a closure the node imported or
    // published before, and what is held is served: objects, documents and roots alike.
    let hydrated = paths(&["/data0/hydrated", "/data1/hydrated"]);
    let held = HeldDirs::new(
        &hydrated,
        Path::new("/srv/artifacts/published"),
        Path::new("/data0/peer-imports"),
    );
    let stores = ["/srv/artifacts/published", "/data0/published"];
    let of_stores = |name: &str| -> Vec<PathBuf> {
        stores
            .iter()
            .map(|store| Path::new(store).join(name))
            .collect()
    };
    assert_eq!(
        held.objects,
        [hydrated.clone(), of_stores("objects")].concat()
    );
    assert_eq!(
        held.documents,
        [of_stores("objects"), hydrated.clone()].concat()
    );
    assert_eq!(held.roots, of_stores("roots"));

    // Where the publication store is where the node installs, it is named once.
    let held = HeldDirs::new(
        &hydrated[..1],
        Path::new("/data0/published"),
        Path::new("/data0/peer-imports"),
    );
    assert_eq!(held.objects.len(), 2);
    assert_eq!(held.documents.len(), 2);
    assert_eq!(held.roots, paths(&["/data0/published/roots"]));

    // The objects of a template that the node file declares are read where they lie.
    let templates = paths(&["/srv/templates/base", "/data0/hydrated"]);
    let with = held.clone().with_templates(&templates);
    assert_eq!(
        with.objects,
        [held.objects.clone(), paths(&["/srv/templates/base"])].concat()
    );
    assert_eq!((with.documents, with.roots), (held.documents, held.roots));
}
