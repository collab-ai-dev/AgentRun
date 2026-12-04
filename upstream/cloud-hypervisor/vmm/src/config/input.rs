// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! Validation of the pointer devices' configuration.

use std::collections::BTreeSet;

use super::{ValidationError, ValidationResult};
use crate::vm_config::{InputConfig, VmConfig};

impl InputConfig {
    pub fn validate(&self, vm_config: &VmConfig) -> ValidationResult<()> {
        self.pci_common.validate(vm_config, true)?;
        if self.socket.as_os_str().is_empty() {
            return Err(ValidationError::InputSocketMissing);
        }
        Ok(())
    }
}

/// Validates every pointer device, its ID among `id_list`, and that no
/// two bind one socket.
pub(super) fn validate(
    vm_config: &VmConfig,
    id_list: &mut BTreeSet<String>,
) -> ValidationResult<()> {
    let inputs = vm_config.input.as_deref().unwrap_or_default();
    for (i, input) in inputs.iter().enumerate() {
        input.validate(vm_config)?;
        VmConfig::validate_identifier(id_list, &input.pci_common.id)?;
        if inputs[..i].iter().any(|other| other.socket == input.socket) {
            return Err(ValidationError::InputSocketInUse(input.socket.clone()));
        }
    }
    Ok(())
}

/// Removes the pointer device `id` from the configuration. True if it was
/// there.
pub(super) fn remove(vm_config: &mut VmConfig, id: &str) -> bool {
    let Some(inputs) = vm_config.input.as_mut() else {
        return false;
    };
    let len = inputs.len();
    inputs.retain(|input| input.pci_common.id.as_deref() != Some(id));
    inputs.len() != len
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::vm_config::{InputKind, PciDeviceCommonConfig};

    fn input(id: &str, socket: &str) -> InputConfig {
        InputConfig {
            pci_common: PciDeviceCommonConfig {
                id: Some(id.to_string()),
                ..Default::default()
            },
            kind: InputKind::Tablet,
            socket: PathBuf::from(socket),
        }
    }

    fn validate_all(vm_config: &VmConfig) -> ValidationResult<()> {
        validate(vm_config, &mut BTreeSet::new())
    }

    fn vm_config(inputs: Vec<InputConfig>) -> VmConfig {
        let mut config: VmConfig =
            serde_json::from_str(r#"{"payload": {"kernel": "/k"}}"#).unwrap();
        config.input = Some(inputs);
        config
    }

    #[test]
    fn pointers_with_their_own_sockets_are_taken() {
        validate_all(&vm_config(vec![input("a", "/run/a"), input("b", "/run/b")])).unwrap();
        validate_all(&vm_config(Vec::new())).unwrap();
    }

    #[test]
    fn a_missing_or_shared_socket_is_refused() {
        assert_eq!(
            validate_all(&vm_config(vec![input("a", "")])),
            Err(ValidationError::InputSocketMissing)
        );
        assert_eq!(
            validate_all(&vm_config(vec![input("a", "/run/a"), input("b", "/run/a")])),
            Err(ValidationError::InputSocketInUse(PathBuf::from("/run/a")))
        );
        let mut on_segment_1 = input("a", "/run/a");
        on_segment_1.pci_common.pci_segment = 1;
        validate_all(&vm_config(vec![on_segment_1])).unwrap_err();
    }

    #[test]
    fn ids_are_unique() {
        assert_eq!(
            validate_all(&vm_config(vec![input("a", "/run/a"), input("a", "/run/b")])),
            Err(ValidationError::IdentifierNotUnique("a".to_string()))
        );
        let mut ids = BTreeSet::from(["a".to_string()]);
        validate(&vm_config(vec![input("a", "/run/a")]), &mut ids).unwrap_err();
    }

    #[test]
    fn a_pointer_is_removed_by_its_id() {
        let mut config = vm_config(vec![input("a", "/run/a"), input("b", "/run/b")]);
        assert!(remove(&mut config, "a"));
        assert!(!remove(&mut config, "a"));
        assert_eq!(config.input, Some(vec![input("b", "/run/b")]));
    }
}
