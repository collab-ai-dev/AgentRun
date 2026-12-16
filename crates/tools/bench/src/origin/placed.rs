//! Creates placed through the cell after the burst: each through the cell's API, timed to its
//! answer; with `--aio-usable`, each guest's application must answer its gateway, timed from
//! the create.

use std::time::{Duration, Instant};

use crate::levels::node::{Node, create_request};
use serde_json::json;

use crate::origin::args::OriginArgs;
use crate::origin::error::{self, Result};

/// What the placed creates measured.
#[derive(Debug)]
pub struct Placed {
    pub creates: Vec<Duration>,
    pub usable: Option<Vec<Duration>>,
}

/// The in-guest probe of the application's gateway.
pub fn usable_probe(port: u16) -> Vec<String> {
    vec![
        "sh".to_owned(),
        "-c".to_owned(),
        format!("wget -q -O /dev/null -T 2 http://127.0.0.1:{port}/v1/ping"),
    ]
}

/// The placed creates.
pub async fn run(args: &OriginArgs, token: &str) -> Result<Placed> {
    let base = args
        .placed_base
        .as_ref()
        .or(args.consumer_placement.as_ref())
        .ok_or_else(|| error::node("the placed creates", "no cell named"))?;
    let cell = Node::new(base, token, None, None, Duration::from_secs(600))
        .map_err(|source| error::node("the cell", source))?;
    let template = args.placed_template.as_ref().unwrap_or(&args.template);
    let source =
        json!({"kind": "boot", "template": template, "vcpus": args.vcpus, "mem_mib": args.mem_mib});
    let request = create_request(source, "never", false, &[])
        .map_err(|source| error::node("a placed create", source))?;
    let mut creates = Vec::new();
    let mut usable = args.aio_usable.then(Vec::new);
    for _ in 0..args.placed_creates {
        let start = Instant::now();
        let created = cell
            .create(&request)
            .await
            .map_err(|source| error::node("a placed create", source))?;
        creates.push(created.span);
        if let Some(usable) = usable.as_mut() {
            let probe = usable_probe(args.gateway_port);
            let bound = Duration::from_secs(args.usable_timeout_secs);
            loop {
                if cell.exec(&created.id, &probe, None).await.is_ok() {
                    usable.push(start.elapsed());
                    break;
                }
                if start.elapsed() > bound {
                    let _ = cell.delete(&created.id).await;
                    return Err(error::check(
                        "a placed guest's application",
                        format!("answered no gateway within {} s", bound.as_secs()),
                    ));
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
        cell.delete(&created.id)
            .await
            .map_err(|source| error::node("a placed delete", source))?;
    }
    Ok(Placed { creates, usable })
}
