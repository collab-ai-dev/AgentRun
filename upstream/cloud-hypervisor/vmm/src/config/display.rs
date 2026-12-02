// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! Validation of the framebuffer display's configuration.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use thiserror::Error;

use super::{ValidationError, ValidationResult};
use crate::vm_config::{DisplayConfig, VmConfig};

/// The smallest framebuffer.
pub(crate) const MIN_SIZE: u64 = 1 << 20;
/// The largest framebuffer.
pub(crate) const MAX_SIZE: u64 = 256 << 20;

/// Why a display's configuration is refused.
#[derive(Debug, PartialEq, Eq, Error)]
pub enum Invalid {
    #[error("framebuffer size {0:#x} is not a power of two from 1 MiB to 256 MiB")]
    Size(u64),
    #[error("framebuffer {0:?} is not an existing regular file")]
    NotAFile(PathBuf),
    #[error("framebuffer {path:?} holds {len} bytes, not {size}")]
    Length { path: PathBuf, len: u64, size: u64 },
}

/// Whether `size` is a framebuffer size the device takes.
pub(crate) fn size_valid(size: u64) -> bool {
    size.is_power_of_two() && (MIN_SIZE..=MAX_SIZE).contains(&size)
}

/// Validates the display, if any, and its ID among `id_list`.
pub(super) fn validate(
    vm_config: &VmConfig,
    id_list: &mut BTreeSet<String>,
) -> ValidationResult<()> {
    if let Some(display) = &vm_config.display {
        display.validate(vm_config)?;
        VmConfig::validate_identifier(id_list, &display.pci_common.id)?;
    }
    Ok(())
}

impl DisplayConfig {
    pub fn validate(&self, vm_config: &VmConfig) -> ValidationResult<()> {
        if self.pci_common.iommu.attached() {
            return Err(ValidationError::IommuNotSupported);
        }
        self.pci_common.validate(vm_config, true)?;
        if !size_valid(self.size) {
            return Err(ValidationError::InvalidDisplay(Invalid::Size(self.size)));
        }
        let metadata = fs::metadata(&self.path)
            .ok()
            .filter(fs::Metadata::is_file)
            .ok_or_else(|| ValidationError::InvalidDisplay(Invalid::NotAFile(self.path.clone())))?;
        if metadata.len() != self.size {
            return Err(ValidationError::InvalidDisplay(Invalid::Length {
                path: self.path.clone(),
                len: metadata.len(),
                size: self.size,
            }));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use vmm_sys_util::tempdir::TempDir;
    use vmm_sys_util::tempfile::TempFile;

    use super::*;
    use crate::vm_config::PciDeviceCommonConfig;

    fn display(path: PathBuf, size: u64) -> DisplayConfig {
        DisplayConfig {
            pci_common: PciDeviceCommonConfig {
                id: Some("display0".to_string()),
                ..Default::default()
            },
            path,
            size,
        }
    }

    fn vm_config() -> VmConfig {
        serde_json::from_str(r#"{"payload": {"kernel": "/k"}}"#).unwrap()
    }

    #[test]
    fn sizes() {
        for size in [1 << 20, 8 << 20, 256 << 20] {
            assert!(size_valid(size), "{size:#x}");
        }
        for size in [0, (1 << 20) - 1, 512 << 10, 3 << 20, 512 << 20] {
            assert!(!size_valid(size), "{size:#x}");
        }
    }

    #[test]
    fn a_file_of_exactly_the_size_is_taken() {
        let file = TempFile::new().unwrap();
        file.as_file().set_len(8 << 20).unwrap();
        let config = vm_config();
        display(file.as_path().to_path_buf(), 8 << 20)
            .validate(&config)
            .unwrap();

        assert_eq!(
            display(file.as_path().to_path_buf(), 4 << 20).validate(&config),
            Err(ValidationError::InvalidDisplay(Invalid::Length {
                path: file.as_path().to_path_buf(),
                len: 8 << 20,
                size: 4 << 20,
            }))
        );
        assert_eq!(
            display(file.as_path().to_path_buf(), 3 << 20).validate(&config),
            Err(ValidationError::InvalidDisplay(Invalid::Size(3 << 20)))
        );
    }

    #[test]
    fn a_missing_file_or_a_directory_is_refused() {
        let config = vm_config();
        let dir = TempDir::new_with_prefix("/tmp/display").unwrap();
        let missing = dir.as_path().join("fb");
        assert_eq!(
            display(missing.clone(), 1 << 20).validate(&config),
            Err(ValidationError::InvalidDisplay(Invalid::NotAFile(
                missing.clone()
            )))
        );
        File::create(&missing).unwrap();
        display(missing, 1 << 20).validate(&config).unwrap_err();
        assert_eq!(
            display(dir.as_path().to_path_buf(), 1 << 20).validate(&config),
            Err(ValidationError::InvalidDisplay(Invalid::NotAFile(
                dir.as_path().to_path_buf()
            )))
        );
    }
}
