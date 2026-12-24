// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateCoverage {
    #[serde(rename = "class")]
    pub class: models::NodeClass,
    /// The nodes of the class.
    #[serde(rename = "nodes")]
    pub nodes: u64,
    /// Whether a ready startup checkpoint of the version restores on a node of the class. Where it is false, a startup build that names the class makes the checkpoint its nodes lack.
    #[serde(rename = "covered")]
    pub covered: bool,
}

impl TemplateCoverage {
    pub fn new(class: models::NodeClass, nodes: u64, covered: bool) -> TemplateCoverage {
        TemplateCoverage {
            class,
            nodes,
            covered,
        }
    }
}
